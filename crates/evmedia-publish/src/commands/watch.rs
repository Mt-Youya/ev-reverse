//! Missing-lesson export runner and periodic upload/cleanup watchdog loop.

use super::bili::bili_upload;
use super::ops::{clean_work, verify_delete};
use super::r2::r2_upload_all;
use anyhow::{bail, Result};
use evmedia_publish::gaps::plan_export_missing;
use evmedia_publish::server::schema::{format_hms, now_unix_secs};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[allow(clippy::too_many_arguments)]
pub fn export_missing(
    evmedia_bin: &Path,
    session: &Path,
    index_path: &Path,
    catalog_path: &Path,
    courses_path: &Path,
    out_dir: &Path,
    work_dir: &Path,
    from_cache: bool,
    only: &[String],
    smallest_first: bool,
    limit: usize,
    jobs: usize,
    attempts: usize,
    apply: bool,
) -> Result<()> {
    let lessons = plan_export_missing(
        index_path,
        catalog_path,
        courses_path,
        out_dir,
        work_dir,
        from_cache,
        only,
        smallest_first,
        limit,
    )?;
    for l in &lessons {
        println!(
            "{:<30} file={:<9} {}",
            l.course.chars().take(30).collect::<String>(),
            l.file_id,
            l.title
        );
    }
    let verb = if from_cache {
        "publish from cache"
    } else {
        "download"
    };
    println!("\n{} lesson(s) to {verb}", lessons.len());
    if !apply {
        println!("dry run: pass --apply to execute");
        return Ok(());
    }

    let mut failures = 0usize;
    for (idx, lesson) in lessons.iter().enumerate() {
        if let Some(parent) = lesson.output.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut ok = false;
        for attempt in 1..=attempts.max(1) {
            let mut cmd = Command::new(evmedia_bin);
            cmd.args([
                "export-evs",
                "--session",
                &session.display().to_string(),
                "--account",
                &lesson.account_id,
                "--course",
                &lesson.course_id,
                "--file",
                &lesson.file_id,
                "--output",
                &lesson.output.display().to_string(),
                "--work",
                &lesson.work.display().to_string(),
                "--jobs",
                &jobs.to_string(),
            ]);
            if from_cache {
                cmd.args(["--phase", "publish"]);
            }
            println!(
                "[{}/{}] {} :: {} (attempt {attempt})",
                idx + 1,
                lessons.len(),
                lesson.course,
                lesson.title
            );
            if cmd
                .status()
                .is_ok_and(|s| s.success() && lesson.output.exists())
            {
                ok = true;
                break;
            }
        }
        if !ok {
            failures += 1;
        }
    }
    if failures > 0 {
        bail!("{failures} lesson(s) failed during {verb}");
    }
    Ok(())
}

pub struct WatchOptions {
    pub out_dir: PathBuf,
    pub work_dir: PathBuf,
    pub catalog: PathBuf,
    pub log_file: PathBuf,
    pub loop_minutes: u64,
    pub skip_upload: bool,
    pub no_cleanup: bool,
}

fn watch_log(log_file: &Path, message: &str) {
    let line = format!("[{}] {message}", format_hms(now_unix_secs()));
    println!("{line}");
    if let Some(parent) = log_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_file) {
        let _ = writeln!(file, "{line}");
    }
}

pub async fn watch(opts: WatchOptions) -> Result<()> {
    watch_log(
        &opts.log_file,
        &format!(
            "watcher started (loop_minutes={}, out_dir={})",
            opts.loop_minutes,
            opts.out_dir.display()
        ),
    );
    loop {
        if opts.skip_upload {
            watch_log(&opts.log_file, "--skip-upload set, stopping");
            return Ok(());
        }
        watch_log(&opts.log_file, "--- bilibili uploads ---");
        match bili_upload(&opts.out_dir, &[], &[], true) {
            Ok(()) => watch_log(&opts.log_file, "    bilibili uploads done"),
            Err(err) => watch_log(
                &opts.log_file,
                &format!("    !! bilibili uploads failed: {err}"),
            ),
        }

        watch_log(&opts.log_file, "--- r2 uploads ---");
        match r2_upload_all(&opts.out_dir, None, None, 2, 8, true).await {
            Ok(()) => watch_log(&opts.log_file, "    r2 uploads done"),
            Err(err) => watch_log(&opts.log_file, &format!("    !! r2 uploads failed: {err}")),
        }

        if !opts.no_cleanup {
            watch_log(&opts.log_file, "--- cleanup ---");
            if let Err(err) = verify_delete(&opts.out_dir, None, true).await {
                watch_log(
                    &opts.log_file,
                    &format!("    !! verify-delete failed: {err}"),
                );
            }
            if opts.catalog.is_file() && opts.work_dir.is_dir() {
                if let Err(err) = clean_work(&opts.work_dir, &opts.catalog, 15, true).await {
                    watch_log(&opts.log_file, &format!("    !! clean-work failed: {err}"));
                }
            }
            watch_log(&opts.log_file, "    cleanup done");
        }

        if opts.loop_minutes == 0 {
            watch_log(&opts.log_file, "all uploads finished");
            return Ok(());
        }
        watch_log(
            &opts.log_file,
            &format!("pass done; sleeping {} min", opts.loop_minutes),
        );
        tokio::time::sleep(Duration::from_secs(opts.loop_minutes * 60)).await;
    }
}
