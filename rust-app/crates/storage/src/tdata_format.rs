//! Pure-Rust `Telegram Desktop` (`tdesktop`) `TDF$` container and Qt5 `QDataStream` codec.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use md5::{Digest as _, Md5};
use zeroize::Zeroizing;

use crate::error::StorageError;
use crate::settings_store::atomic_write_bytes;

pub use crate::tdata_keydata::MtpAuthorizationBlob;

/// Magic header prefix for every Telegram Desktop `tdata` file (`"TDF$"`).
pub const TDF_MAGIC: [u8; 4] = *b"TDF$";
/// Upstream Telegram Desktop `AppVersion` stamped into `TDF$` files (`7_005_001`).
pub const TDF_APP_VERSION: i32 = 7_005_001;
/// Wide-ID sentinel prefix (`~uint64(0)`) written by modern `serializeMtpAuthorization`.
pub const K_WIDE_IDS_TAG: u64 = u64::MAX;
/// `key_data` v2 trailer magic (`0x4B443200`).
pub const K_KEY_DATA_MAGIC: u32 = 0x4B44_3200;
/// `key_data` v2 trailer format version (`2`).
pub const K_KEY_DATA_FORMAT_VERSION: u32 = 2;

/// `dbiAutoStart` (`0x06`) settings block ID.
pub const DBI_AUTO_START: u32 = 0x06;
/// `dbiStartMinimized` (`0x07`) settings block ID.
pub const DBI_START_MINIMIZED: u32 = 0x07;
/// `dbiSeenTrayTooltip` (`0x0A`) settings block ID.
pub const DBI_SEEN_TRAY_TOOLTIP: u32 = 0x0A;
/// `dbiAutoUpdate` (`0x0C`) settings block ID.
pub const DBI_AUTO_UPDATE: u32 = 0x0C;
/// `dbiLastUpdateCheck` (`0x0D`) settings block ID.
pub const DBI_LAST_UPDATE_CHECK: u32 = 0x0D;
/// `dbiSendToMenu` (`0x1D`) settings block ID.
pub const DBI_SEND_TO_MENU: u32 = 0x1D;
/// `dbiDialogLastPath` (`0x23`) settings block ID.
pub const DBI_DIALOG_LAST_PATH: u32 = 0x23;
/// `dbiMtpAuthorization` (`0x4B`) encrypted account authorization block ID.
pub const DBI_MTP_AUTHORIZATION: u32 = 0x4B;
/// `dbiLangPackKey` (`0x4E`) settings block ID.
pub const DBI_LANG_PACK_KEY: u32 = 0x4E;
/// `dbiThemeKey` (`0x54`) settings block ID.
pub const DBI_THEME_KEY: u32 = 0x54;
/// `dbiTileBackground` (`0x55`) settings block ID.
pub const DBI_TILE_BACKGROUND: u32 = 0x55;
/// `dbiPowerSaving` (`0x57`) settings block ID.
pub const DBI_POWER_SAVING: u32 = 0x57;
/// `dbiScalePercent` (`0x58`) settings block ID.
pub const DBI_SCALE_PERCENT: u32 = 0x58;
/// `dbiLanguagesKey` (`0x5A`) settings block ID.
pub const DBI_LANGUAGES_KEY: u32 = 0x5A;
/// `dbiApplicationSettings` (`0x5E`) settings block ID.
pub const DBI_APPLICATION_SETTINGS: u32 = 0x5E;
/// `dbiFallbackProductionConfig` (`0x60`) settings block ID.
pub const DBI_FALLBACK_PRODUCTION_CONFIG: u32 = 0x60;
/// `dbiBackgroundKey` (`0x61`) settings block ID.
pub const DBI_BACKGROUND_KEY: u32 = 0x61;

