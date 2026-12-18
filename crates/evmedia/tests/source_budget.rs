//! Structural promises, checked by the test suite rather than by review.
//!
//! `evmedia` is the crate that depends on everything, so it is the natural place to assert
//! properties of the workspace as a whole.

use std::path::{Path, PathBuf};

/// The hard cap the module layout is designed around.
const MAX_LINES: usize = 500;

/// A file may approach the cap, but the margin should stay real rather than nominal.
const COMFORTABLE: usize = 420;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn sources_of(relative: &str) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    rust_files(&workspace_root().join(relative), &mut files);
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            (path, text)
        })
        .collect()
}

fn read_manifest_without_comments(relative: &str) -> String {
    let manifest = std::fs::read_to_string(workspace_root().join(relative))
        .unwrap_or_else(|e| panic!("read {relative}: {e}"));
    manifest
        .lines()
        .map(|line| line.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_split_module_pairs(dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let stem = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let sibling_rs = dir.join(format!("{stem}.rs"));
            if sibling_rs.is_file() {
                out.push(format!("{} + {}/", sibling_rs.display(), path.display()));
            }
            collect_split_module_pairs(&path, out);
        }
    }
}

#[test]
fn no_source_file_exceeds_the_line_budget() {
    let files = sources_of("crates");
    assert!(
        !files.is_empty(),
        "no sources found; is the workspace layout still as expected?"
    );
    let offenders: Vec<String> = files
        .iter()
        .map(|(path, text)| (path, text.lines().count()))
        .filter(|(_, lines)| *lines > MAX_LINES)
        .map(|(path, lines)| format!("{}: {lines} lines", path.display()))
        .collect();
    assert!(
        offenders.is_empty(),
        "these files are over the {MAX_LINES}-line budget:\n{}",
        offenders.join("\n")
    );
}

/// The report on this project's history said one file had grown to 862 lines. A regression
/// back toward that is worth failing on before it reaches the hard cap.
#[test]
fn no_source_file_is_close_to_the_budget() {
    let files = sources_of("crates");
    let offenders: Vec<String> = files
        .iter()
        .map(|(path, text)| (path, text.lines().count()))
        .filter(|(_, lines)| *lines > COMFORTABLE)
        .map(|(path, lines)| format!("{}: {lines} lines", path.display()))
        .collect();
    assert!(
        offenders.is_empty(),
        "these files are within {COMFORTABLE}..={MAX_LINES} lines; split them before they grow:\n{}",
        offenders.join("\n")
    );
}

/// Layer 1 (`evmedia-codec`) must remain a pure sans-I/O algorithm and format kernel.
#[test]
fn layer1_codec_stays_sans_io_and_isolated() {
    let code = read_manifest_without_comments("crates/evmedia-codec/Cargo.toml");
    for forbidden in [
        "tokio",
        "reqwest",
        "windows-sys",
        "tauri",
        "clap",
        "evmedia-contract",
        "evmedia-core",
        "evmedia-win",
        "evmedia-publish",
    ] {
        assert!(
            !code.contains(forbidden),
            "evmedia-codec must not depend on `{forbidden}`"
        );
    }
}

/// Layer 1 (`evmedia-contract`) must carry only pure CLI/GUI schema types.
#[test]
fn layer1_contract_stays_pure_schema() {
    let code = read_manifest_without_comments("crates/evmedia-contract/Cargo.toml");
    for forbidden in [
        "tokio",
        "reqwest",
        "windows-sys",
        "tauri",
        "evmedia-codec",
        "evmedia-core",
        "evmedia-win",
        "evmedia-publish",
    ] {
        assert!(
            !code.contains(forbidden),
            "evmedia-contract must not depend on `{forbidden}`"
        );
    }
}

/// Portability is a structural property of Layer 2 (`evmedia-core` and `evmedia-publish-core`).
#[test]
fn the_portable_core_does_not_touch_windows() {
    for dir in ["crates/evmedia-core/src", "crates/evmedia-publish-core/src"] {
        let offenders: Vec<String> = sources_of(dir)
            .into_iter()
            .filter(|(_, text)| text.contains("windows_sys") || text.contains("windows-sys"))
            .map(|(path, _)| path.display().to_string())
            .collect();
        assert!(
            offenders.is_empty(),
            "{dir} must make no Windows API call; found it in:\n{}",
            offenders.join("\n")
        );
    }
    let publish_core = read_manifest_without_comments("crates/evmedia-publish-core/Cargo.toml");
    for forbidden in ["clap", "tauri", "windows-sys", "evmedia-win", "evmedia-gui"] {
        assert!(
            !publish_core.contains(forbidden),
            "evmedia-publish-core must not depend on `{forbidden}`"
        );
    }
}

/// The GUI drives the CLI and must not be able to do anything else. Keeping the core crates out
/// of its manifest is what makes that enforceable at link time instead of by convention.
#[test]
fn the_gui_cannot_link_the_core() {
    let code = read_manifest_without_comments("crates/evmedia-gui/Cargo.toml");
    for forbidden in [
        "evmedia-core",
        "evmedia-win",
        "evmedia-codec",
        "evmedia-publish",
    ] {
        assert!(
            !code.contains(forbidden),
            "evmedia-gui must reach the product only through the CLI, not by linking `{forbidden}`"
        );
    }
    assert!(
        code.contains("evmedia-contract"),
        "evmedia-gui should still share the argv and event definitions with the CLI"
    );
}

/// Layer 5 (`xtask`) stays zero-dependency so quality gates never add build overhead.
#[test]
fn xtask_has_zero_dependencies() {
    let code = read_manifest_without_comments("crates/xtask/Cargo.toml");
    let deps_section = code.split("[dependencies]").nth(1).unwrap_or("");
    let non_empty_deps: Vec<&str> = deps_section
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('['))
        .collect();
    assert!(
        non_empty_deps.is_empty(),
        "crates/xtask must have zero dependencies, found:\n{}",
        non_empty_deps.join("\n")
    );
}

/// Keep the module tree canonical: no `#[path = "..."]` overrides and no `foo.rs + foo/` pairs.
#[test]
fn module_tree_has_no_path_overrides_or_split_pairs() {
    let path_offenders: Vec<String> = sources_of("crates")
        .into_iter()
        .filter(|(path, _)| !path.ends_with("source_budget.rs"))
        .filter(|(_, text)| text.contains("#[path =") || text.contains("#[path="))
        .map(|(path, _)| path.display().to_string())
        .collect();
    assert!(
        path_offenders.is_empty(),
        "found forbidden `#[path = ...]` attribute in:\n{}",
        path_offenders.join("\n")
    );

    let mut split_pairs = Vec::new();
    let crates_dir = workspace_root().join("crates");
    if let Ok(entries) = std::fs::read_dir(&crates_dir) {
        for entry in entries.flatten() {
            let src_dir = entry.path().join("src");
            if src_dir.is_dir() {
                collect_split_module_pairs(&src_dir, &mut split_pairs);
            }
        }
    }
    assert!(
        split_pairs.is_empty(),
        "found forbidden `foo.rs + foo/` split module pairs:\n{}",
        split_pairs.join("\n")
    );
}
