//! Bilibili `biliup` CLI wrapper: listing (with optional disk cache), part durations, uploading,
//! duplicate detection, and orphan archive auditing.

pub mod audit;
pub mod upload;

use crate::collections::{active_bvs, is_superseded, part_alias, BILI_BY_COLLECTION};
use crate::norm::norm;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub use audit::{
    classify_part_duplicates, find_orphan_candidates, DuplicateReport, OrphanCandidate,
};
pub use upload::{
    build_biliup_args, execute_bili_plan, plan_bili_uploads, BiliAction, BiliPlanItem,
    BiliUploadOutcome,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub bv: String,
    pub title: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct ArchiveInfo {
    pub bv: String,
    pub parts: HashMap<String, Vec<f64>>,
}

#[derive(Debug, Clone)]
pub struct BiliClient {
    pub biliup_bin: PathBuf,
    pub cookies: PathBuf,
}

impl BiliClient {
    pub fn from_env_or_default() -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let default_bin = if cfg!(windows) {
            home.join(".biliup").join("bin").join("biliup.exe")
        } else {
            home.join(".biliup").join("bin").join("biliup")
        };
        let biliup_bin = std::env::var_os("BILIUP_BIN")
            .map(PathBuf::from)
            .unwrap_or(default_bin);
        let cookies = std::env::var_os("BILIUP_COOKIES")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".biliup").join("cookies.json"));
        Self {
            biliup_bin,
            cookies,
        }
    }

    pub(crate) fn run_biliup(&self, args: &[String]) -> Result<(i32, String, String)> {
        let output = Command::new(&self.biliup_bin)
            .arg("-u")
            .arg(&self.cookies)
            .args(args)
            .output()
            .with_context(|| format!("failed to execute {}", self.biliup_bin.display()))?;
        let code = output.status.code().unwrap_or(-1);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        Ok((code, stdout, stderr))
    }

    /// Fetch the account's archive listing via `biliup list --max-pages 60`.
    ///
    /// Refuses empty stdout or HTTP 412 responses with an explicit `Err` (fixes bug `b56e88d`).
    pub fn fetch_listing(&self) -> Result<Vec<ArchiveEntry>> {
        let args = ["list", "--max-pages", "60"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        let (code, stdout, stderr) = self.run_biliup(&args)?;
        if stderr.contains("412") {
            bail!("biliup list hit HTTP 412 from Bilibili: {stderr}");
        }
        let entries = parse_listing(&stdout).with_context(|| {
            format!("biliup list returned no valid archives (exit={code}, stderr={stderr})")
        })?;
        Ok(entries)
    }

    /// Fetch the archive listing with a disk cache (`max_age_minutes == 0` forces a live read).
    pub fn fetch_listing_cached(
        &self,
        cache_path: &Path,
        max_age_minutes: u64,
        allow_stale_on_error: bool,
    ) -> Result<Vec<ArchiveEntry>> {
        if max_age_minutes > 0 {
            if let Ok(meta) = std::fs::metadata(cache_path) {
                if let Ok(modified) = meta.modified() {
                    let age = SystemTime::now()
                        .duration_since(modified)
                        .unwrap_or(Duration::MAX);
                    if age <= Duration::from_secs(max_age_minutes * 60) {
                        if let Ok(raw) = std::fs::read_to_string(cache_path) {
                            if let Ok(entries) = parse_listing(&raw) {
                                return Ok(entries);
                            }
                        }
                    }
                }
            }
        }
        match self.fetch_listing() {
            Ok(entries) => {
                if let Some(parent) = cache_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let serialized: String = entries
                    .iter()
                    .map(|e| format!("{}\t{}\t{}\n", e.bv, e.title, e.status))
                    .collect();
                let _ = std::fs::write(cache_path, serialized);
                Ok(entries)
            }
            Err(err) => {
                if allow_stale_on_error {
                    if let Ok(raw) = std::fs::read_to_string(cache_path) {
                        if let Ok(entries) = parse_listing(&raw) {
                            return Ok(entries);
                        }
                    }
                }
                Err(err)
            }
        }
    }

    /// Fetch all parts of a Bilibili submission (`biliup show <bv>`), keeping EVERY duration per
    /// normalized part title (fixes bug `aa2ffa5`).
    pub fn bili_parts(&self, bv: &str) -> Result<HashMap<String, Vec<f64>>> {
        let args = vec!["show".to_string(), bv.to_string()];
        let (code, stdout, stderr) = self.run_biliup(&args)?;
        if stdout.trim().is_empty() {
            bail!("biliup show {bv} returned empty stdout (exit={code}, stderr={stderr})");
        }
        parse_show_parts(&stdout)
    }

    /// Fetch ordered `(raw_title, Option<duration_seconds>)` pairs for duplicate auditing.
    pub fn bili_raw_parts(&self, bv: &str) -> Result<Vec<(String, Option<f64>)>> {
        let args = vec!["show".to_string(), bv.to_string()];
        let (code, stdout, stderr) = self.run_biliup(&args)?;
        if stdout.trim().is_empty() {
            bail!("biliup show {bv} returned empty stdout (exit={code}, stderr={stderr})");
        }
        parse_show_raw_parts(&stdout)
    }

    /// Build `collection_title -> ArchiveInfo` for `wanted` collection titles, respecting
    /// `SUPERSEDED` and avoiding `fetch_listing` whenever all wanted collections already have active BVs.
    pub fn archive_index(&self, wanted: &HashSet<String>) -> Result<HashMap<String, ArchiveInfo>> {
        build_archive_index(wanted, |bv| self.bili_parts(bv), || self.fetch_listing())
    }
}

