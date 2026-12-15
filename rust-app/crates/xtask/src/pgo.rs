//! Release fat-LTO and 3-step LLVM PGO (`llvm-profdata`) build orchestration.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::workspace::{
    CommandSpec, WorkspacePaths, capture_output, run_inherited, write_stdout_line,
};

/// Selects whether `--release` builds target portable x86-64 or `-Ctarget-cpu=native`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CpuTuning {
    /// Portable release binary suitable for distribution.
    Portable,
    /// Tuned specifically to the build host CPU (`-Ctarget-cpu=native`).
    Native,
}

/// Controls cleanup of temporary `./pgo-data` profile artifacts after merging & rebuilding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileRetention {
    /// Remove `./pgo-data` after step 3 completes.
    Clean,
    /// Preserve `./pgo-data` on disk for inspection.
    Keep,
}

/// Controls whether `pgo-build` executes Cargo/LLVM commands or only prints the planned pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunMode {
    /// Execute build commands.
    Execute,
    /// Inspect tool availability and print planned steps without invoking Cargo.
    DryRun,
}

/// Configuration for `xtask pgo-build`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PgoOptions {
    /// Optional Cargo package name (`None` builds `--workspace`).
    pub(crate) package: Option<String>,
    /// Optional executable workload to invoke during Step 2 profile collection.
    pub(crate) workload_bin: Option<PathBuf>,
    /// Arguments passed to `workload_bin` during Step 2.
    pub(crate) workload_args: Vec<String>,
    /// CPU target tuning (`Portable` vs `Native`).
    pub(crate) cpu_tuning: CpuTuning,
    /// Whether to clean temporary `pgo-data/` after PGO completes.
    pub(crate) retention: ProfileRetention,
    /// Execution vs dry-run mode.
    pub(crate) run_mode: RunMode,
}

/// Outcome summary produced by `xtask pgo-build`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PgoBuildReport {
    /// Path to `llvm-profdata` if detected on the host.
    pub(crate) llvm_profdata: Option<PathBuf>,
    /// Whether the full 3-step PGO pipeline ran (`false` when falling back to fat-LTO only).
    pub(crate) pgo_applied: bool,
    /// Human-readable status summary.
    pub(crate) summary: String,
}

/// Discovers `llvm-profdata` in `PATH` or the active `rustc` sysroot.
pub(crate) fn find_llvm_profdata(paths: &WorkspacePaths) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "llvm-profdata.exe"
    } else {
        "llvm-profdata"
    };

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let output = capture_output(&CommandSpec {
        program: "rustc",
        args: &["--print", "sysroot"],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })
    .ok()?;
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    find_file_recursive(&sysroot, exe_name)
}

fn find_file_recursive(root: &Path, target_name: &str) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(target_name))
            {
                return Some(path);
            }
        }
    }
    None
}

/// Runs either the 3-step LLVM PGO build (if `llvm-profdata` is present) or a clean fat-LTO release build.
///
/// # Errors
///
/// Returns an error if Cargo compilation, profile collection, or `llvm-profdata merge` fails.
pub(crate) fn run_pgo_build(paths: &WorkspacePaths, opts: &PgoOptions) -> Result<PgoBuildReport> {
    let llvm_profdata = find_llvm_profdata(paths);
    let target_flags = cargo_target_args(opts.package.as_deref());
    let native_flag = match opts.cpu_tuning {
        CpuTuning::Portable => "",
        CpuTuning::Native => " -Ctarget-cpu=native",
    };

    let Some(profdata_bin) = llvm_profdata.as_ref() else {
        return run_fallback_release_build(paths, opts, &target_flags, native_flag);
    };

    run_three_step_pgo(paths, opts, profdata_bin, &target_flags, native_flag)
}

