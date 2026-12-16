//! Pure-Rust codec for Telegram Desktop `tdata/settingss` (`TDF$` + legacy `PBKDF2-SHA1` + `AES-256-IGE`).
//!
//! Matches `Telegram/SourceFiles/storage/localstorage.cpp` (`ReadSettings`/`WriteSettings`)
//! so `LuxuryGram` both exports core visual/desktop preferences into `tdata/settingss` and
//! can bootstrap `LuxurySettings` when `luxury_settings.json` does not yet exist.

use std::fs;
use std::path::Path;

use luxurygram_domain::{LuxurySettings, ThemePreset};

use crate::error::StorageError;
use crate::tdata_crypto::{
    TDATA_SALT_LEN, create_legacy_local_key, decrypt_local, prepare_encrypted, random_bytes_32,
};
use crate::tdata_format::{
    DBI_APPLICATION_SETTINGS, DBI_AUTO_START, DBI_AUTO_UPDATE, DBI_BACKGROUND_KEY,
    DBI_DIALOG_LAST_PATH, DBI_FALLBACK_PRODUCTION_CONFIG, DBI_LANG_PACK_KEY, DBI_LANGUAGES_KEY,
    DBI_LAST_UPDATE_CHECK, DBI_POWER_SAVING, DBI_SCALE_PERCENT, DBI_SEEN_TRAY_TOOLTIP,
    DBI_SEND_TO_MENU, DBI_START_MINIMIZED, DBI_THEME_KEY, DBI_TILE_BACKGROUND, QDataReader,
    QDataWriter, TDF_APP_VERSION, read_tdf_file, write_tdf_file_atomic,
};

const SETTINGS_TDF_NAME: &str = "settings";
const LG_THEME_KEY_CLASSIC_DARK: u64 = 0;
const LG_THEME_KEY_DAYLIGHT: u64 = 0;
const LG_THEME_KEY_OBSIDIAN_GOLD: u64 = 0x4C47_4F42_5349_4449;
const LG_THEME_KEY_TINTED_BLUE: u64 = 0x5449_4E54_4544_424C;

/// Subset of `Telegram Desktop` settings recovered from or synchronized to `tdata/settingss`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TdataSettingsOverlay {
    /// Interface zoom percentage (`50..=300`) when explicitly persisted (`dbiScalePercent`).
    pub ui_scale_percent: Option<u16>,
    /// Derived theme preset from `dbiThemeKey` (`keyDay`, `keyNight`, `nightMode`).
    pub theme_preset: Option<ThemePreset>,
    /// Auto-start flag (`dbiAutoStart`).
    pub auto_start: Option<bool>,
    /// Start minimized to tray flag (`dbiStartMinimized`).
    pub start_minimized: Option<bool>,
    /// Auto-update flag (`dbiAutoUpdate`).
    pub auto_update: Option<bool>,
    /// Windows "Send To" context menu integration flag (`dbiSendToMenu`).
    pub send_to_menu: Option<bool>,
    /// Global power-saving bitmask (`dbiPowerSaving`).
    pub power_saving_mask: Option<i32>,
}

impl TdataSettingsOverlay {
    /// Applies imported `tdata/settingss` values onto a baseline [`LuxurySettings`] struct.
    pub fn apply_to(&self, target: &mut LuxurySettings) {
        if let Some(scale) = self.ui_scale_percent
            && (50..=300).contains(&scale)
        {
            target.ui_scale_percent = scale;
        }
        if let Some(theme) = self.theme_preset {
            target.theme_preset = theme;
        }
    }
}

/// Reads and decrypts `<tdata_dir>/settingss` (or legacy `settings0`/`settings1`) if present.
///
/// # Errors
///
/// Returns [`StorageError`] if `settingss` exists on disk and fails `TDF$` checksum
/// verification, `AES-256-IGE` decryption, or Qt stream decoding.
pub fn load_tdata_settings(tdata_dir: &Path) -> Result<Option<TdataSettingsOverlay>, StorageError> {
    let Some((_version, stream_bytes)) = read_tdf_file(tdata_dir, SETTINGS_TDF_NAME)? else {
        return Ok(None);
    };

    let (salt, encrypted) = parse_settings_outer(&stream_bytes)?;
    let key = create_legacy_local_key(b"", &salt);
    let plaintext = decrypt_local(&encrypted, &key)?;
    decode_settings_blocks(&plaintext).map(Some)
}

