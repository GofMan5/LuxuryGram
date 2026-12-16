//! Atomic JSON settings persistence (`luxury_settings.json`, `4 MiB` cap,
//! `.broken.<ts>` corrupt-file preservation, and per-key schema repair).

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use luxurygram_domain::{
    BoxFuture, DomainError, LuxurySettings, MAX_SETTINGS_BYTES, SettingsRepository,
};
use parking_lot::Mutex;
use serde_json::{Map, Value};

use crate::error::StorageError;

/// JSON settings repository implementing [`SettingsRepository`] with atomic saves
/// and damaged-file rescue parity (`luxury_settings.json.broken.<ts>`).
#[derive(Debug)]
pub struct JsonSettingsRepository {
    path: PathBuf,
    io_lock: Mutex<()>,
    write_blocked: AtomicBool,
    temp_seq: AtomicU64,
}

impl JsonSettingsRepository {
    /// Creates a repository backed by `path` (e.g., `<workdir>/tdata/luxury_settings.json`).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            io_lock: Mutex::new(()),
            write_blocked: AtomicBool::new(false),
            temp_seq: AtomicU64::new(0),
        }
    }

    /// Returns the managed JSON file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns `true` if a corrupt settings file could not be rescued safely,
    /// blocking destructive overwrites until manually resolved.
    pub fn is_write_blocked(&self) -> bool {
        self.write_blocked.load(Ordering::Acquire)
    }

    /// Loads validated [`LuxurySettings`] synchronously.
    ///
    /// Missing files return defaults. Oversized or non-object/corrupt JSON files
    /// are moved aside as `<file>.broken.<ts>` before falling back to defaults.
    /// Object payloads with partially invalid fields keep valid keys and repair
    /// broken ones (`dropMismatchedKeys` parity).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Io`] only when unexpected filesystem metadata/read failures
    /// occur beyond normal file absence or recoverable corruption.
    pub fn load_sync(&self) -> Result<LuxurySettings, StorageError> {
        let _guard = self.io_lock.lock();
        if !self.path.exists() {
            let mut imported = LuxurySettings::default();
            if let Some(parent) = self.path.parent() {
                match crate::tdata_settings::load_tdata_settings(parent) {
                    Ok(Some(overlay)) => overlay.apply_to(&mut imported),
                    Ok(None) => {}
                    Err(err) => {
                        tracing::warn!(%err, dir = %parent.display(), "ignoring unreadable tdata settingss");
                    }
                }
            }
            return Ok(imported);
        }

        let meta =
            fs::metadata(&self.path).map_err(|e| StorageError::io("settings metadata", e))?;
        let max_bytes_u64 = u64::try_from(MAX_SETTINGS_BYTES).unwrap_or(u64::MAX);
        if meta.len() > max_bytes_u64 {
            tracing::warn!(
                size = meta.len(),
                limit = MAX_SETTINGS_BYTES,
                path = %self.path.display(),
                "settings file exceeds 4 MiB limit; rescuing as .broken"
            );
            self.rescue_corrupt_file();
            return Ok(LuxurySettings::default());
        }

        let bytes = match fs::read(&self.path) {
            Ok(data) => data,
            Err(err) => {
                tracing::warn!(%err, path = %self.path.display(), "settings read failed; rescuing");
                self.rescue_corrupt_file();
                return Ok(LuxurySettings::default());
            }
        };

        if bytes.len() > MAX_SETTINGS_BYTES {
            self.rescue_corrupt_file();
            return Ok(LuxurySettings::default());
        }

        let Ok(Value::Object(raw_map)) = serde_json::from_slice::<Value>(&bytes) else {
            tracing::warn!(path = %self.path.display(), "damaged JSON settings; rescuing as .broken");
            self.rescue_corrupt_file();
            return Ok(LuxurySettings::default());
        };

        if let Ok(settings) =
            serde_json::from_value::<LuxurySettings>(Value::Object(raw_map.clone()))
            && settings.validate().is_ok()
        {
            return Ok(settings);
        }

        Ok(repair_settings_map(&raw_map))
    }

    /// Validates and persists `settings` atomically via temp-file + `sync_all` + rename.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on domain validation error, payload exceeding `4 MiB`,
    /// write-block guard after rescue failure, or filesystem I/O error.
    pub fn save_sync(&self, settings: &LuxurySettings) -> Result<(), StorageError> {
        let _guard = self.io_lock.lock();
        if self.write_blocked.load(Ordering::Acquire) {
            return Err(StorageError::Codec {
                reason: "settings saving disabled after failing to rescue corrupt file",
            });
        }

        settings.validate()?;
        let json_bytes = serde_json::to_vec_pretty(settings).map_err(|_| StorageError::Codec {
            reason: "failed to serialize LuxurySettings to JSON",
        })?;
        if json_bytes.len() > MAX_SETTINGS_BYTES {
            return Err(StorageError::Oversized {
                field: "luxury_settings.json",
                actual: u64::try_from(json_bytes.len()).unwrap_or(u64::MAX),
                limit: u64::try_from(MAX_SETTINGS_BYTES).unwrap_or(u64::MAX),
            });
        }

        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| StorageError::io("create settings dir", e))?;
        }

        let temp_path = self.next_temp_path();
        write_file_atomic(&temp_path, &self.path, &json_bytes)?;
        if let Some(parent) = self.path.parent() {
            crate::tdata_settings::save_tdata_settings(parent, settings)?;
        }
        Ok(())
    }

    fn next_temp_path(&self) -> PathBuf {
        let seq = self.temp_seq.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("luxury_settings.json");
        let tmp_name = format!(".{file_name}.tmp.{pid}.{seq}");
        self.path.with_file_name(tmp_name)
    }

    fn rescue_corrupt_file(&self) {
        let ts = unix_now_secs();
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("luxury_settings.json");

        let mut candidate = self.path.with_file_name(format!("{file_name}.broken.{ts}"));
        let mut suffix = 1_u32;
        while candidate.exists() {
            candidate = self
                .path
                .with_file_name(format!("{file_name}.broken.{ts}.{suffix}"));
            suffix = suffix.saturating_add(1);
        }

        if let Err(err) = fs::rename(&self.path, &candidate) {
            tracing::error!(
                %err,
                path = %self.path.display(),
                "failed to preserve damaged settings file; blocking future saves"
            );
            self.write_blocked.store(true, Ordering::Release);
        } else {
            tracing::warn!(
                rescued = %candidate.display(),
                "preserved damaged settings file"
            );
        }
    }
}

