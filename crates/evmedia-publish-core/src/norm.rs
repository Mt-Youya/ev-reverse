//! Title normalization, Chinese/Arabic chapter indexing, and natural lesson ordering.

use std::path::{Component, Path};

pub const VIDEO_EXTENSIONS: &[&str] = &[".mp4", ".mkv", ".ts"];

/// Normalize a lesson title for cross-platform comparison: strip all whitespace and repeated
/// media extensions (`.mp4`, `.mkv`, `.ts`, case-insensitive).
///
/// Strictly idempotent (`norm(&norm(s)) == norm(s)`), even when whitespace separates repeated
/// extensions such as `"foo.mp4 .mp4"`.
pub fn norm(title: &str) -> String {
    let mut s: String = title.chars().filter(|c| !c.is_whitespace()).collect();
    loop {
        let lower = s.to_ascii_lowercase();
        if let Some(ext) = VIDEO_EXTENSIONS.iter().find(|ext| lower.ends_with(*ext)) {
            s.truncate(s.len() - ext.len());
        } else {
            break;
        }
    }
    s
}

/// Strip repeated trailing media extensions (`.mp4`, `.mkv`, `.ts`, case-insensitive) while
/// preserving interior whitespace for constructing clean output filenames.
pub fn strip_media_extensions(title: &str) -> String {
    let mut s = title.trim().to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        if let Some(ext) = VIDEO_EXTENSIONS.iter().find(|ext| lower.ends_with(*ext)) {
            s.truncate(s.len() - ext.len());
            s = s.trim_end().to_string();
        } else {
            break;
        }
    }
    s
}

/// Normalize a collection or folder name the same way Windows-safe disk paths and tables spell it.
///
/// Replaces `< > : " / \ | ? *` with `_` so catalog titles like `项目:LangGraph实现AI漫剧` resolve
/// to `项目_LangGraph实现AI漫剧`.
pub fn path_key(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect()
}

/// Return true if `path` has a supported video extension (`.mp4`, `.mkv`, `.ts`, case-insensitive).
pub fn is_video_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = format!(".{}", ext.to_ascii_lowercase());
    VIDEO_EXTENSIONS.contains(&lower.as_str())
}

fn cn_digit(c: char) -> Option<u32> {
    match c {
        '一' => Some(1),
        '二' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        '十' => Some(10),
        _ => None,
    }
}

fn parse_cn_number(token: &str) -> u32 {
    if token.is_empty() {
        return 0;
    }
    if token.chars().all(|c| c.is_ascii_digit()) {
        return token.parse::<u32>().unwrap_or(0);
    }
    let chars: Vec<char> = token.chars().collect();
    if chars.len() == 1 {
        return cn_digit(chars[0]).unwrap_or(0);
    }
    if let Some(pos) = chars.iter().position(|&c| c == '十') {
        let left = &chars[..pos];
        let right = &chars[pos + 1..];
        let tens = match left {
            [] => 1,
            [c] => match cn_digit(*c) {
                Some(d) if d < 10 => d,
                _ => return 0,
            },
            _ => return 0,
        };
        let ones = match right {
            [] => 0,
            [c] => match cn_digit(*c) {
                Some(d) if d < 10 => d,
                _ => return 0,
            },
            _ => return 0,
        };
        return tens * 10 + ones;
    }
    0
}

/// Extract a chapter number from a folder name like `第三章 ESLint`, `第九十九章`, or `第12章`.
///
/// Supports Chinese numerals 1..=99 and Arabic numerals 1..=999 (returns 0 when none is present).
/// Prevents Unicode code-point sorting from ordering chapters as `一, 三, 二, 五, 四`.
pub fn chapter_index(name: &str) -> u32 {
    let Some(rest) = name.strip_prefix('第') else {
        return 0;
    };
    let mut arabic = String::new();
    for c in rest.chars() {
        if c.is_ascii_digit() {
            arabic.push(c);
        } else {
            break;
        }
    }
    if !arabic.is_empty() {
        return arabic.parse::<u32>().unwrap_or(0);
    }

    let mut chinese = String::new();
    for c in rest.chars() {
        if cn_digit(c).is_some() {
            chinese.push(c);
        } else {
            break;
        }
    }
    if chinese.is_empty() {
        0
    } else {
        parse_cn_number(&chinese)
    }
}

/// Sort key `(chapter_indices, posix_relative_path)` so chaptered lessons sort numerically by
/// chapter (`第一章`, `第二章`, ..., `第10章`) and then by filename.
pub fn course_order_key(rel_path: &Path) -> (Vec<u32>, String) {
    let parts: Vec<String> = rel_path
        .components()
        .filter_map(|c| match c {
            Component::Normal(os) => Some(os.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let dir_count = parts.len().saturating_sub(1);
    let chapters = parts[..dir_count]
        .iter()
        .map(|part| chapter_index(part))
        .collect();
    (chapters, parts.join("/"))
}
