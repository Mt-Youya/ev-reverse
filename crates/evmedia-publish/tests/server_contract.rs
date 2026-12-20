//! End-to-end HTTP contract tests for `evmedia-publish serve`, validating every route and
//! payload field expected by `web/src/types.ts` and `web/src/api.ts`.

use evmedia_publish::server::schema::{ActionResponse, ProgressPayload};
use evmedia_publish::server::{serve_on_listener, ServerConfig};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn http_call(addr: SocketAddr, method: &str, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, body.to_string())
}

#[tokio::test]
async fn server_exposes_full_progress_schema_and_pause_resume_lifecycle() {
    let dir = std::env::temp_dir().join(format!("evmedia_pub_srv_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let static_dir = dir.join("dist");
    let out_dir = dir.join("out");
    let course_dir = out_dir.join("AI 大全栈/AI/项目_LangGraph实现AI漫剧");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::create_dir_all(&course_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<h1>dashboard</h1>").unwrap();
    std::fs::write(course_dir.join("01. intro.mp4"), vec![0u8; 4096]).unwrap();

    let log_path = dir.join("watch-upload.log");
    std::fs::write(
        &log_path,
        "[12:34:56] --- bilibili uploads ---\n[12:35:10]     bilibili uploads done\n[12:35:11] --- r2 uploads ---\n",
    )
    .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let watch_cmd = if cfg!(windows) {
        vec![
            "cmd".to_string(),
            "/C".to_string(),
            "ping -n 30 127.0.0.1".to_string(),
        ]
    } else {
        vec!["sleep".to_string(), "30".to_string()]
    };
    let server = tokio::spawn(serve_on_listener(
        listener,
        ServerConfig {
            bind_addr: addr.to_string(),
            static_dir,
            out_dir,
            log_path,
            sample_interval_secs: 60,
            watch_command: Some(watch_cmd),
        },
    ));

    // 1. Static files + path traversal protection + 405
    let (code, html) = http_call(addr, "GET", "/").await;
    assert_eq!(code, 200);
    assert!(html.contains("dashboard"));
    let (code, _) = http_call(addr, "GET", "/../Cargo.toml").await;
    assert_eq!(code, 404);
    let (code, _) = http_call(addr, "DELETE", "/api/progress").await;
    assert_eq!(code, 405);

    // 2. Initial /api/progress matches full web/src/types.ts ProgressPayload schema
    let (code, body) = http_call(addr, "GET", "/api/progress").await;
    assert_eq!(code, 200);
    let payload: ProgressPayload = serde_json::from_str(&body).unwrap();
    assert_eq!(payload.total.files, 1);
    assert_eq!(payload.total.bytes, 4096);
    assert_eq!(payload.collections.len(), 3);
    assert_eq!(payload.collections[0].title, "漫剧");
    assert_eq!(payload.collections[0].files, 1);
    assert!(payload.bili_done);
    assert_eq!(
        payload.stage.as_ref().map(|s| s.stage.as_str()),
        Some("r2 uploads")
    );
    assert_eq!(
        payload.stage.as_ref().and_then(|s| s.last_time.as_deref()),
        Some("12:35:11")
    );
    assert!(!payload.pipeline.running);

    // 3. POST /api/resume starts managed watcher and flips pipeline.running -> true
    let (code, body) = http_call(addr, "POST", "/api/resume").await;
    assert_eq!(code, 200);
    let resumed: ActionResponse = serde_json::from_str(&body).unwrap();
    assert!(resumed.ok, "resume failed: {}", resumed.message);

    let (_, body) = http_call(addr, "GET", "/api/progress").await;
    let running_payload: ProgressPayload = serde_json::from_str(&body).unwrap();
    assert!(running_payload.pipeline.running);
    assert!(!running_payload.processes.is_empty());

    // Duplicate resume must refuse while running
    let (_, body) = http_call(addr, "POST", "/api/resume").await;
    let dup: ActionResponse = serde_json::from_str(&body).unwrap();
    assert!(!dup.ok);

    // 4. POST /api/pause stops watcher cleanly and flips pipeline.running -> false
    let (code, body) = http_call(addr, "POST", "/api/pause").await;
    assert_eq!(code, 200);
    let paused: ActionResponse = serde_json::from_str(&body).unwrap();
    assert!(paused.ok);

    let (_, body) = http_call(addr, "GET", "/api/progress").await;
    let stopped_payload: ProgressPayload = serde_json::from_str(&body).unwrap();
    assert!(!stopped_payload.pipeline.running);
    assert!(stopped_payload.processes.is_empty());

    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
