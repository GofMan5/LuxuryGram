//! Command-line parsing supporting legacy single-dash Telegram flags and `LuxuryGram` switches.

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Parser;
use luxurygram_core::EngineStartMode;
use luxurygram_domain::{SessionKeyId, ToggleState};

const SINGLE_DASH_LONG_FLAGS: [&str; 7] = [
    "-workdir",
    "-key",
    "-ghost",
    "-noplugins",
    "-scale",
    "-preview",
    "-headless-smoke",
];

/// High-level execution target selected from CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExecutionMode {
    /// Interactive GPUI desktop window loop.
    Gui,
    /// Non-GUI verification exercising real adapters, `CoreEngine`, and `UiBridge`.
    HeadlessSmoke,
}

/// Validated startup options consumed by [`crate::bootstrap`] and [`crate::main`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LaunchOptions {
    /// Optional explicit `-workdir` directory override.
    pub(crate) workdir: Option<PathBuf>,
    /// Sanitized local profile / session vault slot (`-key`, defaults to `"data"`).
    pub(crate) profile_key: SessionKeyId,
    /// CLI `-ghost` packet-suppression override.
    pub(crate) ghost_override: ToggleState,
    /// Whether optional plugin host integration stays enabled (`-noplugins` disables).
    pub(crate) plugins_enabled: ToggleState,
    /// Optional UI scale percentage override (`50..=300`) via `-scale`.
    pub(crate) scale_percent: Option<u16>,
    /// Core startup profile (`Live` vs `PreviewWorkspace`).
    pub(crate) start_mode: EngineStartMode,
    /// Interactive GUI vs headless wiring smoke verification.
    pub(crate) execution: ExecutionMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Parser)]
#[command(
    name = "luxurygram",
    version = env!("CARGO_PKG_VERSION"),
    about = "LuxuryGram Desktop — 100% Safe Rust + GPUI Telegram client"
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "clap Parser models four independent boolean CLI launch flags"
)]
struct RawAppCli {
    /// Custom workspace / tdata storage directory (`-workdir <dir>`).
    #[arg(long = "workdir", value_name = "DIR")]
    workdir: Option<PathBuf>,

    /// Sanitized profile / vault slot name (`-key <name>`, `[A-Za-z0-9_-]`, max 64 chars).
    #[arg(long = "key", value_name = "NAME", value_parser = parse_session_key)]
    key: Option<SessionKeyId>,

    /// Force Ghost Mode packet suppression for this session (`-ghost`).
    #[arg(long = "ghost")]
    ghost: bool,

    /// Disable optional plugin subsystem loading at startup (`-noplugins`).
    #[arg(long = "noplugins")]
    noplugins: bool,

    /// Override UI scale percentage between 50 and 300 (`-scale <pct>`).
    #[arg(
        long = "scale",
        value_name = "PCT",
        value_parser = clap::value_parser!(u16).range(50..=300)
    )]
    scale: Option<u16>,

    /// Seed the pre-login inspection workspace so all panes render prior to Telegram login.
    #[arg(long = "preview")]
    preview: bool,

    /// Verify real storage, `MTProto`, `CoreEngine`, `UiBridge`, and brand asset wiring without GUI.
    #[arg(long = "headless-smoke")]
    headless_smoke: bool,
}

/// Action returned after parsing OS arguments so `--help`/`--version` exit cleanly with code 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CliOutcome {
    /// Proceed with application startup using validated [`LaunchOptions`].
    Launch(LaunchOptions),
    /// Print `--help` or `--version` text already emitted by `clap` and exit cleanly.
    ExitSuccess(String),
}

fn parse_session_key(raw: &str) -> Result<SessionKeyId, String> {
    SessionKeyId::try_new(raw).map_err(|err| format!("invalid profile key `{raw}`: {err}"))
}

/// Normalizes single-dash legacy Telegram Desktop flags (`-workdir`, `-key`, `-ghost`, ...)
/// into `--flag` form before passing them to `clap`.
pub(crate) fn normalize_cli_args<I, S>(args: I) -> Vec<OsString>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut normalized = Vec::new();
    let mut passthrough = false;

    for (index, item) in args.into_iter().enumerate() {
        let os = item.into();
        if index == 0 || passthrough {
            normalized.push(os);
            continue;
        }
        if os == "--" {
            passthrough = true;
            normalized.push(os);
            continue;
        }
        if let Some(arg_str) = os.to_str()
            && is_single_dash_long_flag(arg_str)
        {
            normalized.push(OsString::from(format!("-{arg_str}")));
            continue;
        }
        normalized.push(os);
    }

    normalized
}

