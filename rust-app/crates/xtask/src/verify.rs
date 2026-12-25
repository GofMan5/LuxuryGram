//! Full workspace verification gate (`fmt`, `clippy`, `test`, `doc`, and source safety scan).

use anyhow::{Result, bail};

use crate::scanner;
use crate::workspace::{CommandSpec, WorkspacePaths, run_inherited, write_stdout_line};

/// Controls whether `xtask verify` runs the full Cargo gate or only the source scanner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VerifyScope {
    /// Run source hygiene scanner followed by `fmt --check`, `clippy`, `test`, and `doc`.
    Full,
    /// Run only the Rust source scanner (`#![forbid(unsafe_code)]`, `[lints]`, zero stubs).
    ScanOnly,
}

/// Runs the workspace verification pipeline.
///
/// # Errors
///
/// Returns an error if source hygiene violations are found or any Cargo verification gate fails.
pub(crate) fn run_verify(paths: &WorkspacePaths, scope: VerifyScope) -> Result<()> {
    write_stdout_line(
        "[xtask verify] scanning crates/ for forbid(unsafe_code), workspace lints, and zero stubs...",
    )?;
    let report = scanner::scan_crates(&paths.crates_dir)?;
    if !report.violations.is_empty() {
        for violation in &report.violations {
            write_stdout_line(&format!(
                "  VIOLATION [{}] {}:{} — {}",
                violation.rule,
                violation.path.display(),
                violation.line,
                violation.detail
            ))?;
        }
        bail!(
            "source scanner found {} violation(s) across {} crates ({} files)",
            report.violations.len(),
            report.crates_checked,
            report.files_checked
        );
    }
    write_stdout_line(&format!(
        "[xtask verify] source scan passed: {} crates, {} files, 0 violations",
        report.crates_checked, report.files_checked
    ))?;

    if scope == VerifyScope::ScanOnly {
        return Ok(());
    }

    write_stdout_line("[xtask verify] running `cargo fmt --check`...")?;
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &["fmt", "--check"],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })?;

    write_stdout_line(
        "[xtask verify] running `cargo clippy --workspace --all-targets -- -D warnings`...",
    )?;
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })?;

    write_stdout_line(
        "[xtask verify] running `cargo clippy --workspace --all-targets --all-features -- -D warnings`...",
    )?;
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })?;

    write_stdout_line("[xtask verify] running `cargo test --workspace`...")?;
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &["test", "--workspace"],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })?;

    write_stdout_line("[xtask verify] running `cargo test --workspace --all-features`...")?;
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &["test", "--workspace", "--all-features"],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })?;

    write_stdout_line(
        "[xtask verify] running `RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace --no-deps`...",
    )?;
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &["doc", "--workspace", "--no-deps"],
        cwd: &paths.rust_app_root,
        extra_env: &[("RUSTDOCFLAGS", "-D warnings")],
    })?;

    write_stdout_line("[xtask verify] ALL workspace checks passed.")?;
    Ok(())
}
