//! R2 status, concurrent streaming multipart upload, batch collection upload, and prefix move.

use anyhow::{bail, Result};
use evmedia_publish::collections::R2_BY_COLLECTION;
use evmedia_publish::r2::{
    verify_file_etag, R2Client, R2Config, DEFAULT_PART_CONCURRENCY, DEFAULT_PART_SIZE,
};
use evmedia_publish::verify::collect_local_videos;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

pub(crate) fn r2_client(bucket: Option<String>, concurrency: Option<usize>) -> Result<R2Client> {
    let mut cfg = R2Config::from_env()?;
    if let Some(b) = bucket {
        cfg.bucket = b;
    }
    if let Some(c) = concurrency {
        cfg.max_concurrency = c.max(1);
    }
    R2Client::new(cfg)
}

fn collect_all_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            out.extend(collect_all_files(&p));
        } else if p.is_file() {
            out.push(p);
        }
    }
    out.sort();
    out
}

pub async fn r2_status(prefix: &str, bucket: Option<String>) -> Result<()> {
    let client = r2_client(bucket, None)?;
    let objs = client.list_objects(prefix).await?;
    let gb = objs.iter().map(|o| o.size).sum::<u64>() as f64 / 1_073_741_824.0;
    println!(
        "route={} prefix={prefix} objects={} total={gb:.2} GB",
        client.route_label(),
        objs.len()
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn r2_upload(
    local: &Path,
    prefix: &str,
    bucket: Option<String>,
    only: Option<&str>,
    exact_key: Option<&str>,
    include_images: bool,
    concurrency: usize,
    part_concurrency: usize,
    apply: bool,
) -> Result<()> {
    let prefix = if prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };
    let client = r2_client(bucket, Some(concurrency))?;
    println!("route={}", client.route_label());
    let remote: HashMap<String, (u64, String)> = client
        .list_objects(&prefix)
        .await?
        .into_iter()
        .map(|o| (o.key, (o.size, o.etag)))
        .collect();

    let mut files = if include_images {
        collect_all_files(local)
    } else {
        collect_local_videos(local)
    };
    if let Some(sub) = only {
        files.retain(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(sub))
        });
    }
    if exact_key.is_some() && files.len() != 1 {
        bail!(
            "--exact-key requires exactly one matching file, found {}",
            files.len()
        );
    }

    let (mut todo, mut skipped) = (Vec::new(), 0usize);
    for path in files {
        let key = if let Some(exact) = exact_key {
            exact.to_string()
        } else {
            let rel = path.strip_prefix(local).unwrap_or(&path);
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            format!("{prefix}{rel_posix}")
        };
        if let Some((sz, etag)) = remote.get(&key) {
            if matches!(
                verify_file_etag(&path, *sz, etag, DEFAULT_PART_SIZE),
                Ok(true)
            ) {
                skipped += 1;
                continue;
            }
        }
        todo.push((path, key));
    }

    println!("skip={skipped} upload={}", todo.len());
    if !apply {
        for (_, key) in &todo {
            println!("  + {key}");
        }
        println!("dry run: pass --apply to upload");
        return Ok(());
    }

    let sem = Arc::new(Semaphore::new(concurrency.max(1)));
    let p_conc = part_concurrency.clamp(1, DEFAULT_PART_CONCURRENCY * 4);
    let mut handles = Vec::with_capacity(todo.len());
    for (path, key) in todo {
        let permit = sem.clone().acquire_owned().await?;
        let c = client.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            match tokio::fs::metadata(&path).await {
                Ok(meta) => {
                    let mb = meta.len() as f64 / (1024.0 * 1024.0);
                    let etag = c
                        .upload_file(&path, &key, DEFAULT_PART_SIZE, p_conc)
                        .await?;
                    println!("  uploaded {key} ({mb:.1} MB, etag={etag})");
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    println!("  GONE {key}: removed concurrently");
                }
                Err(e) => return Err(anyhow::Error::from(e)),
            }
            Ok::<(), anyhow::Error>(())
        }));
    }
    for handle in handles {
        handle.await??;
    }
    Ok(())
}

pub async fn r2_upload_all(
    out_dir: &Path,
    bucket: Option<String>,
    only: Option<&str>,
    concurrency: usize,
    part_concurrency: usize,
    apply: bool,
) -> Result<()> {
    for &(rel, prefix) in R2_BY_COLLECTION {
        if only.is_some_and(|sub| !rel.contains(sub)) {
            continue;
        }
        let folder = out_dir.join(rel);
        if !folder.is_dir() || collect_local_videos(&folder).is_empty() {
            continue;
        }
        println!("\n=== R2 {rel} -> {prefix} ===");
        r2_upload(
            &folder,
            prefix,
            bucket.clone(),
            None,
            None,
            false,
            concurrency,
            part_concurrency,
            apply,
        )
        .await?;
    }
    Ok(())
}

pub async fn r2_move(
    src_prefix: &str,
    dst_prefix: &str,
    bucket: Option<String>,
    apply: bool,
) -> Result<()> {
    let client = r2_client(bucket, None)?;
    let objs = client.list_objects(src_prefix).await?;
    println!("found {} object(s) under {src_prefix}", objs.len());
    if !apply {
        for obj in &objs {
            println!(
                "  {} -> {dst_prefix}{}",
                obj.key,
                obj.key.trim_start_matches(src_prefix)
            );
        }
        println!("dry run: pass --apply to move");
        return Ok(());
    }
    for obj in objs {
        let dst = format!("{dst_prefix}{}", obj.key.trim_start_matches(src_prefix));
        client.copy_object(&obj.key, &dst).await?;
        let Some(head) = client.head_object(&dst).await? else {
            bail!("copied object missing on head verification: {dst}");
        };
        if head.size != obj.size {
            bail!(
                "size mismatch after copy for {dst}: {} != {}",
                head.size,
                obj.size
            );
        }
        client.delete_object(&obj.key).await?;
        println!("  moved {} -> {dst}", obj.key);
    }
    Ok(())
}
