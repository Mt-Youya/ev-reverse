//! Local inventory and live R2 progress sampling.

use super::schema::{
    format_hm, format_hms, now_unix_secs, parse_watch_log, CollectionProgress, InflightRow,
    PipelineState, ProcessChip, ProgressPayload, RecentRow, TotalProgress,
};
use evmedia_publish_core::collections::{r2_prefix, PROGRESS_COLLECTIONS, R2_BY_COLLECTION};
use evmedia_publish_core::norm::is_video_path;
use evmedia_publish_core::r2::{parse_rfc3339_utc_secs, R2Client};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

fn scan_folder_files(dir: &Path) -> HashMap<String, u64> {
    let mut files = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            for (k, v) in scan_folder_files(&path) {
                files.insert(k, v);
            }
        } else if path.is_file() && is_video_path(&path) {
            if let (Some(name), Ok(meta)) =
                (path.file_name().and_then(|n| n.to_str()), path.metadata())
            {
                files.insert(name.to_string(), meta.len());
            }
        }
    }
    files
}

fn tracked_collections(out_dir: &Path) -> Vec<(String, String, String)> {
    let mut list: Vec<(String, String, String)> = Vec::new();
    for &(title, rel) in PROGRESS_COLLECTIONS {
        if let Some(prefix) = r2_prefix(rel) {
            list.push((title.to_string(), rel.to_string(), prefix.to_string()));
        }
    }
    for &(rel, prefix) in R2_BY_COLLECTION {
        if list.iter().any(|(_, r, _)| r == rel) {
            continue;
        }
        let folder = out_dir.join(rel);
        if folder.is_dir() && !scan_folder_files(&folder).is_empty() {
            let title = rel.rsplit('/').next().unwrap_or(rel).to_string();
            list.push((title, rel.to_string(), prefix.to_string()));
        }
    }
    list
}

fn spark_points(history: &VecDeque<(f64, u64)>) -> Vec<[f64; 2]> {
    let mut pts = Vec::new();
    for idx in 1..history.len() {
        let (t0, b0) = history[idx - 1];
        let (t1, b1) = history[idx];
        let span = t1 - t0;
        if span <= 0.0 {
            continue;
        }
        let mb_s = (b1.saturating_sub(b0) as f64 / span) / (1024.0 * 1024.0);
        pts.push([(t1 * 1000.0).round(), (mb_s * 10.0).round() / 10.0]);
    }
    if pts.len() > 90 {
        pts.drain(..pts.len() - 90);
    }
    pts
}

/// Build an immediate local-only snapshot (used before the first R2 sample returns or offline).
pub fn build_local_snapshot(
    out_dir: &Path,
    log_path: &Path,
    processes: Vec<ProcessChip>,
    error: Option<String>,
) -> ProgressPayload {
    let tracked = tracked_collections(out_dir);
    let mut collections = Vec::new();
    let (mut total_files, mut total_bytes) = (0usize, 0u64);
    for (title, rel, prefix) in tracked {
        let files_map = scan_folder_files(&out_dir.join(&rel));
        let files = files_map.len();
        let bytes: u64 = files_map.values().sum();
        total_files += files;
        total_bytes += bytes;
        collections.push(CollectionProgress {
            title,
            prefix,
            files,
            bytes,
            done_files: 0,
            done_bytes: 0,
            inflight_bytes: 0,
        });
    }
    let (stage, bili_done) = parse_watch_log(log_path);
    let running = !processes.is_empty();
    ProgressPayload {
        total: TotalProgress {
            files: total_files,
            bytes: total_bytes,
            done_files: 0,
            done_bytes: 0,
            inflight_bytes: 0,
        },
        collections,
        inflight: Vec::new(),
        recent: Vec::new(),
        speed_bps: 0.0,
        speed_samples: Vec::new(),
        updated_at: format_hms(now_unix_secs()),
        stage: Some(stage),
        bili_done,
        processes,
        pipeline: PipelineState { running },
        error,
    }
}

