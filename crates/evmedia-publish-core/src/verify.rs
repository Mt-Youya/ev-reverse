//! Dual-platform (R2 + Bilibili) verification and race-safe local file deletion.

use crate::norm::{course_order_key, is_video_path, norm};
use crate::r2::{verify_file_etag, DEFAULT_PART_SIZE};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DURATION_TOLERANCE_SECS: f64 = 3.0;

#[derive(Debug, Default, Clone)]
pub struct VerifyReport {
    pub removable: Vec<(String, PathBuf, u64)>,
    pub blocked: Vec<(String, PathBuf, &'static str)>,
    pub gone: usize,
    pub total_local: usize,
}

/// Build `bare_file_name -> Vec<full_key>` for unique-fallback lookup in `lookup_r2_object`.
pub fn build_r2_name_index(
    remote: &HashMap<String, (u64, String)>,
) -> HashMap<String, Vec<String>> {
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    for key in remote.keys() {
        let bare = key.rsplit('/').next().unwrap_or(key).to_string();
        by_name.entry(bare).or_default().push(key.clone());
    }
    by_name
}

/// Look up an R2 object for a local file.
///
/// Prefers the exact key `prefix + rel_posix` that the uploader writes, and falls back to bare
/// `file_name` ONLY when exactly one remote object carries that name (fixes bug `8467572`).
pub fn lookup_r2_object<'a>(
    remote: &'a HashMap<String, (u64, String)>,
    by_name: &HashMap<String, Vec<String>>,
    prefix: &str,
    rel_posix: &str,
    file_name: &str,
) -> Option<&'a (u64, String)> {
    let exact = format!("{prefix}{rel_posix}");
    if let Some(entry) = remote.get(&exact) {
        return Some(entry);
    }
    let candidates = by_name.get(file_name)?;
    if candidates.len() == 1 {
        remote.get(&candidates[0])
    } else {
        None
    }
}

/// Return true if Bilibili has any part matching `norm(title)` whose duration is within `tolerance`
/// seconds of `local_duration` (fixes bug `aa2ffa5`).
pub fn bili_duration_matches(
    title: &str,
    local_duration: Option<f64>,
    parts: &HashMap<String, Vec<f64>>,
    tolerance: f64,
) -> bool {
    let Some(local_sec) = local_duration else {
        return false;
    };
    let Some(durations) = parts.get(&norm(title)) else {
        return false;
    };
    durations
        .iter()
        .any(|&remote_sec| (local_sec - remote_sec).abs() <= tolerance)
}

/// Probe media duration in seconds using `ffprobe`.
pub fn probe_duration_ffprobe(path: &Path) -> Option<f64> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()
}

/// Recursively collect video files under `folder`, sorted naturally by `course_order_key`.
pub fn collect_local_videos(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_recursive(folder, &mut out);
    out.sort_by(|a, b| {
        let ra = a.strip_prefix(folder).unwrap_or(a);
        let rb = b.strip_prefix(folder).unwrap_or(b);
        course_order_key(ra).cmp(&course_order_key(rb))
    });
    out
}

fn collect_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_recursive(&path, out);
        } else if path.is_file() && is_video_path(&path) {
            out.push(path);
        }
    }
}

/// Verify all local video files in `folder` against both R2 (`remote`) and Bilibili (`parts`).
///
/// Tolerates `ErrorKind::NotFound` if a concurrent cleanup pass removes a file mid-scan
/// (fixes bugs `37dc83c` & `b3799aa`).
pub fn verify_collection<F>(
    collection_name: &str,
    folder: &Path,
    prefix: &str,
    remote: &HashMap<String, (u64, String)>,
    parts: &HashMap<String, Vec<f64>>,
    mut duration_fn: F,
) -> VerifyReport
where
    F: FnMut(&Path) -> Option<f64>,
{
    let mut report = VerifyReport::default();
    if !folder.is_dir() {
        return report;
    }
    let by_name = build_r2_name_index(remote);
    let locals = collect_local_videos(folder);
    report.total_local = locals.len();

    for path in locals {
        let rel = path.strip_prefix(folder).unwrap_or(&path);
        let rel_posix = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();

        let size = match std::fs::metadata(&path) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                report.gone += 1;
                continue;
            }
            Err(_) => {
                report
                    .blocked
                    .push((collection_name.to_string(), path, "IO"));
                continue;
            }
        };

        let r2_ok = match lookup_r2_object(remote, &by_name, prefix, &rel_posix, &file_name) {
            Some((remote_size, etag)) => {
                match verify_file_etag(&path, *remote_size, etag, DEFAULT_PART_SIZE) {
                    Ok(matched) => matched,
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        report.gone += 1;
                        continue;
                    }
                    Err(_) => false,
                }
            }
            None => false,
        };

        let bili_ok = if parts.contains_key(&norm(&file_name)) {
            bili_duration_matches(
                &file_name,
                duration_fn(&path),
                parts,
                DURATION_TOLERANCE_SECS,
            )
        } else {
            false
        };

        if r2_ok && bili_ok {
            report
                .removable
                .push((collection_name.to_string(), path, size));
        } else {
            let reason = if !r2_ok { "R2" } else { "B站" };
            report
                .blocked
                .push((collection_name.to_string(), path, reason));
        }
    }
    report
}

/// Delete verified local files, tolerating `ErrorKind::NotFound` if another concurrent pass
/// already deleted the file (fixes bugs `37dc83c` & `b3799aa`).
///
/// Returns `(deleted_count, freed_bytes, already_gone_count)`.
pub fn safe_delete_files(paths: &[PathBuf]) -> (usize, u64, usize) {
    let mut deleted = 0usize;
    let mut freed = 0u64;
    let mut gone = 0usize;

    for path in paths {
        let size = match std::fs::metadata(path) {
            Ok(meta) => meta.len(),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                gone += 1;
                continue;
            }
            Err(_) => continue,
        };
        match std::fs::remove_file(path) {
            Ok(()) => {
                deleted += 1;
                freed += size;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                gone += 1;
            }
            Err(_) => {}
        }
    }
    (deleted, freed, gone)
}
