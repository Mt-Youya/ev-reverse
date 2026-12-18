//! Subcommand handlers for the `evmedia-publish` CLI.

use anyhow::{bail, Context, Result};
use evmedia_publish::bili::BiliClient;
use evmedia_publish::collections::{
    active_bvs, r2_prefix, resolve_collection, BILI_BY_COLLECTION, R2_BY_COLLECTION,
};
use evmedia_publish::norm::norm;
use evmedia_publish::r2::{verify_file_etag, R2Client, R2Config, DEFAULT_PART_SIZE};
use evmedia_publish::verify::{
    bili_duration_matches, collect_local_videos, probe_duration_ffprobe, safe_delete_files,
    verify_collection, DURATION_TOLERANCE_SECS,
};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn r2_client(bucket: Option<String>, concurrency: Option<usize>) -> Result<R2Client> {
    let mut cfg = R2Config::from_env()?;
    if let Some(b) = bucket {
        cfg.bucket = b;
    }
    if let Some(c) = concurrency {
        cfg.max_concurrency = c.max(1);
    }
    R2Client::new(cfg)
}

pub async fn r2_status(prefix: &str, bucket: Option<String>) -> Result<()> {
    let objs = r2_client(bucket, None)?.list_objects(prefix).await?;
    let gb = objs.iter().map(|o| o.size).sum::<u64>() as f64 / (1024.0 * 1024.0 * 1024.0);
    println!("prefix={prefix} objects={} total={gb:.2} GB", objs.len());
    Ok(())
}

