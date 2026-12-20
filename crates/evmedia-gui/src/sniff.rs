//! Session credential lookup and media-tool environment checks.
//!
//! Python and Frida probes have been removed from the repository; the desktop app reads a valid
//! `session.json` beside the export root and verifies `ffmpeg`/`ffprobe` availability directly.

use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};

/// The running player, by window rather than by name: `EVPlayer2.exe` is a small launcher and the
/// heavyweight process is a second one.
pub fn find_player() -> Result<u32, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::{BOOL, HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
        };
        struct Found {
            pid: u32,
            area: i64,
        }
        unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> BOOL {
            let found = &mut *(param as *mut Found);
            if IsWindowVisible(window) == 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == 0 || !process_name(pid).eq_ignore_ascii_case("EVPlayer2.exe") {
                return 1;
            }
            let mut rect: windows_sys::Win32::Foundation::RECT = std::mem::zeroed();
            let ok = windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut rect);
            let area = if ok != 0 {
                i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top)
            } else {
                0
            };
            if area >= found.area {
                *found = Found { pid, area };
            }
            1
        }
        let mut found = Found { pid: 0, area: -1 };
        unsafe { EnumWindows(Some(visit), &mut found as *mut Found as LPARAM) };
        if found.pid == 0 {
            Err("没有找到正在运行的 EVPlayer2 窗口，先打开播放器并登录".to_string())
        } else {
            Ok(found.pid)
        }
    }
    #[cfg(not(windows))]
    {
        Err("检测 EVPlayer2 窗口仅在 Windows 上可用".to_string())
    }
}

#[cfg(windows)]
fn process_name(pid: u32) -> String {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return String::new();
        }
        let mut buffer = [0u16; 512];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        if ok == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buffer[..length as usize]);
        full.rsplit(['\\', '/']).next().unwrap_or("").to_string()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Sniffed {
    pub path: String,
    pub pid: u32,
    pub python: String,
    pub fields: Vec<String>,
    pub probe_output: String,
    pub seconds: f64,
}

/// Validate a `session.json` file located under `root` without requiring Python or Frida.
pub fn sniff(root: &Path) -> Result<Sniffed, String> {
    sniff_path(&root.join("session.json"))
}

/// Validate a specific session JSON file directly without requiring Python or Frida.
pub fn sniff_path(path: &Path) -> Result<Sniffed, String> {
    let started = Instant::now();
    if !path.is_file() {
        return Err(format!(
            "未找到会话文件 {}。请将有效的 session.json 放到导出目录，或在「设置」中点击「选择…」指定会话文件路径。",
            path.display()
        ));
    }
    let summary = crate::session::inspect(path)?;
    let pid = find_player().unwrap_or(0);
    Ok(Sniffed {
        path: path.display().to_string(),
        pid,
        python: "none".to_string(),
        fields: field_names(&summary),
        probe_output: "已直接校验本地 session.json".to_string(),
        seconds: started.elapsed().as_secs_f64(),
    })
}

fn field_names(summary: &crate::session::Summary) -> Vec<String> {
    let mut names = vec![
        "token".to_string(),
        "data_key".to_string(),
        "sign_secret".to_string(),
    ];
    if !summary.machine_id.is_empty() {
        names.push("machine_id".to_string());
    }
    if summary.busi_id.is_some() {
        names.push("busi_id".to_string());
    }
    names
}

/// Whether the two media binaries the CLI shells out to can be started at all.
pub fn media_tools_ok(ffmpeg: &str, ffprobe: &str) -> bool {
    [ffmpeg, ffprobe].iter().all(|program| {
        Command::new(program)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_session_file_explains_next_step() {
        let dir =
            std::env::temp_dir().join(format!("evmedia-sniff-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = sniff(&dir).unwrap_err();
        assert!(err.contains("session.json"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_local_session_file_is_loaded_without_python() {
        let dir = std::env::temp_dir().join(format!("evmedia-sniff-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("session.json"),
            r#"{"token":"Bearer abcdefghijklmnop","data_key":"0123456789abcdef","sign_secret":"s","machine_id":"m","busi_id":7}"#,
        )
        .unwrap();
        let result = sniff(&dir).unwrap();
        assert_eq!(result.python, "none");
        assert!(result.fields.contains(&"token".to_string()));
        let direct = sniff_path(&dir.join("session.json")).unwrap();
        assert_eq!(direct.path, result.path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
