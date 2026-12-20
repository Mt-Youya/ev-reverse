//! HTTP JSON payload types and watch-log parser matching `web/src/types.ts`.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotalProgress {
    pub files: usize,
    pub bytes: u64,
    pub done_files: usize,
    pub done_bytes: u64,
    pub inflight_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionProgress {
    pub title: String,
    pub prefix: String,
    pub files: usize,
    pub bytes: u64,
    pub done_files: usize,
    pub done_bytes: u64,
    pub inflight_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InflightRow {
    pub title: String,
    pub name: String,
    pub bytes: u64,
    pub size: u64,
    pub age: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentRow {
    pub title: String,
    pub name: String,
    pub bytes: u64,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageInfo {
    pub stage: String,
    pub last_time: Option<String>,
    pub mtime: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessChip {
    pub pid: u32,
    pub what: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineState {
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressPayload {
    pub total: TotalProgress,
    pub collections: Vec<CollectionProgress>,
    pub inflight: Vec<InflightRow>,
    pub recent: Vec<RecentRow>,
    pub speed_bps: f64,
    pub speed_samples: Vec<[f64; 2]>,
    pub updated_at: String,
    pub stage: Option<StageInfo>,
    pub bili_done: bool,
    pub processes: Vec<ProcessChip>,
    pub pipeline: PipelineState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResponse {
    pub ok: bool,
    pub message: String,
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn format_hms(epoch_secs: i64) -> String {
    let day_secs = epoch_secs.rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}",
        day_secs / 3600,
        (day_secs % 3600) / 60,
        day_secs % 60
    )
}

pub fn format_hm(epoch_secs: i64) -> String {
    let day_secs = epoch_secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day_secs / 3600, (day_secs % 3600) / 60)
}

/// Parse the watcher log tail (`--- <stage> ---`, `[HH:MM:SS]`, `bilibili uploads done`).
pub fn parse_watch_log(log_path: &Path) -> (StageInfo, bool) {
    let Ok(bytes) = std::fs::read(log_path) else {
        return (
            StageInfo {
                stage: "未启动".to_string(),
                last_time: None,
                mtime: None,
            },
            false,
        );
    };
    let tail_start = bytes.len().saturating_sub(8000);
    let text = String::from_utf8_lossy(&bytes[tail_start..]);
    let mut stage = None;
    let mut last_time = None;
    for line in text.lines().rev() {
        let trimmed = line.trim();
        if stage.is_none() {
            if let Some(after) = trimmed.split("---").nth(1) {
                let name = after.trim();
                if !name.is_empty() && trimmed.matches("---").count() >= 2 {
                    stage = Some(name.to_string());
                }
            }
        }
        if last_time.is_none() && trimmed.starts_with('[') && trimmed.len() >= 10 {
            let candidate = &trimmed[1..9];
            if trimmed.as_bytes()[9] == b']'
                && candidate.as_bytes()[2] == b':'
                && candidate.as_bytes()[5] == b':'
            {
                last_time = Some(candidate.to_string());
            }
        }
        if stage.is_some() && last_time.is_some() {
            break;
        }
    }
    let mtime = std::fs::metadata(log_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| format_hms(d.as_secs() as i64));
    (
        StageInfo {
            stage: stage.unwrap_or_else(|| "unknown".to_string()),
            last_time,
            mtime,
        },
        text.contains("bilibili uploads done"),
    )
}
