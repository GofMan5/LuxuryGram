//! Workspace path discovery, process execution, and CLI stdout helpers for `xtask`.

use std::env;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use anyhow::{Context, Result, bail};

/// Resolved repository and `rust-app` workspace paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspacePaths {
    /// Repository root containing `Telegram/` and `rust-app/`.
    pub(crate) repo_root: PathBuf,
    /// Root of the Rust workspace (`<repo_root>/rust-app`).
    pub(crate) rust_app_root: PathBuf,
    /// Directory containing all workspace crates (`<rust_app_root>/crates`).
    pub(crate) crates_dir: PathBuf,
    /// Upstream `LuxuryGram` icon variant source directory (`Telegram/Resources/art/luxury`).
    pub(crate) luxury_art_root: PathBuf,
    /// Upstream shared art directory (`Telegram/Resources/art`).
    pub(crate) shared_art_root: PathBuf,
    /// Upstream `LuxuryGram` UI icons directory (`Telegram/Resources/icons/luxury`).
    pub(crate) luxury_ui_icons_root: PathBuf,
    /// Upstream shared UI icons root (`Telegram/Resources/icons`).
    pub(crate) shared_ui_icons_root: PathBuf,
    /// Destination directory for synced `LuxuryGram` icon & brand assets (`rust-app/assets/icons`).
    pub(crate) assets_icons_dir: PathBuf,
}

impl WorkspacePaths {
    /// Discovers repository and workspace paths from `CARGO_MANIFEST_DIR` or current working directory.
    ///
    /// # Errors
    ///
    /// Returns an error if neither `CARGO_MANIFEST_DIR` nor `current_dir` lies inside the
    /// `LuxuryGram` repository layout.
    pub(crate) fn discover() -> Result<Self> {
        let mut candidates = Vec::new();
        if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
            candidates.push(PathBuf::from(manifest_dir));
        }
        if let Ok(cwd) = env::current_dir() {
            candidates.push(cwd);
        }

        for start in candidates {
            if let Some(found) = try_discover_from(&start) {
                return Ok(found);
            }
        }

        bail!(
            "unable to locate LuxuryGram workspace layout (`rust-app/Cargo.toml` + `Telegram/Resources/art/luxury`)"
        );
    }

    /// Constructs workspace paths from explicit repository and `rust-app` root directories.
    pub(crate) fn from_roots(repo_root: PathBuf, rust_app_root: PathBuf) -> Self {
        let crates_dir = rust_app_root.join("crates");
        let luxury_art_root = repo_root
            .join("Telegram")
            .join("Resources")
            .join("art")
            .join("luxury");
        let shared_art_root = repo_root.join("Telegram").join("Resources").join("art");
        let shared_ui_icons_root = repo_root.join("Telegram").join("Resources").join("icons");
        let luxury_ui_icons_root = shared_ui_icons_root.join("luxury");
        let assets_icons_dir = rust_app_root.join("assets").join("icons");

        Self {
            repo_root,
            rust_app_root,
            crates_dir,
            luxury_art_root,
            shared_art_root,
            luxury_ui_icons_root,
            shared_ui_icons_root,
            assets_icons_dir,
        }
    }
}

fn try_discover_from(start: &Path) -> Option<WorkspacePaths> {
    for ancestor in start.ancestors() {
        let candidate_rust = ancestor.join("rust-app");
        if candidate_rust.join("Cargo.toml").is_file()
            && ancestor
                .join("Telegram")
                .join("Resources")
                .join("art")
                .join("luxury")
                .is_dir()
        {
            return Some(WorkspacePaths::from_roots(
                ancestor.to_path_buf(),
                candidate_rust,
            ));
        }

        if ancestor.join("Cargo.toml").is_file()
            && ancestor.join("crates").is_dir()
            && let Some(parent) = ancestor.parent()
            && parent
                .join("Telegram")
                .join("Resources")
                .join("art")
                .join("luxury")
                .is_dir()
        {
            return Some(WorkspacePaths::from_roots(
                parent.to_path_buf(),
                ancestor.to_path_buf(),
            ));
        }
    }
    None
}

/// Process invocation specification.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CommandSpec<'a> {
    /// Executable program name or path.
    pub(crate) program: &'a str,
    /// Argument list passed to the executable.
    pub(crate) args: &'a [&'a str],
    /// Working directory where the process runs.
    pub(crate) cwd: &'a Path,
    /// Additional `(key, value)` environment variable overrides.
    pub(crate) extra_env: &'a [(&'a str, &'a str)],
}

/// Runs a subprocess with inherited stdio and fails if it exits non-zero.
///
/// # Errors
///
/// Returns an error if spawning fails or the child exits with a non-zero status code.
pub(crate) fn run_inherited(spec: &CommandSpec<'_>) -> Result<()> {
    let mut cmd = Command::new(spec.program);
    cmd.args(spec.args).current_dir(spec.cwd);
    for (key, value) in spec.extra_env {
        cmd.env(key, value);
    }

    let status = cmd
        .status()
        .with_context(|| format!("failed to spawn `{}`", format_command(spec)))?;
    if !status.success() {
        bail!(
            "command `{}` failed with exit status {status}",
            format_command(spec)
        );
    }
    Ok(())
}

/// Runs a subprocess and captures its stdout/stderr.
///
/// # Errors
///
/// Returns an error if spawning fails or the child exits with a non-zero status code.
pub(crate) fn capture_output(spec: &CommandSpec<'_>) -> Result<Output> {
    let mut cmd = Command::new(spec.program);
    cmd.args(spec.args).current_dir(spec.cwd);
    for (key, value) in spec.extra_env {
        cmd.env(key, value);
    }

    let output = cmd
        .output()
        .with_context(|| format!("failed to spawn `{}`", format_command(spec)))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "command `{}` failed with status {}: {}",
            format_command(spec),
            output.status,
            stderr.trim()
        );
    }
    Ok(output)
}

/// Formats a command specification for diagnostic display.
pub(crate) fn format_command(spec: &CommandSpec<'_>) -> String {
    if spec.args.is_empty() {
        spec.program.to_owned()
    } else {
        format!("{} {}", spec.program, spec.args.join(" "))
    }
}

/// Writes a single line to standard output without triggering `clippy::print_stdout`.
///
/// # Errors
///
/// Returns an error if writing to stdout fails.
pub(crate) fn write_stdout_line(line: &str) -> Result<()> {
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    writeln!(handle, "{line}").context("failed writing to stdout")
}