/// Encrypts and atomically writes `<tdata_dir>/settingss` matching `tdesktop`'s `TDF$` format.
///
/// Reuses the existing 32-byte salt from `<tdata_dir>/settingss` when readable so repeated
/// saves stay minimal; otherwise generates a fresh 32-byte salt.
///
/// # Errors
///
/// Returns [`StorageError`] on directory creation, `AES-256-IGE` encryption, or atomic write error.
pub fn save_tdata_settings(
    tdata_dir: &Path,
    settings: &LuxurySettings,
) -> Result<(), StorageError> {
    fs::create_dir_all(tdata_dir).map_err(|e| StorageError::io("create tdata settings dir", e))?;

    let salt = existing_settings_salt(tdata_dir).unwrap_or_else(random_bytes_32);
    let key = create_legacy_local_key(b"", &salt);
    let inner = encode_settings_blocks(settings);
    let encrypted = prepare_encrypted(&inner, &key)?;

    let mut outer = QDataWriter::new();
    outer.write_bytes(Some(&salt));
    outer.write_bytes(Some(&encrypted));

    write_tdf_file_atomic(
        tdata_dir,
        SETTINGS_TDF_NAME,
        TDF_APP_VERSION,
        &outer.into_bytes(),
    )
}

fn existing_settings_salt(tdata_dir: &Path) -> Option<[u8; TDATA_SALT_LEN]> {
    let (_, raw) = read_tdf_file(tdata_dir, SETTINGS_TDF_NAME).ok().flatten()?;
    let (salt, _) = parse_settings_outer(&raw).ok()?;
    Some(salt)
}

fn parse_settings_outer(
    stream_bytes: &[u8],
) -> Result<([u8; TDATA_SALT_LEN], Vec<u8>), StorageError> {
    let mut r = QDataReader::new(stream_bytes);
    let salt_vec = r.read_bytes()?;
    let salt: [u8; TDATA_SALT_LEN] = salt_vec.try_into().map_err(|_| StorageError::Codec {
        reason: "invalid salt length in tdata settingss",
    })?;
    let encrypted = r.read_bytes()?;
    Ok((salt, encrypted))
}

fn encode_settings_blocks(settings: &LuxurySettings) -> Vec<u8> {
    let mut w = QDataWriter::new();

    w.write_u32(DBI_AUTO_START);
    w.write_i32(0);

    w.write_u32(DBI_START_MINIMIZED);
    w.write_i32(0);

    w.write_u32(DBI_SEND_TO_MENU);
    w.write_i32(1);

    w.write_u32(DBI_AUTO_UPDATE);
    w.write_i32(1);

    w.write_u32(DBI_SCALE_PERCENT);
    w.write_i32(i32::from(settings.ui_scale_percent));

    let (key_day, key_night, night_mode) = theme_preset_to_dbi_key(settings.theme_preset);
    w.write_u32(DBI_THEME_KEY);
    w.write_u64(key_day);
    w.write_u64(key_night);
    w.write_u32(night_mode);

    w.into_bytes()
}

fn decode_settings_blocks(plaintext: &[u8]) -> Result<TdataSettingsOverlay, StorageError> {
    let mut r = QDataReader::new(plaintext);
    let mut overlay = TdataSettingsOverlay::default();

    while !r.is_at_end() {
        let block_id = r.read_u32()?;
        match block_id {
            DBI_AUTO_START => overlay.auto_start = Some(r.read_i32()? == 1),
            DBI_START_MINIMIZED => overlay.start_minimized = Some(r.read_i32()? == 1),
            DBI_SEND_TO_MENU => overlay.send_to_menu = Some(r.read_i32()? == 1),
            DBI_AUTO_UPDATE => overlay.auto_update = Some(r.read_i32()? == 1),
            DBI_SEEN_TRAY_TOOLTIP | DBI_LAST_UPDATE_CHECK => {
                let _ignored = r.read_i32()?;
            }
            DBI_POWER_SAVING => overlay.power_saving_mask = Some(r.read_i32()?),
            DBI_SCALE_PERCENT => overlay.ui_scale_percent = parse_scale_percent(r.read_i32()?),
            DBI_DIALOG_LAST_PATH => {
                let _path = r.read_qstring()?;
            }
            DBI_FALLBACK_PRODUCTION_CONFIG | DBI_APPLICATION_SETTINGS => {
                let _blob = r.read_bytes()?;
            }
            DBI_THEME_KEY => {
                let key_day = r.read_u64()?;
                let key_night = r.read_u64()?;
                let night_mode = r.read_u32()?;
                overlay.theme_preset =
                    Some(dbi_key_to_theme_preset(key_day, key_night, night_mode));
            }
            DBI_BACKGROUND_KEY => {
                let _day = r.read_u64()?;
                let _night = r.read_u64()?;
            }
            DBI_TILE_BACKGROUND => {
                let _tile_day = r.read_i32()?;
                let _tile_night = r.read_i32()?;
            }
            DBI_LANG_PACK_KEY | DBI_LANGUAGES_KEY => {
                let _key = r.read_u64()?;
            }
            other => {
                tracing::debug!(
                    block_id = other,
                    "stopping settingss scan at unknown dbi block"
                );
                break;
            }
        }
    }

    Ok(overlay)
}