fn is_single_dash_long_flag(arg: &str) -> bool {
    SINGLE_DASH_LONG_FLAGS.iter().any(|&flag| {
        arg == flag
            || arg
                .strip_prefix(flag)
                .is_some_and(|rest| rest.starts_with('='))
    })
}

/// Parses an iterator of OS arguments into [`CliOutcome`], validating `-workdir` and `-key`.
///
/// # Errors
///
/// Returns an error if CLI syntax, `-key` characters/length, `-scale` bounds (`50..=300`),
/// or `-workdir` emptiness fails validation.
pub(crate) fn parse_args_from<I, S>(args: I) -> Result<CliOutcome>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let normalized = normalize_cli_args(args);
    match RawAppCli::try_parse_from(normalized) {
        Ok(raw) => {
            if let Some(dir) = &raw.workdir
                && dir.as_os_str().is_empty()
            {
                bail!("-workdir path must not be empty");
            }
            Ok(CliOutcome::Launch(LaunchOptions {
                workdir: raw.workdir,
                profile_key: raw.key.unwrap_or_else(SessionKeyId::default_profile),
                ghost_override: if raw.ghost {
                    ToggleState::Enabled
                } else {
                    ToggleState::Disabled
                },
                plugins_enabled: if raw.noplugins {
                    ToggleState::Disabled
                } else {
                    ToggleState::Enabled
                },
                scale_percent: raw.scale,
                start_mode: if raw.preview {
                    EngineStartMode::PreviewWorkspace
                } else {
                    EngineStartMode::Live
                },
                execution: if raw.headless_smoke {
                    ExecutionMode::HeadlessSmoke
                } else {
                    ExecutionMode::Gui
                },
            }))
        }
        Err(err)
            if matches!(
                err.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) =>
        {
            Ok(CliOutcome::ExitSuccess(err.to_string()))
        }
        Err(err) => Err(anyhow::Error::new(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_single_dash_and_double_dash_flags() {
        let outcome = parse_args_from([
            "luxurygram",
            "-workdir",
            "D:\\Temp\\lg-profile",
            "-key",
            "Work_Slot-01",
            "-ghost",
            "-noplugins",
            "-scale",
            "125",
            "--preview",
            "--headless-smoke",
        ])
        .expect("valid single-dash flags must parse cleanly");

        let CliOutcome::Launch(opts) = outcome else {
            panic!("expected launch options");
        };
        assert_eq!(opts.workdir, Some(PathBuf::from("D:\\Temp\\lg-profile")));
        assert_eq!(opts.profile_key.as_str(), "work_slot-01");
        assert_eq!(opts.ghost_override, ToggleState::Enabled);
        assert_eq!(opts.plugins_enabled, ToggleState::Disabled);
        assert_eq!(opts.scale_percent, Some(125));
        assert_eq!(opts.start_mode, EngineStartMode::PreviewWorkspace);
        assert_eq!(opts.execution, ExecutionMode::HeadlessSmoke);
    }

    #[test]
    fn rejects_invalid_session_keys_and_out_of_range_scales() {
        let traversal = parse_args_from(["luxurygram", "-key", "../escape"]);
        assert!(
            traversal.is_err(),
            "path traversal inside -key must be rejected"
        );

        let too_small = parse_args_from(["luxurygram", "-scale", "25"]);
        assert!(too_small.is_err(), "-scale below 50 must fail validation");

        let too_large = parse_args_from(["luxurygram", "-scale=450"]);
        assert!(too_large.is_err(), "-scale above 300 must fail validation");
    }

    #[test]
    fn help_and_version_return_clean_exit_outcome() {
        let help = parse_args_from(["luxurygram", "--help"]).expect("--help must succeed");
        assert!(matches!(help, CliOutcome::ExitSuccess(text) if text.contains("LuxuryGram")));

        let ver = parse_args_from(["luxurygram", "--version"]).expect("--version must succeed");
        assert!(matches!(ver, CliOutcome::ExitSuccess(text) if text.contains("0.0.1")));
    }
}