const MAX_QBYTEARRAY_BYTES: usize = 32 * 1024 * 1024;
const MAX_TDF_FILE_BYTES: usize = 64 * 1024 * 1024;
static TDF_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Big-endian Qt5 `QDataStream::Qt_5_1` reader.
#[derive(Debug, Clone, Copy)]
pub struct QDataReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> QDataReader<'a> {
    /// Wraps `bytes` at offset `0`.
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    /// Returns `true` when all input bytes have been consumed.
    pub const fn is_at_end(&self) -> bool {
        self.offset >= self.bytes.len()
    }

    /// Returns remaining unread bytes.
    pub const fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    /// Reads a big-endian `i32`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] if fewer than 4 bytes remain.
    pub fn read_i32(&mut self) -> Result<i32, StorageError> {
        Ok(i32::from_be_bytes(self.read_fixed::<4>()?))
    }

    /// Reads a big-endian `u32`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] if fewer than 4 bytes remain.
    pub fn read_u32(&mut self) -> Result<u32, StorageError> {
        Ok(u32::from_be_bytes(self.read_fixed::<4>()?))
    }

    /// Reads a big-endian `u64`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] if fewer than 8 bytes remain.
    pub fn read_u64(&mut self) -> Result<u64, StorageError> {
        Ok(u64::from_be_bytes(self.read_fixed::<8>()?))
    }

    /// Reads `N` raw unprefixed bytes.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] if fewer than `N` bytes remain.
    pub fn read_fixed<const N: usize>(&mut self) -> Result<[u8; N], StorageError> {
        let end = self.offset.checked_add(N).ok_or(StorageError::Codec {
            reason: "QDataStream offset overflow",
        })?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(StorageError::Codec {
                reason: "unexpected EOF in QDataStream",
            })?;
        self.offset = end;
        let mut out = [0_u8; N];
        out.copy_from_slice(slice);
        Ok(out)
    }

    /// Reads a Qt `QByteArray` (`u32 BE` length, `0xFFFF_FFFF` -> empty `Vec`).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] on EOF or [`StorageError::Oversized`] beyond `32 MiB`.
    pub fn read_bytes(&mut self) -> Result<Vec<u8>, StorageError> {
        let len_u32 = self.read_u32()?;
        if len_u32 == u32::MAX {
            return Ok(Vec::new());
        }
        let len = usize::try_from(len_u32).unwrap_or(usize::MAX);
        if len > MAX_QBYTEARRAY_BYTES {
            return Err(StorageError::Oversized {
                field: "qbytearray",
                actual: u64::from(len_u32),
                limit: u64::try_from(MAX_QBYTEARRAY_BYTES).unwrap_or(u64::MAX),
            });
        }
        let end = self.offset.checked_add(len).ok_or(StorageError::Codec {
            reason: "QByteArray offset overflow",
        })?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(StorageError::Codec {
                reason: "truncated QByteArray in QDataStream",
            })?;
        self.offset = end;
        Ok(slice.to_vec())
    }

    /// Reads a Qt `QString` (`u32 BE` UTF-16BE byte length, `0xFFFF_FFFF` -> empty).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] on odd byte length or invalid UTF-16.
    pub fn read_qstring(&mut self) -> Result<String, StorageError> {
        let raw = self.read_bytes()?;
        if raw.is_empty() {
            return Ok(String::new());
        }
        if raw.len() % 2 != 0 {
            return Err(StorageError::Codec {
                reason: "odd UTF-16 byte length in QString",
            });
        }
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|p| u16::from_be_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16(&units).map_err(|_| StorageError::Codec {
            reason: "invalid UTF-16 sequence in QString",
        })
    }
}

/// Big-endian Qt5 `QDataStream::Qt_5_1` writer.
#[derive(Debug, Clone, Default)]
pub struct QDataWriter {
    bytes: Vec<u8>,
}

impl QDataWriter {
    /// Creates an empty writer buffer.
    pub const fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    /// Appends a big-endian `i32`.
    pub fn write_i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    /// Appends a big-endian `u32`.
    pub fn write_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    /// Appends a big-endian `u64`.
    pub fn write_u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    /// Appends unprefixed raw bytes.
    pub fn write_raw(&mut self, raw: &[u8]) {
        self.bytes.extend_from_slice(raw);
    }

    /// Appends a Qt `QByteArray` (`None` -> `0xFFFF_FFFF` null marker).
    pub fn write_bytes(&mut self, data: Option<&[u8]>) {
        let Some(slice) = data else {
            self.write_u32(u32::MAX);
            return;
        };
        let len = u32::try_from(slice.len()).unwrap_or(u32::MAX - 1);
        self.write_u32(len);
        let bounded = usize::try_from(len).unwrap_or(slice.len());
        self.bytes.extend_from_slice(&slice[..bounded]);
    }