/// Take a full live sample, combining local disk files, R2 completed/multipart state, watch log,
/// and running pipeline processes.
pub async fn take_live_sample(
    out_dir: &Path,
    log_path: &Path,
    r2: Option<&R2Client>,
    history: &mut VecDeque<(f64, u64)>,
    processes: Vec<ProcessChip>,
) -> ProgressPayload {
    let Some(client) = r2 else {
        return build_local_snapshot(out_dir, log_path, processes, None);
    };

    let tracked = tracked_collections(out_dir);
    let now_secs = now_unix_secs();
    let mut completed: HashMap<String, HashMap<String, (u64, i64)>> = HashMap::new();
    for (_, _, prefix) in &tracked {
        let mut map = HashMap::new();
        match client.list_objects(prefix).await {
            Ok(objs) => {
                for obj in objs {
                    let bare = obj.key.rsplit('/').next().unwrap_or(&obj.key);
                    if !is_video_path(Path::new(bare)) {
                        continue;
                    }
                    let ts = obj
                        .last_modified
                        .as_deref()
                        .and_then(parse_rfc3339_utc_secs)
                        .unwrap_or(0);
                    map.insert(bare.to_string(), (obj.size, ts));
                }
            }
            Err(err) => {
                return build_local_snapshot(out_dir, log_path, processes, Some(err.to_string()));
            }
        }
        completed.insert(prefix.clone(), map);
    }

    let mut raw_inflight: Vec<(String, String, u64, i64)> = Vec::new();
    if let Ok(uploads) = client.list_multipart_uploads("").await {
        for up in uploads {
            let Some((_, _, prefix)) = tracked.iter().find(|(_, _, p)| up.key.starts_with(p))
            else {
                continue;
            };
            if let Ok(parts) = client.list_parts(&up.key, &up.upload_id).await {
                if parts.is_empty() {
                    continue;
                }
                let bytes: u64 = parts.iter().map(|p| p.size).sum();
                let last_ts = parts
                    .iter()
                    .filter_map(|p| p.last_modified.as_deref().and_then(parse_rfc3339_utc_secs))
                    .max()
                    .unwrap_or(now_secs);
                let name = up.key.rsplit('/').next().unwrap_or(&up.key).to_string();
                raw_inflight.push((prefix.clone(), name, bytes, last_ts));
            }
        }
    }

    let mut collections = Vec::new();
    let mut inflight_rows = Vec::new();
    let mut recent_raw: Vec<(String, String, u64, i64)> = Vec::new();
    let (mut total_files, mut total_bytes, mut done_files, mut done_bytes) = (0, 0, 0, 0);

    for (title, rel, prefix) in tracked {
        let local_files = scan_folder_files(&out_dir.join(&rel));
        let done_map = completed.get(&prefix);
        let c_files = local_files.len();
        let c_bytes: u64 = local_files.values().sum();
        let mut c_done_files = 0usize;
        let mut c_done_bytes = 0u64;
        for (name, &sz) in &local_files {
            if done_map.is_some_and(|m| m.contains_key(name)) {
                c_done_files += 1;
                c_done_bytes += sz;
            }
        }
        let mut c_inflight = 0u64;
        for (p, name, bytes, last_ts) in &raw_inflight {
            if p != &prefix || done_map.is_some_and(|m| m.contains_key(name)) {
                continue;
            }
            c_inflight += *bytes;
            if let Some(&size) = local_files.get(name) {
                inflight_rows.push(InflightRow {
                    title: title.clone(),
                    name: name.clone(),
                    bytes: *bytes,
                    size,
                    age: (now_secs - *last_ts).max(0),
                });
            }
        }
        if let Some(m) = done_map {
            for (name, &(sz, ts)) in m {
                recent_raw.push((title.clone(), name.clone(), sz, ts));
            }
        }
        total_files += c_files;
        total_bytes += c_bytes;
        done_files += c_done_files;
        done_bytes += c_done_bytes;
        collections.push(CollectionProgress {
            title,
            prefix,
            files: c_files,
            bytes: c_bytes,
            done_files: c_done_files,
            done_bytes: c_done_bytes,
            inflight_bytes: c_inflight,
        });
    }

    inflight_rows.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    recent_raw.sort_by_key(|a| std::cmp::Reverse(a.3));
    let recent: Vec<RecentRow> = recent_raw
        .into_iter()
        .take(8)
        .map(|(title, name, bytes, ts)| RecentRow {
            title,
            name,
            bytes,
            at: format_hm(ts),
        })
        .collect();

    let inflight_total: u64 = inflight_rows.iter().map(|r| r.bytes).sum();
    let now_f = now_secs as f64;
    history.push_back((now_f, done_bytes + inflight_total));
    while history.front().is_some_and(|(t, _)| now_f - *t > 300.0) {
        history.pop_front();
    }
    let speed_bps = if history.len() >= 2 {
        let (t0, b0) = *history.front().unwrap();
        let (t1, b1) = *history.back().unwrap();
        if t1 - t0 >= 20.0 {
            b1.saturating_sub(b0) as f64 / (t1 - t0)
        } else {
            0.0
        }
    } else {
        0.0
    };

    let (stage, bili_done) = parse_watch_log(log_path);
    let running = !processes.is_empty();
    ProgressPayload {
        total: TotalProgress {
            files: total_files,
            bytes: total_bytes,
            done_files,
            done_bytes,
            inflight_bytes: inflight_total,
        },
        collections,
        inflight: inflight_rows,
        recent,
        speed_bps,
        speed_samples: spark_points(history),
        updated_at: format_hms(now_secs),
        stage: Some(stage),
        bili_done,
        processes,
        pipeline: PipelineState { running },
        error: None,
    }
}