fn run_fallback_release_build(
    paths: &WorkspacePaths,
    opts: &PgoOptions,
    target_flags: &[String],
    native_flag: &str,
) -> Result<PgoBuildReport> {
    write_stdout_line(
        "[xtask pgo-build] `llvm-profdata` (`llvm-tools-preview`) was not found in PATH or `rustc --print sysroot`.",
    )?;
    write_stdout_line(
        "[xtask pgo-build] Install with `rustup component add llvm-tools-preview` to enable 3-step LLVM PGO.",
    )?;
    write_stdout_line(
        "[xtask pgo-build] Falling back cleanly to `--release` fat-LTO build (`lto = \"fat\"`, `codegen-units = 1`, `panic = \"abort\"`).",
    )?;

    let mut args = vec!["build", "--release"];
    for arg in target_flags {
        args.push(arg.as_str());
    }

    let extra_rustflags = compose_rustflags(native_flag.trim());
    let env_pairs = rustflags_env_slice(extra_rustflags.as_deref());

    if opts.run_mode == RunMode::DryRun {
        write_stdout_line(&format!(
            "[xtask pgo-build] dry-run fallback: cargo {}",
            args.join(" ")
        ))?;
    } else {
        run_inherited(&CommandSpec {
            program: "cargo",
            args: &args,
            cwd: &paths.rust_app_root,
            extra_env: &env_pairs,
        })?;
    }

    Ok(PgoBuildReport {
        llvm_profdata: None,
        pgo_applied: false,
        summary: "clean --release fat-LTO build completed (LLVM PGO skipped: llvm-profdata absent)"
            .to_owned(),
    })
}

fn run_three_step_pgo(
    paths: &WorkspacePaths,
    opts: &PgoOptions,
    profdata_bin: &Path,
    target_flags: &[String],
    native_flag: &str,
) -> Result<PgoBuildReport> {
    write_stdout_line(&format!(
        "[xtask pgo-build] found llvm-profdata at {}",
        profdata_bin.display()
    ))?;

    let pgo_dir = paths.rust_app_root.join("pgo-data");
    let merged_profdata = pgo_dir.join("merged.profdata");
    let pgo_dir_str = pgo_dir.to_string_lossy().into_owned();
    let merged_str = merged_profdata.to_string_lossy().into_owned();

    let mut build_args = vec!["build", "--release"];
    for arg in target_flags {
        build_args.push(arg.as_str());
    }

    let step1_flags = compose_rustflags(&format!("-Cprofile-generate={pgo_dir_str}{native_flag}"));
    let step3_flags = compose_rustflags(&format!("-Cprofile-use={merged_str}{native_flag}"));

    if opts.run_mode == RunMode::DryRun {
        write_stdout_line(&format!(
            "[xtask pgo-build] dry-run step 1: RUSTFLAGS=\"{}\" cargo {}",
            step1_flags.as_deref().unwrap_or_default(),
            build_args.join(" ")
        ))?;
        write_stdout_line(
            "[xtask pgo-build] dry-run step 2: collect representative .profraw profiles",
        )?;
        write_stdout_line(&format!(
            "[xtask pgo-build] dry-run step 3: {} merge -o {merged_str} {pgo_dir_str} && RUSTFLAGS=\"{}\" cargo {}",
            profdata_bin.display(),
            step3_flags.as_deref().unwrap_or_default(),
            build_args.join(" ")
        ))?;
        return Ok(PgoBuildReport {
            llvm_profdata: Some(profdata_bin.to_path_buf()),
            pgo_applied: false,
            summary: "dry-run 3-step LLVM PGO plan generated".to_owned(),
        });
    }

    if pgo_dir.exists() {
        fs::remove_dir_all(&pgo_dir)
            .with_context(|| format!("failed clearing {}", pgo_dir.display()))?;
    }
    fs::create_dir_all(&pgo_dir)
        .with_context(|| format!("failed creating {}", pgo_dir.display()))?;

    write_stdout_line("[xtask pgo-build] step 1/3: instrumented --release build...")?;
    let step1_env = rustflags_env_slice(step1_flags.as_deref());
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &build_args,
        cwd: &paths.rust_app_root,
        extra_env: &step1_env,
    })?;

    write_stdout_line("[xtask pgo-build] step 2/3: collecting representative profiles...")?;
    collect_pgo_profiles(paths, opts, &step1_env)?;

    let profraw_count = count_profraw_files(&pgo_dir)?;
    if profraw_count == 0 {
        bail!(
            "step 2 completed without generating any .profraw files inside {}",
            pgo_dir.display()
        );
    }

    write_stdout_line(&format!(
        "[xtask pgo-build] merging {profraw_count} .profraw file(s) via llvm-profdata..."
    ))?;
    let profdata_exe = profdata_bin.to_string_lossy();
    run_inherited(&CommandSpec {
        program: &profdata_exe,
        args: &["merge", "-o", &merged_str, &pgo_dir_str],
        cwd: &paths.rust_app_root,
        extra_env: &[],
    })?;

    write_stdout_line(
        "[xtask pgo-build] step 3/3: rebuilding --release with merged PGO profile...",
    )?;
    let step3_env = rustflags_env_slice(step3_flags.as_deref());
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &build_args,
        cwd: &paths.rust_app_root,
        extra_env: &step3_env,
    })?;

    if opts.retention == ProfileRetention::Clean {
        fs::remove_dir_all(&pgo_dir)
            .with_context(|| format!("failed cleaning temporary {}", pgo_dir.display()))?;
    }

    Ok(PgoBuildReport {
        llvm_profdata: Some(profdata_bin.to_path_buf()),
        pgo_applied: true,
        summary: format!(
            "3-step LLVM PGO + fat-LTO release build completed ({profraw_count} profile files merged)"
        ),
    })
}

