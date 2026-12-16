//! Workspace path resolution and `tdesktop`-compatible `tdata/` directory layout.

use std::env;
use std::fs;
#[cfg(any(target_os = "windows", test))]
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use directories::BaseDirs;
use luxurygram_domain::SessionKeyId;
use luxurygram_storage::TdesktopSessionVault;

use crate::cli::{ExecutionMode, LaunchOptions};

const APP_DATA_DIR_NAME: &str = "LuxuryGram Desktop";

/// RAII cleanup guard for an implicit temporary smoke workspace directory.
#[derive(Debug)]
pub(crate) struct DisposableWorkdir {
    root: PathBuf,
}

impl Drop for DisposableWorkdir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Resolved filesystem layout for a `LuxuryGram` profile workspace (`tdata/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppPaths {
    pub(crate) workdir: PathBuf,
    pub(crate) profile_key: SessionKeyId,
    pub(crate) tdata_dir: PathBuf,
    pub(crate) profile_dir: PathBuf,
    pub(crate) archive_path: PathBuf,
    pub(crate) search_dir: PathBuf,
    pub(crate) media_cache_dir: PathBuf,
    pub(crate) settings_path: PathBuf,
}

impl AppPaths {
    /// Derives `tdesktop`-compatible `tdata/` storage paths under `workdir` for `profile_key`.
    pub(crate) fn from_workdir(workdir: PathBuf, profile_key: SessionKeyId) -> Self {
        let tdata_dir = workdir.join("tdata");
        let file_part = TdesktopSessionVault::compose_data_file_part(profile_key.as_str(), 0);
        let profile_dir = tdata_dir.join(file_part);
        let archive_path = profile_dir.join("archive.redb");
        let search_dir = profile_dir.join("search_index");
        let media_cache_dir = tdata_dir.join("media_cache");
        let settings_path = tdata_dir.join("luxury_settings.json");

        Self {
            workdir,
            profile_key,
            tdata_dir,
            profile_dir,
            archive_path,
            search_dir,
            media_cache_dir,
            settings_path,
        }
    }

    /// Creates `tdata/`, profile, media cache, and search directories if missing.
    ///
    /// # Errors
    ///
    /// Returns an error if creating any storage directory fails.
    pub(crate) fn ensure_directories(&self) -> Result<()> {
        fs::create_dir_all(&self.tdata_dir).with_context(|| {
            format!(
                "failed creating tdata directory {}",
                self.tdata_dir.display()
            )
        })?;
        fs::create_dir_all(&self.profile_dir).with_context(|| {
            format!(
                "failed creating profile directory {}",
                self.profile_dir.display()
            )
        })?;
        fs::create_dir_all(&self.media_cache_dir).with_context(|| {
            format!(
                "failed creating media cache directory {}",
                self.media_cache_dir.display()
            )
        })?;
        fs::create_dir_all(&self.search_dir).with_context(|| {
            format!(
                "failed creating search index directory {}",
                self.search_dir.display()
            )
        })?;
        Ok(())
    }
}

/// Resolves the target working directory and optional RAII cleanup guard for `--headless-smoke`.
///
/// Matches `Telegram/SourceFiles/logs.cpp` (`cWorkingDir()`):
/// 1. Explicit `-workdir <dir>` always wins.
/// 2. `--headless-smoke` uses a disposable temp directory.
/// 3. Windows GUI mode checks whether the executable directory is writable (portable mode);
///    otherwise falls back to `%APPDATA%\LuxuryGram Desktop`.
/// 4. Non-Windows GUI mode uses `$XDG_DATA_HOME/LuxuryGram Desktop` / `Application Support`.
///
/// # Errors
///
/// Returns an error if creating a smoke temp directory or reading `current_dir` fails.
pub(crate) fn resolve_workdir(
    launch: &LaunchOptions,
) -> Result<(PathBuf, Option<DisposableWorkdir>)> {
    if let Some(explicit) = &launch.workdir {
        return Ok((explicit.clone(), None));
    }
    if launch.execution == ExecutionMode::HeadlessSmoke {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0_u128, |d| d.as_nanos());
        let dir = env::temp_dir().join(format!("luxurygram-smoke-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir)
            .with_context(|| format!("failed creating smoke tempdir {}", dir.display()))?;
        return Ok((dir.clone(), Some(DisposableWorkdir { root: dir })));
    }

    let exe_dir = env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let fallback_data_dir = platform_app_data_dir();
    let dir = resolve_gui_workdir(exe_dir.as_deref(), fallback_data_dir.as_deref())?;
    Ok((dir, None))
}

/// Resolves GUI working directory from optional `exe_dir` (Windows portable probe) and
/// `fallback_data_dir`.
fn resolve_gui_workdir(
    exe_dir: Option<&Path>,
    fallback_data_dir: Option<&Path>,
) -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    if let Some(dir) = exe_dir
        && probe_writable_workdir(dir)
    {
        return Ok(dir.to_path_buf());
    }
    #[cfg(not(target_os = "windows"))]
    let _ = exe_dir;

    if let Some(data_dir) = fallback_data_dir {
        return Ok(data_dir.to_path_buf());
    }
    let cwd = env::current_dir().context("failed resolving fallback working directory")?;
    Ok(cwd.join(".luxurygram"))
}

fn platform_app_data_dir() -> Option<PathBuf> {
    if let Some(base) = BaseDirs::new() {
        return Some(base.data_dir().join(APP_DATA_DIR_NAME));
    }
    #[cfg(target_os = "windows")]
    if let Some(appdata) = env::var_os("APPDATA")
        && !appdata.is_empty()
    {
        return Some(PathBuf::from(appdata).join(APP_DATA_DIR_NAME));
    }
    None
}

/// Checks whether `dir` (or `dir/tdata` if it already exists) accepts file writes,
/// matching C++ `Telegram/SourceFiles/logs.cpp` `TestWorkingPath`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn probe_writable_workdir(dir: &Path) -> bool {
    let tdata = dir.join("tdata");
    if tdata.is_dir() {
        is_dir_writable(&tdata)
    } else {
        is_dir_writable(dir)
    }
}

#[cfg(any(target_os = "windows", test))]
fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let probe = dir.join(format!(".luxurygram_probe_{}_{nanos}", std::process::id()));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_paths_use_tdesktop_tdata_layout_without_vault_key_or_redb() {
        let root = PathBuf::from("portable_root");
        let paths = AppPaths::from_workdir(root.clone(), SessionKeyId::default_profile());

        assert_eq!(
            paths.tdata_dir,
            root.join("tdata"),
            "tdata_dir must sit directly under workdir"
        );
        assert_eq!(
            paths.profile_dir,
            root.join("tdata").join("D877F783D5D3EF8C"),
            "default profile must map to tdesktop ToFilePart('data')"
        );
        assert_eq!(
            paths.settings_path,
            root.join("tdata").join("luxury_settings.json"),
            "luxury_settings.json must live directly under tdata/"
        );
        assert_eq!(
            paths.archive_path,
            paths.profile_dir.join("archive.redb"),
            "archive.redb must live under profile_dir"
        );
        assert_eq!(
            paths.search_dir,
            paths.profile_dir.join("search_index"),
            "search_index must live under profile_dir"
        );
    }

    #[test]
    fn probe_writable_workdir_detects_writable_dir_and_falls_back_when_unwritable() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0_u128, |d| d.as_nanos());
        let portable_dir = env::temp_dir().join(format!(
            "luxurygram-portable-probe-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&portable_dir).expect("create portable test dir");
        assert!(
            probe_writable_workdir(&portable_dir),
            "fresh writable directory must pass portable probe"
        );

        let existing_tdata = portable_dir.join("tdata");
        fs::create_dir_all(&existing_tdata).expect("create existing tdata dir");
        assert!(
            probe_writable_workdir(&portable_dir),
            "portable probe must succeed when existing tdata/ is writable"
        );

        let fallback = PathBuf::from("fallback_appdata").join("LuxuryGram Desktop");
        #[cfg(target_os = "windows")]
        {
            let chosen_portable =
                resolve_gui_workdir(Some(&portable_dir), Some(&fallback)).expect("portable choice");
            assert_eq!(
                chosen_portable, portable_dir,
                "Windows GUI mode must choose writable exe_dir (portable mode)"
            );
        }

        let missing_exe_dir = portable_dir.join("does_not_exist");
        let chosen_fallback =
            resolve_gui_workdir(Some(&missing_exe_dir), Some(&fallback)).expect("fallback choice");
        assert_eq!(
            chosen_fallback, fallback,
            "unwritable/missing exe_dir must fall back cleanly to AppData directory"
        );

        let _ = fs::remove_dir_all(&portable_dir);
    }
}