fn parse_scale_percent(raw: i32) -> Option<u16> {
    if raw == 0 {
        return Some(100);
    }
    let scale = u16::try_from(raw).ok()?;
    (50..=300).contains(&scale).then_some(scale)
}

const fn theme_preset_to_dbi_key(preset: ThemePreset) -> (u64, u64, u32) {
    match preset {
        ThemePreset::Daylight => (LG_THEME_KEY_DAYLIGHT, 0, 0),
        ThemePreset::ObsidianGold => (0, LG_THEME_KEY_OBSIDIAN_GOLD, 1),
        ThemePreset::TintedBlue => (0, LG_THEME_KEY_TINTED_BLUE, 1),
        ThemePreset::ClassicDark | _ => (0, LG_THEME_KEY_CLASSIC_DARK, 1),
    }
}

const fn dbi_key_to_theme_preset(_key_day: u64, key_night: u64, night_mode: u32) -> ThemePreset {
    if night_mode == 0 {
        ThemePreset::Daylight
    } else if key_night == LG_THEME_KEY_OBSIDIAN_GOLD {
        ThemePreset::ObsidianGold
    } else if key_night == LG_THEME_KEY_TINTED_BLUE {
        ThemePreset::TintedBlue
    } else {
        ThemePreset::ClassicDark
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!(
            "luxurygram_tdata_settings_{label}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn settingss_roundtrip_scales_and_themes() {
        let dir = temp_dir("roundtrip");
        for (preset, scale) in [
            (ThemePreset::Daylight, 125_u16),
            (ThemePreset::ObsidianGold, 150),
            (ThemePreset::TintedBlue, 90),
            (ThemePreset::ClassicDark, 100),
        ] {
            let settings = LuxurySettings {
                theme_preset: preset,
                ui_scale_percent: scale,
                ..LuxurySettings::default()
            };

            save_tdata_settings(&dir, &settings).expect("save settingss");
            assert!(dir.join("settingss").exists(), "settingss file must exist");

            let loaded = load_tdata_settings(&dir)
                .expect("load settingss")
                .expect("overlay present");
            assert_eq!(loaded.theme_preset, Some(preset));
            assert_eq!(loaded.ui_scale_percent, Some(scale));
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_cpp_settingss_stream_with_mixed_blocks() {
        let mut inner = QDataWriter::new();
        inner.write_u32(DBI_AUTO_START);
        inner.write_i32(1);
        inner.write_u32(DBI_DIALOG_LAST_PATH);
        inner.write_qstring("C:\\Users\\Test\\Downloads");
        inner.write_u32(DBI_SCALE_PERCENT);
        inner.write_i32(175);
        inner.write_u32(DBI_THEME_KEY);
        inner.write_u64(0);
        inner.write_u64(0);
        inner.write_u32(1);
        inner.write_u32(DBI_TILE_BACKGROUND);
        inner.write_i32(0);
        inner.write_i32(1);

        let salt = [0x42_u8; TDATA_SALT_LEN];
        let key = create_legacy_local_key(b"", &salt);
        let encrypted = prepare_encrypted(&inner.into_bytes(), &key).expect("encrypt");
        let mut outer = QDataWriter::new();
        outer.write_bytes(Some(&salt));
        outer.write_bytes(Some(&encrypted));

        let dir = temp_dir("cpp_stream");
        fs::create_dir_all(&dir).expect("mkdir");
        write_tdf_file_atomic(&dir, "settings", TDF_APP_VERSION, &outer.into_bytes())
            .expect("write tdf");

        let loaded = load_tdata_settings(&dir)
            .expect("load cpp settingss")
            .expect("overlay");
        assert_eq!(loaded.auto_start, Some(true));
        assert_eq!(loaded.ui_scale_percent, Some(175));
        assert_eq!(loaded.theme_preset, Some(ThemePreset::ClassicDark));

        let _ = fs::remove_dir_all(&dir);
    }
}