fn collect_pgo_profiles(
    paths: &WorkspacePaths,
    opts: &PgoOptions,
    profile_env: &[(&str, &str)],
) -> Result<()> {
    if let Some(bin) = opts.workload_bin.as_ref() {
        let bin_str = bin.to_string_lossy();
        let arg_refs: Vec<&str> = opts.workload_args.iter().map(String::as_str).collect();
        run_inherited(&CommandSpec {
            program: &bin_str,
            args: &arg_refs,
            cwd: &paths.rust_app_root,
            extra_env: &[],
        })?;
        return Ok(());
    }

    // Representative deterministic workload exercising domain SoA kernels, design tokens, l10n, and translit.
    run_inherited(&CommandSpec {
        program: "cargo",
        args: &[
            "test",
            "--release",
            "-p",
            "luxurygram-domain",
            "-p",
            "luxurygram-design-tokens",
            "-p",
            "luxurygram-l10n",
            "-p",
            "luxurygram-zxcvbn-translit",
        ],
        cwd: &paths.rust_app_root,
        extra_env: profile_env,
    })
}

fn count_profraw_files(dir: &Path) -> Result<usize> {
    let mut count = 0_usize;
    for entry in fs::read_dir(dir).with_context(|| format!("failed reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("profraw") {
            count += 1;
        }
    }
    Ok(count)
}

fn cargo_target_args(package: Option<&str>) -> Vec<String> {
    match package {
        Some(pkg) => vec!["-p".to_owned(), pkg.to_owned()],
        None => vec!["--workspace".to_owned()],
    }
}

fn compose_rustflags(addition: &str) -> Option<String> {
    let existing = env::var("RUSTFLAGS").unwrap_or_default();
    let trimmed_existing = existing.trim();
    let trimmed_add = addition.trim();
    match (trimmed_existing.is_empty(), trimmed_add.is_empty()) {
        (true, true) => None,
        (false, true) => Some(trimmed_existing.to_owned()),
        (true, false) => Some(trimmed_add.to_owned()),
        (false, false) => Some(format!("{trimmed_existing} {trimmed_add}")),
    }
}

fn rustflags_env_slice(flags: Option<&str>) -> Vec<(&str, &str)> {
    match flags {
        Some(val) => vec![("RUSTFLAGS", val)],
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CpuTuning, PgoOptions, ProfileRetention, RunMode, cargo_target_args, compose_rustflags,
        run_pgo_build,
    };
    use crate::workspace::WorkspacePaths;

    #[test]
    fn target_args_and_dry_run_report_cleanly() {
        assert_eq!(
            cargo_target_args(None),
            vec!["--workspace".to_owned()],
            "default target must be --workspace"
        );
        assert_eq!(
            cargo_target_args(Some("luxurygram")),
            vec!["-p".to_owned(), "luxurygram".to_owned()],
            "package target must pass -p <pkg>"
        );
        assert!(
            compose_rustflags("-Ctarget-cpu=native")
                .as_deref()
                .is_some_and(|s| s.contains("-Ctarget-cpu=native")),
            "compose_rustflags must preserve added flag"
        );

        let paths = WorkspacePaths::discover().expect("discover workspace");
        let report = run_pgo_build(
            &paths,
            &PgoOptions {
                package: None,
                workload_bin: None,
                workload_args: Vec::new(),
                cpu_tuning: CpuTuning::Portable,
                retention: ProfileRetention::Clean,
                run_mode: RunMode::DryRun,
            },
        )
        .expect("dry-run pgo-build must succeed");
        assert!(
            !report.summary.is_empty(),
            "dry-run report must contain non-empty summary"
        );
    }
}
