//! Incremental Bilibili upload and append planner/executor.
//!
//! Enforces three invariants learned from historical incidents:
//! 1. Chapters and episodes are ordered numerically via `course_order_key`.
//! 2. Both `upload` and `append` always pass `--extra-fields {"watermark":{"state":0}}`.
//! 3. All submissions pass `--is-only-self 1` so new archives start private.

use super::{is_part_present, ArchiveInfo, BiliClient};
use crate::collections::{BILI_TAGS, BILI_TID, WATERMARK_OFF};
use crate::norm::course_order_key;
use crate::verify::collect_local_videos;
use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BiliAction {
    Upload,
    Append(String),
}

#[derive(Debug, Clone)]
pub struct BiliPlanItem {
    pub action: BiliAction,
    pub collection: String,
    pub title: String,
    pub tags: String,
    pub videos: Vec<PathBuf>,
    pub cover: Option<PathBuf>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct BiliUploadOutcome {
    pub collection: String,
    pub exit_code: i32,
    pub summary_lines: Vec<String>,
    pub stderr_tail: String,
}

/// Build the incremental upload/append plan for all configured collections under `out_dir`.
pub fn plan_bili_uploads(
    out_dir: &Path,
    only: &[String],
    skip: &[String],
    index: &HashMap<String, ArchiveInfo>,
) -> Vec<BiliPlanItem> {
    let mut todo = Vec::new();
    for &(rel, tags) in BILI_TAGS {
        if !only.is_empty() && !only.iter().any(|k| rel.contains(k.as_str())) {
            continue;
        }
        if skip.iter().any(|k| rel.contains(k.as_str())) {
            continue;
        }
        let folder = out_dir.join(rel);
        if !folder.is_dir() {
            continue;
        }
        let mut videos = collect_local_videos(&folder);
        videos.sort_by_key(|p| {
            let rel_path = p.strip_prefix(&folder).unwrap_or(p.as_path());
            course_order_key(rel_path)
        });
        if videos.is_empty() {
            continue;
        }
        let title = folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(rel)
            .to_string();
        let cover_path = folder
            .join("封面")
            .join(format!("{title}-合集封面-16x9.png"));
        let cover = cover_path.is_file().then_some(cover_path);

        let (action, selected) = match index.get(&title) {
            None => (BiliAction::Upload, videos),
            Some(info) => {
                let missing: Vec<PathBuf> = videos
                    .into_iter()
                    .filter(|p| {
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        !is_part_present(&title, fname, &info.parts)
                    })
                    .collect();
                if missing.is_empty() {
                    continue;
                }
                (BiliAction::Append(info.bv.clone()), missing)
            }
        };

        let total_bytes = selected
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        todo.push(BiliPlanItem {
            action,
            collection: rel.to_string(),
            title,
            tags: tags.to_string(),
            videos: selected,
            cover,
            total_bytes,
        });
    }
    todo
}

/// Construct the exact `biliup` subcommand argv (excluding `-u <cookies>`).
pub fn build_biliup_args(item: &BiliPlanItem) -> Vec<String> {
    let mut args = match &item.action {
        BiliAction::Upload => vec![
            "upload".to_string(),
            "--title".to_string(),
            item.title.clone(),
            "--tid".to_string(),
            BILI_TID.to_string(),
            "--tag".to_string(),
            item.tags.clone(),
        ],
        BiliAction::Append(bv) => vec!["append".to_string(), "--vid".to_string(), bv.clone()],
    };
    if let Some(cover) = &item.cover {
        args.push("--cover".to_string());
        args.push(cover.to_string_lossy().into_owned());
    }
    if matches!(item.action, BiliAction::Append(_)) {
        args.push("--title".to_string());
        args.push(item.title.clone());
        args.push("--tid".to_string());
        args.push(BILI_TID.to_string());
        args.push("--tag".to_string());
        args.push(item.tags.clone());
    }
    args.push("--extra-fields".to_string());
    args.push(WATERMARK_OFF.to_string());
    args.push("--is-only-self".to_string());
    args.push("1".to_string());
    for video in &item.videos {
        args.push(video.to_string_lossy().into_owned());
    }
    args
}

/// Execute a single planned upload or append via `biliup`.
pub fn execute_bili_plan(client: &BiliClient, item: &BiliPlanItem) -> Result<BiliUploadOutcome> {
    let args = build_biliup_args(item);
    let (code, stdout, stderr) = client.run_biliup(&args)?;
    let summary_lines = stdout
        .lines()
        .filter(|line| {
            line.contains("投稿成功")
                || line.contains("ResponseData")
                || line.contains("Upload completed")
                || line.contains("bvid")
        })
        .map(|l| l.trim().chars().rev().take(160).collect::<String>())
        .map(|rev| rev.chars().rev().collect::<String>())
        .collect();
    let stderr_tail = stderr
        .chars()
        .rev()
        .take(400)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    Ok(BiliUploadOutcome {
        collection: item.collection.clone(),
        exit_code: code,
        summary_lines,
        stderr_tail,
    })
}