/// Parse `biliup list` stdout into `ArchiveEntry` rows.
///
/// Refuses empty stdout or listings with zero `BV` rows with an explicit `Err` (fixes bug `b56e88d`).
pub fn parse_listing(stdout: &str) -> Result<Vec<ArchiveEntry>> {
    let mut entries = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("BV") {
            continue;
        }
        let fields: Vec<&str> = trimmed.split('\t').collect();
        if fields.len() >= 2 {
            entries.push(ArchiveEntry {
                bv: fields[0].trim().to_string(),
                title: fields[1].trim().to_string(),
                status: fields.get(2).map(|s| s.trim()).unwrap_or("").to_string(),
            });
        }
    }
    if entries.is_empty() {
        bail!(
            "biliup list returned no BV archives (possible HTTP 412); refusing to treat account as empty"
        );
    }
    Ok(entries)
}

/// Parse `biliup show <bv>` JSON output into ordered `(title, Option<duration>)` pairs.
pub fn parse_show_raw_parts(stdout: &str) -> Result<Vec<(String, Option<f64>)>> {
    let Some(brace) = stdout.find('{') else {
        bail!("biliup show output contained no JSON object");
    };
    let value: Value = serde_json::from_str(&stdout[brace..])
        .context("failed to parse JSON from biliup show output")?;
    let mut out = Vec::new();
    if let Some(videos) = value.get("videos").and_then(Value::as_array) {
        for v in videos {
            let title = v
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let duration = v
                .get("duration")
                .and_then(|d| d.as_f64().or_else(|| d.as_i64().map(|i| i as f64)));
            out.push((title, duration));
        }
    }
    Ok(out)
}

/// Parse `biliup show <bv>` JSON output into `norm(part_title) -> Vec<duration_seconds>`.
///
/// Keeps every duration carrying the same normalized title so chaptered courses with repeated
/// episode titles (`06. APIs` in multiple chapters) never overwrite each other (fixes bug `aa2ffa5`).
pub fn parse_show_parts(stdout: &str) -> Result<HashMap<String, Vec<f64>>> {
    let mut map: HashMap<String, Vec<f64>> = HashMap::new();
    for (title, duration) in parse_show_raw_parts(stdout)? {
        let entry = map.entry(norm(&title)).or_default();
        if let Some(sec) = duration {
            entry.push(sec);
        }
    }
    Ok(map)
}

/// Pure, injectable core of `archive_index` for deterministic testing.
pub fn build_archive_index<F, L>(
    wanted: &HashSet<String>,
    mut fetch_parts: F,
    fetch_listing: L,
) -> Result<HashMap<String, ArchiveInfo>>
where
    F: FnMut(&str) -> Result<HashMap<String, Vec<f64>>>,
    L: FnOnce() -> Result<Vec<ArchiveEntry>>,
{
    let mut index: HashMap<String, ArchiveInfo> = HashMap::new();
    let mut unknown: HashSet<String> = HashSet::new();

    for &(rel, _) in BILI_BY_COLLECTION {
        let title = rel.rsplit('/').next().unwrap_or(rel).to_string();
        if !wanted.contains(&title) {
            continue;
        }
        let known = active_bvs(rel);
        if let Some(bv) = known.first() {
            let parts = fetch_parts(bv)?;
            index.insert(
                title,
                ArchiveInfo {
                    bv: (*bv).to_string(),
                    parts,
                },
            );
        } else {
            unknown.insert(title);
        }
    }

    if unknown.is_empty() {
        return Ok(index);
    }

    for entry in fetch_listing()? {
        if !unknown.contains(&entry.title) || is_superseded(&entry.bv) {
            continue;
        }
        let parts = fetch_parts(&entry.bv)?;
        let count: usize = parts.values().map(|v| v.len().max(1)).sum();
        let existing_count: usize = index
            .get(&entry.title)
            .map(|info| info.parts.values().map(|v| v.len().max(1)).sum())
            .unwrap_or(0);
        if count >= existing_count {
            index.insert(
                entry.title,
                ArchiveInfo {
                    bv: entry.bv,
                    parts,
                },
            );
        }
    }
    Ok(index)
}

/// Check whether `file_name` is already present in `parts`, honoring `PART_ALIASES`.
pub fn is_part_present(
    collection_title: &str,
    file_name: &str,
    parts: &HashMap<String, Vec<f64>>,
) -> bool {
    if parts.contains_key(&norm(file_name)) {
        return true;
    }
    if let Some(alias) = part_alias(collection_title, file_name) {
        if parts.contains_key(&norm(alias)) {
            return true;
        }
    }
    false
}