pub async fn r2_upload(
    local: &Path,
    prefix: &str,
    bucket: Option<String>,
    only: Option<&str>,
    concurrency: usize,
    apply: bool,
) -> Result<()> {
    let prefix = if prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };
    let client = r2_client(bucket, Some(concurrency))?;
    let remote: HashMap<String, (u64, String)> = client
        .list_objects(&prefix)
        .await?
        .into_iter()
        .map(|o| (o.key, (o.size, o.etag)))
        .collect();

    let mut files = collect_local_videos(local);
    if let Some(sub) = only {
        files.retain(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(sub))
        });
    }
    let (mut todo, mut skipped) = (Vec::new(), 0usize);
    for path in files {
        let rel = path.strip_prefix(local).unwrap_or(&path);
        let rel_posix = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let key = format!("{prefix}{rel_posix}");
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
    for (path, key) in todo {
        match tokio::fs::read(&path).await {
            Ok(bytes) => println!(
                "  uploaded {key} (etag={})",
                client.put_object(&key, bytes).await?
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                println!("  GONE {key}: removed concurrently")
            }
            Err(e) => return Err(e).with_context(|| format!("failed to read {}", path.display())),
        }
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

pub fn bili_status(filter: Option<&str>) -> Result<()> {
    let bili = BiliClient::from_env_or_default();
    for &(coll, _) in BILI_BY_COLLECTION {
        if filter.is_some_and(|sub| !coll.contains(sub)) {
            continue;
        }
        let bvs = active_bvs(coll);
        let mut total_parts = 0usize;
        for bv in &bvs {
            total_parts += bili
                .bili_parts(bv)?
                .values()
                .map(|v| v.len().max(1))
                .sum::<usize>();
        }
        println!("{coll:<46} bvs={bvs:?} parts={total_parts}");
    }
    Ok(())
}

pub async fn verify_delete(out_dir: &Path, filter: Option<&str>, apply: bool) -> Result<()> {
    let (r2, bili) = (r2_client(None, None)?, BiliClient::from_env_or_default());
    let (mut all_removable, mut total_blocked) = (Vec::new(), 0usize);

    for &(coll, prefix) in R2_BY_COLLECTION {
        if filter.is_some_and(|sub| !coll.contains(sub)) {
            continue;
        }
        let folder = out_dir.join(coll);
        if !folder.is_dir() {
            continue;
        }
        let mut parts: HashMap<String, Vec<f64>> = HashMap::new();
        for bv in active_bvs(coll) {
            if let Ok(map) = bili.bili_parts(bv) {
                for (k, v) in map {
                    parts.entry(k).or_default().extend(v);
                }
            }
        }
        let remote: HashMap<String, (u64, String)> = r2
            .list_objects(prefix)
            .await?
            .into_iter()
            .filter(|o| o.size > 0)
            .map(|o| (o.key, (o.size, o.etag)))
            .collect();
        let report = verify_collection(
            coll,
            &folder,
            prefix,
            &remote,
            &parts,
            probe_duration_ffprobe,
        );
        println!(
            "{coll:<42} local={:>3} removable={:>3} blocked={:>3} gone={:>2}",
            report.total_local,
            report.removable.len(),
            report.blocked.len(),
            report.gone
        );
        total_blocked += report.blocked.len();
        all_removable.extend(report.removable.into_iter().map(|(_, p, _)| p));
    }

    println!("removable={} blocked={total_blocked}", all_removable.len());
    if !apply {
        println!("dry run: pass --apply to delete verified local files");
        return Ok(());
    }
    let (deleted, freed, gone) = safe_delete_files(&all_removable);
    println!(
        "deleted={deleted} gone={gone} freed={:.2} GB",
        freed as f64 / (1024.0 * 1024.0 * 1024.0)
    );
    Ok(())
}

pub async fn clean_work(
    work_dir: &Path,
    catalog_path: &Path,
    min_age_minutes: u64,
    apply: bool,
) -> Result<()> {
    let val: Value = serde_json::from_str(
        &std::fs::read_to_string(catalog_path)
            .with_context(|| format!("failed to read {}", catalog_path.display()))?,
    )?;
    let mut videos = HashMap::new();
    if let Some(roots) = val.get("roots").and_then(Value::as_array) {
        for root in roots {
            let title = root
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            walk_catalog(root, vec![title], &mut videos);
        }
    }

    let (r2, bili) = (r2_client(None, None)?, BiliClient::from_env_or_default());
    let mut r2_by_name: HashMap<String, Vec<String>> = HashMap::new();
    for obj in r2.list_objects("videos/").await? {
        if obj.size > 0 {
            let bare = obj.key.rsplit('/').next().unwrap_or(&obj.key);
            r2_by_name.entry(norm(bare)).or_default().push(obj.key);
        }
    }
    let mut bili_cache: HashMap<String, HashMap<String, Vec<f64>>> = HashMap::new();
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(min_age_minutes * 60))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let mut deletable = Vec::new();
    for entry in std::fs::read_dir(work_dir)?.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((cid, fid)) = name.split_once('-') else {
            continue;
        };
        let Some((title, duration, path_parts)) = videos.get(&(cid.to_string(), fid.to_string()))
        else {
            continue;
        };
        let Some(coll) = resolve_collection(path_parts) else {
            continue;
        };
        let Some(prefix) = r2_prefix(coll) else {
            continue;
        };
        if !r2_by_name
            .get(&norm(title))
            .is_some_and(|ks| ks.iter().any(|k| k.starts_with(prefix)))
        {
            continue;
        }
        let parts = bili_cache.entry(coll.to_string()).or_insert_with(|| {
            let mut merged: HashMap<String, Vec<f64>> = HashMap::new();
            for bv in active_bvs(coll) {
                if let Ok(m) = bili.bili_parts(bv) {
                    for (k, v) in m {
                        merged.entry(k).or_default().extend(v);
                    }
                }
            }
            merged
        });
        if !bili_duration_matches(title, Some(*duration), parts, DURATION_TOLERANCE_SECS) {
            continue;
        }
        if dir
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|mtime| mtime > cutoff)
        {
            continue;
        }
        deletable.push(dir);
    }

    println!("deletable scratch dirs={}", deletable.len());
    if !apply {
        println!("dry run: pass --apply to remove scratch directories");
        return Ok(());
    }
    for dir in &deletable {
        let _ = std::fs::remove_dir_all(dir);
    }
    println!("removed {} scratch dir(s)", deletable.len());
    Ok(())
}

fn walk_catalog(
    node: &Value,
    path: Vec<String>,
    out: &mut HashMap<(String, String), (String, f64, Vec<String>)>,
) {
    let Some(children) = node.get("children").and_then(Value::as_array) else {
        return;
    };
    for child in children {
        let title = child
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut next = path.clone();
        next.push(title.clone());
        if child.get("kind").and_then(Value::as_str) == Some("video") {
            let id = child.get("id").and_then(Value::as_str).unwrap_or("");
            if let Some((cid, fid)) = id.split_once(':') {
                let dur = child
                    .get("video")
                    .and_then(|v| v.get("duration_seconds"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                out.insert((cid.to_string(), fid.to_string()), (title, dur, next));
            }
        } else {
            walk_catalog(child, next, out);
        }
    }
}