    /// Appends a Qt `QString` (`UTF-16BE`).
    pub fn write_qstring(&mut self, text: &str) {
        if text.is_empty() {
            self.write_u32(0);
            return;
        }
        let encoded_len = text.encode_utf16().count().saturating_mul(2);
        self.write_u32(u32::try_from(encoded_len).unwrap_or(u32::MAX - 1));
        for unit in text.encode_utf16() {
            self.bytes.extend_from_slice(&unit.to_be_bytes());
        }
    }

    /// Consumes the writer and returns the encoded buffer.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Wraps the writer buffer in `Zeroizing` before encoding secrets.
    pub fn into_zeroizing_bytes(self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(self.bytes)
    }
}

fn compute_tdf_md5(version: i32, data_len_i32: i32, stream_bytes: &[u8]) -> [u8; 16] {
    let mut md5 = Md5::new();
    md5.update(stream_bytes);
    md5.update(data_len_i32.to_le_bytes());
    md5.update(version.to_le_bytes());
    md5.update(TDF_MAGIC);
    md5.finalize().into()
}

/// Validates and extracts `(app_version, stream_bytes)` from raw `TDF$` file contents.
///
/// # Errors
///
/// Returns [`StorageError::Codec`] on bad magic, size limits, or MD5 checksum mismatch.
pub fn parse_tdf_bytes(raw: &[u8]) -> Result<(i32, Vec<u8>), StorageError> {
    if raw.len() < 4 + 4 + 16 || raw.len() > MAX_TDF_FILE_BYTES {
        return Err(StorageError::Codec {
            reason: "invalid TDF$ file size",
        });
    }
    if raw[..4] != TDF_MAGIC {
        return Err(StorageError::Codec {
            reason: "bad TDF$ magic header",
        });
    }
    let version = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    if version < 0 {
        return Err(StorageError::Codec {
            reason: "negative TDF$ version",
        });
    }

    let data_end = raw.len() - 16;
    let data = &raw[8..data_end];
    let data_len_i32 = i32::try_from(data.len()).map_err(|_| StorageError::Oversized {
        field: "tdf_stream",
        actual: u64::try_from(data.len()).unwrap_or(u64::MAX),
        limit: u64::try_from(i32::MAX).unwrap_or(u64::MAX),
    })?;
    if compute_tdf_md5(version, data_len_i32, data).as_slice() != &raw[data_end..] {
        return Err(StorageError::Codec {
            reason: "TDF$ checksum verification failed",
        });
    }
    Ok((version, data.to_vec()))
}

/// Builds a complete `TDF$` container (`"TDF$"` + `version LE` + `stream_bytes` + trailing MD5).
///
/// # Errors
///
/// Returns [`StorageError::Oversized`] if `stream_bytes.len()` exceeds `i32::MAX` or `64 MiB`.
pub fn build_tdf_bytes(version: i32, stream_bytes: &[u8]) -> Result<Vec<u8>, StorageError> {
    if stream_bytes.len() > MAX_TDF_FILE_BYTES {
        return Err(StorageError::Oversized {
            field: "tdf_stream",
            actual: u64::try_from(stream_bytes.len()).unwrap_or(u64::MAX),
            limit: u64::try_from(MAX_TDF_FILE_BYTES).unwrap_or(u64::MAX),
        });
    }
    let data_len_i32 = i32::try_from(stream_bytes.len()).map_err(|_| StorageError::Oversized {
        field: "tdf_stream",
        actual: u64::try_from(stream_bytes.len()).unwrap_or(u64::MAX),
        limit: u64::try_from(i32::MAX).unwrap_or(u64::MAX),
    })?;
    let digest = compute_tdf_md5(version, data_len_i32, stream_bytes);
    let mut out = Vec::with_capacity(8 + stream_bytes.len() + 16);
    out.extend_from_slice(&TDF_MAGIC);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(stream_bytes);
    out.extend_from_slice(&digest);
    Ok(out)
}

