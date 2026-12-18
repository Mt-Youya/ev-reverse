//! CLI entry point for `evmedia-publish`.

mod commands;

use anyhow::Result;
use clap::{Parser, Subcommand};
use evmedia_publish::server::{serve, ServerConfig};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "evmedia-publish",
    about = "R2/Bilibili course-media publisher, verifier, cleaner, and server"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List objects under an R2 prefix and print counts and total size.
    R2Status {
        #[arg(long, default_value = "videos/")]
        prefix: String,
        #[arg(long)]
        bucket: Option<String>,
    },
    /// Upload local videos under `--local` to an R2 prefix, skipping matching ETags.
    R2Upload {
        #[arg(long)]
        local: PathBuf,
        #[arg(long)]
        prefix: String,
        #[arg(long)]
        bucket: Option<String>,
        #[arg(long)]
        only: Option<String>,
        #[arg(long, default_value_t = 2)]
        concurrency: usize,
        #[arg(long)]
        apply: bool,
    },
    /// Move objects from `--src-prefix` to `--dst-prefix` (copy -> HEAD verify -> delete).
    R2Move {
        #[arg(long)]
        src_prefix: String,
        #[arg(long)]
        dst_prefix: String,
        #[arg(long)]
        bucket: Option<String>,
        #[arg(long)]
        apply: bool,
    },
    /// Query Bilibili collection status for one or all collections via `bili`.
    BiliStatus {
        #[arg(long)]
        collection: Option<String>,
    },
    /// Dual-platform verify local videos against R2 + Bilibili and delete when `--apply` is set.
    VerifyDelete {
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long)]
        collection: Option<String>,
        #[arg(long)]
        apply: bool,
    },
    /// Clean work/<course>-<file> scratch directories whose final video is on R2 + Bilibili.
    CleanWork {
        #[arg(long, default_value = "verify_fresh/work")]
        work_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/catalog.json")]
        catalog: PathBuf,
        #[arg(long, default_value_t = 15)]
        min_age_minutes: u64,
        #[arg(long)]
        apply: bool,
    },
    /// Start the live progress HTTP server serving `web/dist` and `/api/progress`.
    Serve {
        #[arg(long, default_value_t = 8765)]
        port: u16,
        #[arg(long, default_value = "web/dist")]
        static_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Commands::R2Status { prefix, bucket } => commands::r2_status(&prefix, bucket).await,
        Commands::R2Upload {
            local,
            prefix,
            bucket,
            only,
            concurrency,
            apply,
        } => {
            commands::r2_upload(&local, &prefix, bucket, only.as_deref(), concurrency, apply).await
        }
        Commands::R2Move {
            src_prefix,
            dst_prefix,
            bucket,
            apply,
        } => commands::r2_move(&src_prefix, &dst_prefix, bucket, apply).await,
        Commands::BiliStatus { collection } => commands::bili_status(collection.as_deref()),
        Commands::VerifyDelete {
            out_dir,
            collection,
            apply,
        } => commands::verify_delete(&out_dir, collection.as_deref(), apply).await,
        Commands::CleanWork {
            work_dir,
            catalog,
            min_age_minutes,
            apply,
        } => commands::clean_work(&work_dir, &catalog, min_age_minutes, apply).await,
        Commands::Serve {
            port,
            static_dir,
            out_dir,
        } => {
            serve(ServerConfig {
                bind_addr: format!("127.0.0.1:{port}"),
                static_dir,
                out_dir,
            })
            .await
        }
    }
}
