//! Lightweight async HTTP/1.1 server for `web/dist` static files and `/api/progress` JSON.

use crate::collections::R2_BY_COLLECTION;
use crate::norm::is_video_path;
use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub static_dir: PathBuf,
    pub out_dir: PathBuf,
}

#[derive(Debug, Serialize)]
pub struct TotalProgress {
    pub files: usize,
    pub bytes: u64,
    pub done_files: usize,
    pub done_bytes: u64,
    pub inflight_bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct CollectionProgress {
    pub title: String,
    pub prefix: String,
    pub files: usize,
    pub bytes: u64,
    pub done_files: usize,
    pub done_bytes: u64,
    pub inflight_bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct ProgressSnapshot {
    pub updated_at: u64,
    pub speed_bps: f64,
    pub total: TotalProgress,
    pub collections: Vec<CollectionProgress>,
    pub error: Option<String>,
}

/// Build a read-only local progress snapshot from `out_dir`.
pub fn build_progress_snapshot(out_dir: &Path) -> ProgressSnapshot {
    let updated_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut collections = Vec::new();
    let mut total_files = 0usize;
    let mut total_bytes = 0u64;

    for &(rel, prefix) in R2_BY_COLLECTION {
        let folder = out_dir.join(rel);
        if !folder.is_dir() {
            continue;
        }
        let (files, bytes) = scan_video_stats(&folder);
        if files == 0 {
            continue;
        }
        total_files += files;
        total_bytes += bytes;
        collections.push(CollectionProgress {
            title: rel.to_string(),
            prefix: prefix.to_string(),
            files,
            bytes,
            done_files: 0,
            done_bytes: 0,
            inflight_bytes: 0,
        });
    }

    ProgressSnapshot {
        updated_at,
        speed_bps: 0.0,
        total: TotalProgress {
            files: total_files,
            bytes: total_bytes,
            done_files: 0,
            done_bytes: 0,
            inflight_bytes: 0,
        },
        collections,
        error: None,
    }
}

fn scan_video_stats(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (f, b) = scan_video_stats(&path);
            files += f;
            bytes += b;
        } else if path.is_file() && is_video_path(&path) {
            if let Ok(meta) = path.metadata() {
                files += 1;
                bytes += meta.len();
            }
        }
    }
    (files, bytes)
}

/// Start the async HTTP/1.1 progress & static dashboard server.
pub async fn serve(config: ServerConfig) -> Result<()> {
    let listener = TcpListener::bind(&config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    println!("progress server listening on http://{}/", config.bind_addr);
    let shared = Arc::new(config);
    loop {
        let (stream, _) = listener.accept().await?;
        let cfg = Arc::clone(&shared);
        tokio::spawn(async move {
            let _ = handle_connection(stream, cfg).await;
        });
    }
}

async fn handle_connection(mut stream: TcpStream, cfg: Arc<ServerConfig>) -> Result<()> {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    let path = raw_target.split('?').next().unwrap_or("/");

    if method != "GET" && method != "HEAD" {
        write_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"Method Not Allowed",
            method == "HEAD",
        )
        .await?;
        return Ok(());
    }

    if path == "/api/progress" {
        let snapshot = build_progress_snapshot(&cfg.out_dir);
        let body = serde_json::to_vec(&snapshot)?;
        write_response(
            &mut stream,
            "200 OK",
            "application/json; charset=utf-8",
            &body,
            method == "HEAD",
        )
        .await?;
        return Ok(());
    }

    let Some(file_path) = resolve_static_path(&cfg.static_dir, path) else {
        write_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not Found",
            method == "HEAD",
        )
        .await?;
        return Ok(());
    };

    match tokio::fs::read(&file_path).await {
        Ok(body) => {
            let mime = content_type_for(&file_path);
            write_response(&mut stream, "200 OK", mime, &body, method == "HEAD").await?;
        }
        Err(_) => {
            write_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
                method == "HEAD",
            )
            .await?;
        }
    }
    Ok(())
}

/// Safely resolve a URL path under `static_dir`, blocking directory traversal (`..`).
pub fn resolve_static_path(static_dir: &Path, url_path: &str) -> Option<PathBuf> {
    let trimmed = url_path.trim_start_matches('/');
    let rel = if trimmed.is_empty() {
        Path::new("index.html")
    } else {
        Path::new(trimmed)
    };
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(static_dir.join(clean))
}

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !head_only {
        stream.write_all(body).await?;
    }
    stream.shutdown().await?;
    Ok(())
}
