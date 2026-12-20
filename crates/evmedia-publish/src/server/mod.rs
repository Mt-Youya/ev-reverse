//! Async HTTP/1.1 server for `web/dist` static files, `/api/progress`, `/api/pause`,
//! and `/api/resume`, matching the React dashboard contract in `web/src/types.ts` and `web/src/api.ts`.

pub mod control;
pub mod sampler;
pub mod schema;

use anyhow::{Context, Result};
use control::{abort_tracked_multipart_uploads, append_event_log, PipelineController};
use evmedia_publish_core::r2::{R2Client, R2Config};
use sampler::{build_local_snapshot, take_live_sample};
use schema::{format_hms, now_unix_secs, ActionResponse, ProgressPayload};
use std::collections::VecDeque;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub static_dir: PathBuf,
    pub out_dir: PathBuf,
    pub log_path: PathBuf,
    pub sample_interval_secs: u64,
    /// Optional override for the watcher command spawned by `POST /api/resume` (useful in tests).
    pub watch_command: Option<Vec<String>>,
}

impl ServerConfig {
    pub fn default_log_path() -> PathBuf {
        std::env::temp_dir().join("watch-upload.log")
    }
}

struct SharedState {
    config: ServerConfig,
    r2: Option<R2Client>,
    latest: Mutex<ProgressPayload>,
    controller: Mutex<PipelineController>,
}

/// Build an immediate local snapshot without starting the HTTP server.
pub fn build_progress_snapshot(out_dir: &Path) -> ProgressPayload {
    build_local_snapshot(out_dir, &ServerConfig::default_log_path(), Vec::new(), None)
}

/// Start the HTTP/1.1 progress dashboard server on `config.bind_addr`.
pub async fn serve(config: ServerConfig) -> Result<()> {
    let listener = TcpListener::bind(&config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    println!("progress server listening on http://{}/", config.bind_addr);
    serve_on_listener(listener, config).await
}

/// Serve on an already-bound `TcpListener` (allows ephemeral ports in integration tests).
pub async fn serve_on_listener(listener: TcpListener, config: ServerConfig) -> Result<()> {
    let r2 = R2Config::from_env()
        .ok()
        .and_then(|cfg| R2Client::new(cfg).ok());
    let mut controller = PipelineController::default();
    let initial_procs = controller.active_processes();
    let initial = build_local_snapshot(&config.out_dir, &config.log_path, initial_procs, None);

    let shared = Arc::new(SharedState {
        config,
        r2,
        latest: Mutex::new(initial),
        controller: Mutex::new(controller),
    });

    let sampler_state = Arc::clone(&shared);
    tokio::spawn(async move {
        let mut history: VecDeque<(f64, u64)> = VecDeque::new();
        let interval = Duration::from_secs(sampler_state.config.sample_interval_secs.max(1));
        loop {
            let procs = sampler_state
                .controller
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .active_processes();
            let sample = take_live_sample(
                &sampler_state.config.out_dir,
                &sampler_state.config.log_path,
                sampler_state.r2.as_ref(),
                &mut history,
                procs,
            )
            .await;
            *sampler_state
                .latest
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = sample;
            tokio::time::sleep(interval).await;
        }
    });

    loop {
        let (stream, _) = listener.accept().await?;
        let state = Arc::clone(&shared);
        tokio::spawn(async move {
            let _ = handle_connection(stream, state).await;
        });
    }
}

async fn handle_connection(mut stream: TcpStream, state: Arc<SharedState>) -> Result<()> {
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

    match (method, path) {
        ("POST", "/api/pause") => {
            let killed = state
                .controller
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .stop_processes();
            let resp = if killed.is_empty() {
                ActionResponse {
                    ok: true,
                    message: "流水线已经停了".to_string(),
                }
            } else {
                let aborted = abort_tracked_multipart_uploads(state.r2.as_ref()).await;
                let msg =
                    format!("已中断上传（watcher pid {killed:?}，丢弃 {aborted} 个在途分片）");
                append_event_log(&msg);
                ActionResponse {
                    ok: true,
                    message: msg,
                }
            };
            refresh_process_view(&state);
            let body = serde_json::to_vec(&resp)?;
            write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                &body,
                false,
            )
            .await?;
            return Ok(());
        }
        ("POST", "/api/resume") => {
            let resp = state
                .controller
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .resume(&state.config);
            refresh_process_view(&state);
            let body = serde_json::to_vec(&resp)?;
            write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                &body,
                false,
            )
            .await?;
            return Ok(());
        }
        ("POST", _) => {
            let body = serde_json::to_vec(&ActionResponse {
                ok: false,
                message: format!("未知控制接口：{path}"),
            })?;
            write_response(
                &mut stream,
                "404 Not Found",
                "application/json; charset=utf-8",
                &body,
                false,
            )
            .await?;
            return Ok(());
        }
        ("GET" | "HEAD", "/api/progress") => {
            refresh_process_view(&state);
            let payload = state
                .latest
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let body = serde_json::to_vec(&payload)?;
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
        ("GET" | "HEAD", _) => {}
        _ => {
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
    }

    let Some(file_path) = resolve_static_path(&state.config.static_dir, path) else {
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

fn refresh_process_view(state: &SharedState) {
    let procs = state
        .controller
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .active_processes();
    let mut latest = state.latest.lock().unwrap_or_else(|e| e.into_inner());
    latest.pipeline.running = !procs.is_empty();
    latest.processes = procs;
    latest.updated_at = format_hms(now_unix_secs());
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
