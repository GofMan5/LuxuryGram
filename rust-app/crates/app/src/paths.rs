//! Workspace path resolution and local vault key material management for `LuxuryGram`.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use chacha20poly1305::aead::Generate as _;
use directories::ProjectDirs;
use luxurygram_domain::SessionKeyId;
use zeroize::{Zeroize as _, Zeroizing};

use crate::cli::{ExecutionMode, LaunchOptions};

const VAULT_KEY_BYTES: usize = 32;
const SMOKE_ENV_PASSPHRASE: &str = "LUXURYGRAM_VAULT_PASSPHRASE";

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

/// Resolved filesystem layout for a `LuxuryGram` profile workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppPaths {
    pub(crate) workdir: PathBuf,
    pub(crate) profile_key: SessionKeyId,
    pub(crate) tdata_dir: PathBuf,
    pub(crate) profile_dir: PathBuf,
    pub(crate) vault_path: PathBuf,
    pub(crate) vault_key_path: PathBuf,
    pub(crate) archive_path: PathBuf,
    pub(crate) search_dir: PathBuf,
    pub(crate) media_cache_dir: PathBuf,
    pub(crate) settings_path: PathBuf,
}

impl AppPaths {
    /// Derives all storage paths under `workdir` for the validated `profile_key`.
    pub(crate) fn from_workdir(workdir: PathBuf, profile_key: SessionKeyId) -> Self {
        let tdata_dir = workdir.join("tdata");
        let profile_dir = tdata_dir.join(profile_key.as_str());
        let vault_path = profile_dir.join("vault.redb");
        let vault_key_path = profile_dir.join("vault.key");
        let archive_path = profile_dir.join("archive.redb");
        let search_dir = profile_dir.join("search_index");
        let media_cache_dir = tdata_dir.join("media_cache");
        let settings_path = tdata_dir.join("luxury_settings.json");

        Self {
            workdir,
            profile_key,
            tdata_dir,
            profile_dir,
            vault_path,
            vault_key_path,
            archive_path,
            search_dir,
            media_cache_dir,
            settings_path,
        }
    }

    /// Creates profile, media cache, and search directories if missing.
    ///
    /// # Errors
    ///
    /// Returns an error if creating any storage directory fails.
    pub(crate) fn ensure_directories(&self) -> Result<()> {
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
    if let Some(proj) = ProjectDirs::from("io.github.gofman5", "LuxuryGram", "LuxuryGram") {
        return Ok((proj.data_local_dir().to_path_buf(), None));
    }
    let cwd = env::current_dir().context("failed resolving fallback working directory")?;
    Ok((cwd.join(".luxurygram"), None))
}

/// Loads `LUXURYGRAM_VAULT_PASSPHRASE` or an OS-CSPRNG 32-byte keyfile at `paths.vault_key_path`.
///
/// # Errors
///
/// Returns an error if an existing keyfile has invalid length or atomic key creation fails.
pub(crate) fn load_or_create_vault_passphrase(paths: &AppPaths) -> Result<Zeroizing<Vec<u8>>> {
    if let Some(env_val) = env::var_os(SMOKE_ENV_PASSPHRASE) {
        let raw = env_val.as_encoded_bytes();
        if !raw.is_empty() {
            return Ok(Zeroizing::new(raw.to_vec()));
        }
    }

    if paths.vault_key_path.exists() {
        let existing = fs::read(&paths.vault_key_path).with_context(|| {
            format!(
                "failed reading vault key file {}",
                paths.vault_key_path.display()
            )
        })?;
        let buf = Zeroizing::new(existing);
        if buf.len() != VAULT_KEY_BYTES {
            bail!(
                "vault key file {} has invalid length {} (expected {VAULT_KEY_BYTES})",
                paths.vault_key_path.display(),
                buf.len()
            );
        }
        return Ok(buf);
    }

    let mut generated = Zeroizing::new(chacha20poly1305::Key::generate().to_vec());
    write_vault_key_atomically(&paths.vault_key_path, &generated)?;
    if generated.len() != VAULT_KEY_BYTES {
        generated.zeroize();
        bail!("generated vault key has unexpected byte count");
    }
    Ok(generated)
}

fn write_vault_key_atomically(path: &Path, key_bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .context("vault key path missing parent directory")?;
    let tmp_path = parent.join(format!("vault.key.tmp.{}", std::process::id()));

    let write_res = (|| -> Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(not(target_os = "windows"))]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp_path)
            .with_context(|| format!("failed creating temp vault key {}", tmp_path.display()))?;
        file.write_all(key_bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("failed installing {}", path.display()));
    }
    Ok(())
}