impl SettingsRepository for JsonSettingsRepository {
    fn load_settings(&self) -> BoxFuture<'_, Result<LuxurySettings, DomainError>> {
        let res = self.load_sync().map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn save_settings(&self, settings: &LuxurySettings) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .save_sync(settings)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }
}

fn repair_settings_map(raw: &Map<String, Value>) -> LuxurySettings {
    let defaults = LuxurySettings::default();
    let Ok(Value::Object(default_map)) = serde_json::to_value(&defaults) else {
        return defaults;
    };

    let mut working = default_map.clone();
    for (key, default_val) in &default_map {
        let Some(candidate) = raw.get(key) else {
            continue;
        };
        working.insert(key.clone(), candidate.clone());
        let valid = serde_json::from_value::<LuxurySettings>(Value::Object(working.clone()))
            .is_ok_and(|parsed| parsed.validate().is_ok());
        if !valid {
            tracing::warn!(setting_key = %key, "dropped invalid settings key during load repair");
            working.insert(key.clone(), default_val.clone());
        }
    }

    serde_json::from_value::<LuxurySettings>(Value::Object(working))
        .ok()
        .filter(|s| s.validate().is_ok())
        .unwrap_or(defaults)
}

fn write_file_atomic(
    temp_path: &Path,
    target_path: &Path,
    bytes: &[u8],
) -> Result<(), StorageError> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(temp_path)
        .map_err(|e| StorageError::io("create temp settings file", e))?;

    let write_res = (|| -> Result<(), StorageError> {
        file.write_all(bytes)
            .map_err(|e| StorageError::io("write temp settings file", e))?;
        file.sync_all()
            .map_err(|e| StorageError::io("sync temp settings file", e))?;
        Ok(())
    })();

    drop(file);
    if let Err(err) = write_res {
        let _ = fs::remove_file(temp_path);
        return Err(err);
    }

    if let Err(err) = replace_file(temp_path, target_path) {
        let _ = fs::remove_file(temp_path);
        return Err(err);
    }

    Ok(())
}

fn replace_file(src: &Path, dst: &Path) -> Result<(), StorageError> {
    // On Windows std::fs::rename uses MOVEFILE_REPLACE_EXISTING, replacing atomically
    // when on the same volume. Keep fallback handling if a transient share violation happens.
    fs::rename(src, dst).or_else(|first_err| {
        if dst.exists() {
            fs::remove_file(dst)
                .map_err(|e| StorageError::io("remove previous settings file", e))?;
            fs::rename(src, dst)
                .map_err(|e| StorageError::io("rename replacement settings file", e))
        } else {
            Err(StorageError::io("rename temp settings file", first_err))
        }
    })
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Atomically writes `bytes` to `target_path` using `temp_path` + `sync_all` + rename.
pub(crate) fn atomic_write_bytes(
    temp_path: &Path,
    target_path: &Path,
    bytes: &[u8],
) -> Result<(), StorageError> {
    if let Some(parent) = target_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| StorageError::io("create target dir", e))?;
    }
    write_file_atomic(temp_path, target_path, bytes)
}