/// Reads and verifies `<base_dir>/<name>s` (with legacy `<name>0`/`<name>1` fallback).
///
/// # Errors
///
/// Returns [`StorageError::Io`] on filesystem errors or [`StorageError::Codec`] if all
/// candidate files fail `TDF$` verification.
pub fn read_tdf_file(base_dir: &Path, name: &str) -> Result<Option<(i32, Vec<u8>)>, StorageError> {
    let modern = base_dir.join(format!("{name}s"));
    if modern.exists() {
        let bytes = fs::read(&modern).map_err(|e| StorageError::io("read TDF$ file", e))?;
        return parse_tdf_bytes(&bytes).map(Some);
    }

    let cand0 = base_dir.join(format!("{name}0"));
    let cand1 = base_dir.join(format!("{name}1"));
    let ordered = order_legacy_candidates(&cand0, &cand1);
    if ordered.is_empty() {
        return Ok(None);
    }
    let mut last_err = None;
    for candidate in ordered {
        match fs::read(&candidate) {
            Ok(bytes) => match parse_tdf_bytes(&bytes) {
                Ok(parsed) => return Ok(Some(parsed)),
                Err(err) => last_err = Some(err),
            },
            Err(err) => last_err = Some(StorageError::io("read legacy TDF$ file", err)),
        }
    }
    Err(last_err.unwrap_or(StorageError::Codec {
        reason: "no valid legacy TDF$ candidate",
    }))
}

/// Atomically writes `<base_dir>/<name>s` in genuine `TDF$` format via temp-file + `sync_all` + rename.
///
/// # Errors
///
/// Returns [`StorageError`] on serialization or filesystem failure.
pub fn write_tdf_file_atomic(
    base_dir: &Path,
    name: &str,
    version: i32,
    stream_bytes: &[u8],
) -> Result<(), StorageError> {
    let encoded = build_tdf_bytes(version, stream_bytes)?;
    let target = base_dir.join(format!("{name}s"));
    let seq = TDF_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = base_dir.join(format!(".{name}s.tmp.{}.{seq}", std::process::id()));
    atomic_write_bytes(&temp, &target, &encoded)
}

fn order_legacy_candidates(cand0: &Path, cand1: &Path) -> Vec<PathBuf> {
    match (cand0.exists(), cand1.exists()) {
        (false, false) => Vec::new(),
        (true, false) => vec![cand0.to_path_buf()],
        (false, true) => vec![cand1.to_path_buf()],
        (true, true) => {
            let m0 = fs::metadata(cand0)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let m1 = fs::metadata(cand1)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if m0 >= m1 {
                vec![cand0.to_path_buf(), cand1.to_path_buf()]
            } else {
                vec![cand1.to_path_buf(), cand0.to_path_buf()]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qdatastream_and_tdf_roundtrip_and_tamper_detection() {
        let mut w = QDataWriter::new();
        w.write_i32(-42);
        w.write_u32(0x1234_5678);
        w.write_u64(0xDEAD_BEEF_CAFE_BABE);
        w.write_bytes(None);
        w.write_bytes(Some(b"hello-tdata"));
        w.write_qstring("Привет 🚀");

        let stream = w.into_bytes();
        let mut tdf = build_tdf_bytes(TDF_APP_VERSION, &stream).expect("build tdf");
        assert_eq!(&tdf[..4], b"TDF$", "TDF$ magic");

        let (ver, decoded_stream) = parse_tdf_bytes(&tdf).expect("parse tdf");
        assert_eq!(ver, TDF_APP_VERSION, "TDF version");
        assert_eq!(decoded_stream, stream, "stream bytes");

        let mut r = QDataReader::new(&decoded_stream);
        assert_eq!(r.read_i32().expect("i32"), -42);
        assert_eq!(r.read_u32().expect("u32"), 0x1234_5678);
        assert_eq!(r.read_u64().expect("u64"), 0xDEAD_BEEF_CAFE_BABE);
        assert_eq!(r.read_bytes().expect("null bytes"), Vec::<u8>::new());
        assert_eq!(r.read_bytes().expect("data bytes"), b"hello-tdata");
        assert_eq!(r.read_qstring().expect("qstring"), "Привет 🚀");
        assert!(r.is_at_end(), "all stream bytes consumed");

        let last = tdf.len() - 1;
        tdf[last] ^= 0x01;
        assert!(parse_tdf_bytes(&tdf).is_err(), "tampered TDF$ must fail");
    }
}
