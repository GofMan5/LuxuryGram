//! Development, asset synchronization, parity checking, PGO, and verification tasks for `LuxuryGram`.

#![forbid(unsafe_code)]

mod assets;
mod parity;
mod pgo;
mod scanner;
mod verify;
mod workspace;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};

use crate::assets::SyncMode;
use crate::pgo::{CpuTuning, PgoOptions, ProfileRetention, RunMode};
use crate::verify::VerifyScope;
use crate::workspace::{WorkspacePaths, write_stdout_line};

#[derive(Debug, Parser)]
#[command(
    name = "xtask",
    version,
    about = "LuxuryGram workspace verification, asset synchronization, parity checks, and PGO build tooling"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run source hygiene scanner plus fmt, clippy, tests, and rustdoc verification gates.
    Verify(VerifyArgs),
    /// Idempotently sync and verify `rust-app/assets/icons/` against `Telegram/Resources/art/luxury/`.
    SyncAssets(SyncAssetsArgs),
    /// Verify `design-tokens` (4 presets), `l10n` (EN+RU parity), and `assets/icons` completeness.
    CheckParity,
    /// Run a clean `--release` fat-LTO build or 3-step LLVM PGO pipeline when `llvm-profdata` exists.
    PgoBuild(PgoBuildArgs),
}

#[derive(Debug, Args)]
struct VerifyArgs {
    /// Run only the Rust source scanner (`#![forbid(unsafe_code)]`, `[lints]`, zero stubs) without Cargo steps.
    #[arg(long)]
    scan_only: bool,
}

#[derive(Debug, Args)]
struct SyncAssetsArgs {
    /// Verify `rust-app/assets/icons/` matches upstream sources without writing any files.
    #[arg(long)]
    check: bool,
}

#[derive(Debug, Args)]
struct PgoBuildArgs {
    /// Optional package to build (defaults to `--workspace`).
    #[arg(long, short = 'p')]
    package: Option<String>,
    /// Optional representative workload executable used during Step 2 of LLVM PGO.
    #[arg(long)]
    workload_bin: Option<PathBuf>,
    /// Arguments passed to `--workload-bin` during Step 2 profile collection.
    #[arg(long = "workload-arg")]
    workload_args: Vec<String>,
    /// Pass `-Ctarget-cpu=native` when compiling release binaries.
    #[arg(long)]
    native_cpu: bool,
    /// Preserve temporary `pgo-data/` artifacts instead of cleaning them after Step 3.
    #[arg(long)]
    keep_pgo_data: bool,
    /// Inspect `llvm-profdata` availability and print planned commands without building.
    #[arg(long)]
    dry_run: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = WorkspacePaths::discover()?;

    match cli.command {
        Command::Verify(args) => {
            let scope = if args.scan_only {
                VerifyScope::ScanOnly
            } else {
                VerifyScope::Full
            };
            verify::run_verify(&paths, scope)
        }
        Command::SyncAssets(args) => {
            let mode = if args.check {
                SyncMode::Check
            } else {
                SyncMode::Sync
            };
            let report = assets::sync_assets(&paths, mode)?;
            write_stdout_line(&format!(
                "[xtask sync-assets] verified {} app icons + {} brand assets + {} UI icons ({} written, {} unchanged) -> {}",
                report.app_icon_count,
                report.brand_asset_count,
                report.ui_icon_count,
                report.files_written,
                report.files_unchanged,
                report.manifest_path.display()
            ))
        }
        Command::CheckParity => {
            let report = parity::run_parity_checks(&paths)?;
            write_stdout_line(&format!(
                "[xtask check-parity] OK: {} theme presets, {} peer colors, {} EN+RU l10n keys, {} app icons, {} brand assets, {} UI icons",
                report.theme_presets,
                report.peer_palette_colors,
                report.l10n_keys,
                report.app_icons,
                report.brand_assets,
                report.ui_icons
            ))
        }
        Command::PgoBuild(args) => {
            let opts = PgoOptions {
                package: args.package,
                workload_bin: args.workload_bin,
                workload_args: args.workload_args,
                cpu_tuning: if args.native_cpu {
                    CpuTuning::Native
                } else {
                    CpuTuning::Portable
                },
                retention: if args.keep_pgo_data {
                    ProfileRetention::Keep
                } else {
                    ProfileRetention::Clean
                },
                run_mode: if args.dry_run {
                    RunMode::DryRun
                } else {
                    RunMode::Execute
                },
            };
            let report = pgo::run_pgo_build(&paths, &opts)?;
            write_stdout_line(&format!("[xtask pgo-build] {}", report.summary))
        }
    }
}
