//! CLI entry point for `evmedia-publish`.

mod commands;

use anyhow::Result;
use clap::{Parser, Subcommand};
use commands::watch::WatchOptions;
use evmedia_publish::r2::DEFAULT_PART_CONCURRENCY;
use evmedia_publish::server::{serve, ServerConfig};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "evmedia-publish",
    about = "R2/Bilibili course-media publisher, verifier, auditor, watchdog, and live server"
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
    /// Stream-upload local files to an R2 prefix using concurrent 8 MiB multipart uploads.
    R2Upload {
        #[arg(long)]
        local: PathBuf,
        #[arg(long)]
        prefix: String,
        #[arg(long)]
        bucket: Option<String>,
        #[arg(long)]
        only: Option<String>,
        #[arg(long)]
        exact_key: Option<String>,
        #[arg(long)]
        include_images: bool,
        #[arg(long, default_value_t = 2)]
        concurrency: usize,
        #[arg(long, default_value_t = DEFAULT_PART_CONCURRENCY)]
        part_concurrency: usize,
        #[arg(long)]
        apply: bool,
    },
    /// Incrementally upload all locally exported collections mapped in `R2_BY_COLLECTION`.
    R2UploadAll {
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long)]
        bucket: Option<String>,
        #[arg(long)]
        only: Option<String>,
        #[arg(long, default_value_t = 2)]
        concurrency: usize,
        #[arg(long, default_value_t = DEFAULT_PART_CONCURRENCY)]
        part_concurrency: usize,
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
    /// Query Bilibili collection status for one or all collections via `biliup`.
    BiliStatus {
        #[arg(long)]
        collection: Option<String>,
    },
    /// Incrementally upload/append private, watermark-off collections to Bilibili via `biliup`.
    BiliUpload {
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long)]
        only: Vec<String>,
        #[arg(long)]
        skip: Vec<String>,
        #[arg(long)]
        apply: bool,
    },
    /// Audit Bilibili archives for bad duplicate parts vs. distinct same-title lessons.
    BiliCheckDuplicates {
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/upload-status/courses.json")]
        courses: PathBuf,
        #[arg(long)]
        only: Vec<String>,
    },
    /// Match unmapped courses against account archives not yet listed in `BILI_BY_COLLECTION`.
    BiliFindOrphans {
        #[arg(long, default_value = "verify_fresh/upload-status/courses.json")]
        courses: PathBuf,
        #[arg(long, default_value = "build/bili-listing.txt")]
        cache: PathBuf,
        #[arg(long)]
        check_parts: bool,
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
    /// Report four-bucket upload gaps from `courses.json` (text, JSON, or Markdown).
    UploadGaps {
        #[arg(long, default_value = "verify_fresh/upload-status/courses.json")]
        courses: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long, default_value_t = 0)]
        limit: usize,
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
    /// Publish merged `work/` lessons (`--from-cache`) or export missing lessons via `evmedia`.
    ExportMissing {
        #[arg(long, default_value = "target/release/evmedia")]
        evmedia_bin: PathBuf,
        #[arg(long, default_value = "verify_fresh/session.json")]
        session: PathBuf,
        #[arg(long, default_value = "verify_fresh/catalog-index.json")]
        index: PathBuf,
        #[arg(long, default_value = "verify_fresh/catalog.json")]
        catalog: PathBuf,
        #[arg(long, default_value = "verify_fresh/upload-status/courses.json")]
        courses: PathBuf,
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/work")]
        work_dir: PathBuf,
        #[arg(long)]
        from_cache: bool,
        #[arg(long)]
        only: Vec<String>,
        #[arg(long)]
        smallest_first: bool,
        #[arg(long, default_value_t = 0)]
        limit: usize,
        #[arg(long, default_value_t = 8)]
        jobs: usize,
        #[arg(long, default_value_t = 3)]
        attempts: usize,
        #[arg(long)]
        apply: bool,
    },
    /// Run the idempotent Bilibili -> R2 -> verify-delete/clean-work upload watchdog loop.
    Watch {
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/work")]
        work_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/catalog.json")]
        catalog: PathBuf,
        #[arg(long)]
        log_file: Option<PathBuf>,
        #[arg(long, default_value_t = 0)]
        loop_minutes: u64,
        #[arg(long)]
        skip_upload: bool,
        #[arg(long)]
        no_cleanup: bool,
    },
    /// Start the live progress HTTP server serving `web/dist`, `/api/progress`, `/api/pause`, `/api/resume`.
    Serve {
        #[arg(long, default_value_t = 8787)]
        port: u16,
        #[arg(long, default_value = "web/dist")]
        static_dir: PathBuf,
        #[arg(long, default_value = "verify_fresh/out")]
        out_dir: PathBuf,
        #[arg(long)]
        log_file: Option<PathBuf>,
        #[arg(long, default_value_t = 8)]
        interval: u64,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Commands::R2Status { prefix, bucket } => commands::r2::r2_status(&prefix, bucket).await,
        Commands::R2Upload {
            local,
            prefix,
            bucket,
            only,
            exact_key,
            include_images,
            concurrency,
            part_concurrency,
            apply,
        } => {
            commands::r2::r2_upload(
                &local,
                &prefix,
                bucket,
                only.as_deref(),
                exact_key.as_deref(),
                include_images,
                concurrency,
                part_concurrency,
                apply,
            )
            .await
        }
        Commands::R2UploadAll {
            out_dir,
            bucket,
            only,
            concurrency,
            part_concurrency,
            apply,
        } => {
            commands::r2::r2_upload_all(
                &out_dir,
                bucket,
                only.as_deref(),
                concurrency,
                part_concurrency,
                apply,
            )
            .await
        }
        Commands::R2Move {
            src_prefix,
            dst_prefix,
            bucket,
            apply,
        } => commands::r2::r2_move(&src_prefix, &dst_prefix, bucket, apply).await,
        Commands::BiliStatus { collection } => commands::bili::bili_status(collection.as_deref()),
        Commands::BiliUpload {
            out_dir,
            only,
            skip,
            apply,
        } => commands::bili::bili_upload(&out_dir, &only, &skip, apply),
        Commands::BiliCheckDuplicates {
            out_dir,
            courses,
            only,
        } => commands::bili::bili_check_duplicates(&out_dir, &courses, &only),
        Commands::BiliFindOrphans {
            courses,
            cache,
            check_parts,
        } => commands::bili::bili_find_orphans(&courses, &cache, check_parts),
        Commands::VerifyDelete {
            out_dir,
            collection,
            apply,
        } => commands::ops::verify_delete(&out_dir, collection.as_deref(), apply).await,
        Commands::CleanWork {
            work_dir,
            catalog,
            min_age_minutes,
            apply,
        } => commands::ops::clean_work(&work_dir, &catalog, min_age_minutes, apply).await,
        Commands::UploadGaps {
            courses,
            json,
            limit,
            markdown,
        } => commands::ops::upload_gaps(&courses, json, limit, markdown.as_deref()),
        Commands::ExportMissing {
            evmedia_bin,
            session,
            index,
            catalog,
            courses,
            out_dir,
            work_dir,
            from_cache,
            only,
            smallest_first,
            limit,
            jobs,
            attempts,
            apply,
        } => commands::watch::export_missing(
            &evmedia_bin,
            &session,
            &index,
            &catalog,
            &courses,
            &out_dir,
            &work_dir,
            from_cache,
            &only,
            smallest_first,
            limit,
            jobs,
            attempts,
            apply,
        ),
        Commands::Watch {
            out_dir,
            work_dir,
            catalog,
            log_file,
            loop_minutes,
            skip_upload,
            no_cleanup,
        } => {
            commands::watch::watch(WatchOptions {
                out_dir,
                work_dir,
                catalog,
                log_file: log_file.unwrap_or_else(ServerConfig::default_log_path),
                loop_minutes,
                skip_upload,
                no_cleanup,
            })
            .await
        }
        Commands::Serve {
            port,
            static_dir,
            out_dir,
            log_file,
            interval,
        } => {
            serve(ServerConfig {
                bind_addr: format!("127.0.0.1:{port}"),
                static_dir,
                out_dir,
                log_path: log_file.unwrap_or_else(ServerConfig::default_log_path),
                sample_interval_secs: interval,
                watch_command: None,
            })
            .await
        }
    }
}
