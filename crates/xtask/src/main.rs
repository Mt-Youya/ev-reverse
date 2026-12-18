//! Zero-dependency quality gate runner for the `evmedia` workspace (`cargo xtask <cmd>`).

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let subcommand = args.first().map(String::as_str).unwrap_or("help");

    let result = match subcommand {
        "check" => run_check(),
        "fmt" => run_fmt(),
        "clippy" => run_clippy(),
        "test" => run_test(),
        "budget" => run_budget(),
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        other => Err(format!(
            "unknown xtask command `{other}` (run `cargo xtask help` for usage)"
        )),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "Usage: cargo xtask <command>\n\n\
         Commands:\n  \
         check   Run fmt, clippy (-D warnings), and workspace tests\n  \
         fmt     Check Rust formatting across the workspace\n  \
         clippy  Run workspace clippy on all targets with warnings denied\n  \
         test    Run all workspace tests\n  \
         budget  Run architectural boundary and line-budget assertions\n  \
         help    Show this help message"
    );
}

fn run_check() -> Result<(), String> {
    run_fmt()?;
    run_clippy()?;
    run_test()?;
    Ok(())
}

fn run_fmt() -> Result<(), String> {
    run_cargo(&["fmt", "--all", "--", "--check"])
}

fn run_clippy() -> Result<(), String> {
    run_cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ])
}

fn run_test() -> Result<(), String> {
    run_cargo(&["test", "--workspace", "--locked"])
}

fn run_budget() -> Result<(), String> {
    run_cargo(&[
        "test",
        "-p",
        "evmedia",
        "--test",
        "source_budget",
        "--locked",
    ])
}

fn run_cargo(args: &[&str]) -> Result<(), String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let root = workspace_root();
    eprintln!("==> {} {}", cargo, args.join(" "));
    let status = Command::new(&cargo)
        .args(args)
        .current_dir(&root)
        .status()
        .map_err(|error| format!("failed to launch `{cargo}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "command `cargo {}` exited with status {}",
            args.join(" "),
            status
        ))
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}
