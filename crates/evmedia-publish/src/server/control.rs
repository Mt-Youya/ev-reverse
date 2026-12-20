//! Pipeline process supervision (`/api/pause` and `/api/resume`) for the progress server.

use super::schema::{ActionResponse, ProcessChip};
use super::ServerConfig;
use evmedia_publish_core::collections::{r2_prefix, PROGRESS_COLLECTIONS};
use evmedia_publish_core::r2::R2Client;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub struct PipelineController {
    managed_child: Option<Child>,
}

impl PipelineController {
    fn refresh_managed(&mut self) -> Option<u32> {
        if let Some(child) = self.managed_child.as_mut() {
            match child.try_wait() {
                Ok(Some(_)) => {
                    self.managed_child = None;
                    None
                }
                Ok(None) => Some(child.id()),
                Err(_) => {
                    self.managed_child = None;
                    None
                }
            }
        } else {
            None
        }
    }

    /// Snapshot currently running pipeline processes (managed child + external watchers).
    pub fn active_processes(&mut self) -> Vec<ProcessChip> {
        let mut out = Vec::new();
        let managed_pid = self.refresh_managed();
        if let Some(pid) = managed_pid {
            out.push(ProcessChip {
                pid,
                what: "watcher".to_string(),
            });
        }
        for chip in scan_external_processes() {
            if Some(chip.pid) != managed_pid && chip.pid != std::process::id() {
                out.push(chip);
            }
        }
        out
    }

    /// Start the watcher pipeline if not already running.
    pub fn resume(&mut self, cfg: &ServerConfig) -> ActionResponse {
        if !self.active_processes().is_empty() {
            return ActionResponse {
                ok: false,
                message: "流水线已经在运行".to_string(),
            };
        }

        let (program, args) = if let Some(custom) = &cfg.watch_command {
            let Some((head, tail)) = custom.split_first() else {
                return ActionResponse {
                    ok: false,
                    message: "无效的 watch 命令配置".to_string(),
                };
            };
            (head.clone(), tail.to_vec())
        } else {
            let exe = std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "evmedia-publish".to_string());
            (
                exe,
                vec![
                    "watch".to_string(),
                    "--loop-minutes".to_string(),
                    "20".to_string(),
                    "--out-dir".to_string(),
                    cfg.out_dir.display().to_string(),
                    "--log-file".to_string(),
                    cfg.log_path.display().to_string(),
                ],
            )
        };

        let mut cmd = Command::new(&program);
        cmd.args(&args).stdin(Stdio::null());
        if let Some(parent) = cfg.log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(log_file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&cfg.log_path)
        {
            if let Ok(err_file) = log_file.try_clone() {
                cmd.stdout(Stdio::from(log_file))
                    .stderr(Stdio::from(err_file));
            }
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }

        match cmd.spawn() {
            Ok(child) => {
                let pid = child.id();
                self.managed_child = Some(child);
                append_event_log(&format!("resumed watcher pid {pid}"));
                ActionResponse {
                    ok: true,
                    message: format!("已恢复上传（watcher pid {pid}）"),
                }
            }
            Err(err) => ActionResponse {
                ok: false,
                message: format!("启动流水线失败：{err}"),
            },
        }
    }

    /// Stop the running watcher pipeline (managed child or external process) and return killed PIDs.
    pub fn stop_processes(&mut self) -> Vec<u32> {
        let mut killed = Vec::new();
        if let Some(mut child) = self.managed_child.take() {
            let pid = child.id();
            let _ = child.kill();
            let _ = child.wait();
            killed.push(pid);
        }
        for chip in scan_external_processes() {
            if chip.what == "watcher"
                && chip.pid != std::process::id()
                && !killed.contains(&chip.pid)
            {
                kill_pid(chip.pid);
                killed.push(chip.pid);
            }
        }
        killed
    }
}

/// Abort in-flight R2 multipart uploads under the tracked progress collections.
pub async fn abort_tracked_multipart_uploads(r2: Option<&R2Client>) -> usize {
    let Some(client) = r2 else {
        return 0;
    };
    let prefixes: Vec<&str> = PROGRESS_COLLECTIONS
        .iter()
        .filter_map(|(_, rel)| r2_prefix(rel))
        .collect();
    let Ok(uploads) = client.list_multipart_uploads("").await else {
        return 0;
    };
    let mut aborted = 0usize;
    for up in uploads {
        if prefixes.iter().any(|p| up.key.starts_with(p))
            && client
                .abort_multipart_upload(&up.key, &up.upload_id)
                .await
                .is_ok()
        {
            aborted += 1;
        }
    }
    aborted
}

pub fn append_event_log(message: &str) {
    let path = Path::new("build").join("progress-events.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn scan_external_processes() -> Vec<ProcessChip> {
    let my_pid = std::process::id();
    let mut out = Vec::new();
    #[cfg(windows)]
    let raw = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }",
        ])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    #[cfg(not(windows))]
    let raw = Command::new("ps")
        .args(["-eo", "pid=,args="])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((pid_str, cmd)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(pid) = pid_str.trim().parse::<u32>() else {
            continue;
        };
        if pid == my_pid {
            continue;
        }
        let what = if cmd.contains("evmedia-publish") && cmd.contains(" watch") {
            Some("watcher")
        } else if cmd.contains("evmedia-publish") && cmd.contains("r2-upload") {
            Some("r2-upload")
        } else if cmd.contains("evmedia-publish") && cmd.contains("bili-upload") {
            Some("bili-upload")
        } else if cmd.contains("biliup") && (cmd.contains("upload") || cmd.contains("append")) {
            Some("biliup")
        } else if cmd.contains("evmedia") && cmd.contains("export-evs") {
            Some("evmedia")
        } else {
            None
        };
        if let Some(label) = what {
            out.push(ProcessChip {
                pid,
                what: label.to_string(),
            });
        }
    }
    out
}
