//! Telegram Desktop `tdata/key_datas` and `<file_part>s` (`dbiMtpAuthorization`) codecs.

use std::path::Path;

use bytes::Bytes;
use luxurygram_domain::{DcId, SessionBlob, SessionKeyId};
use zeroize::Zeroizing;

use crate::error::StorageError;
use crate::tdata_crypto::{
    TDATA_KEY_LEN, TDATA_SALT_LEN, create_legacy_local_key, create_local_key, decrypt_local,
    prepare_encrypted, random_bytes_32,
};
use crate::tdata_format::{
    DBI_MTP_AUTHORIZATION, K_KEY_DATA_FORMAT_VERSION, K_KEY_DATA_MAGIC, K_WIDE_IDS_TAG,
    QDataReader, QDataWriter, TDF_APP_VERSION, read_tdf_file, write_tdf_file_atomic,
};

pub(crate) const KEY_DATA_TDF_NAME: &str = "key_data";
pub(crate) const MAX_ACCOUNT_SLOTS: usize = 16;
const SESSION_STATE_MAGIC: [u8; 4] = *b"LGSS";
const SESSION_STATE_VERSION: u8 = 1;

/// Decoded `dbiMtpAuthorization` payload containing Telegram account keys.
#[derive(Clone, PartialEq, Eq)]
pub struct MtpAuthorizationBlob {
    /// Telegram user ID (`0` before sign-in completes).
    pub user_id: u64,
    /// Primary datacenter ID (`1..=5`, `203`).
    pub main_dc_id: i32,
    /// Active `(dc_id, 256-byte auth_key)` pairs.
    pub keys: Vec<(i32, [u8; TDATA_KEY_LEN])>,
    /// Legacy keys queued for destruction (`keysToDestroy`).
    pub keys_to_destroy: Vec<(i32, [u8; TDATA_KEY_LEN])>,
}

impl core::fmt::Debug for MtpAuthorizationBlob {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let key_dcs: Vec<i32> = self.keys.iter().map(|(dc, _)| *dc).collect();
        f.debug_struct("MtpAuthorizationBlob")
            .field("user_id", &self.user_id)
            .field("main_dc_id", &self.main_dc_id)
            .field("key_dcs", &key_dcs)
            .field("destroy_count", &self.keys_to_destroy.len())
            .finish()
    }
}

impl MtpAuthorizationBlob {
    /// Encodes the authorization blob matching `Account::serializeMtpAuthorization`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = QDataWriter::new();
        w.write_u64(K_WIDE_IDS_TAG);
        w.write_u64(self.user_id);
        w.write_i32(self.main_dc_id);
        write_dc_keys(&mut w, &self.keys);
        write_dc_keys(&mut w, &self.keys_to_destroy);
        w.into_bytes()
    }

    /// Decodes an authorization blob matching `Account::setMtpAuthorization`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Codec`] if required headers or key bytes are truncated.
    pub fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let mut r = QDataReader::new(bytes);
        let legacy_user = r.read_i32()?;
        let legacy_dc = r.read_i32()?;
        let combined_tag = (u64::from(u32::from_be_bytes(legacy_user.to_be_bytes())) << 32)
            | u64::from(u32::from_be_bytes(legacy_dc.to_be_bytes()));

        let (user_id, main_dc_id) = if combined_tag == K_WIDE_IDS_TAG {
            (r.read_u64()?, r.read_i32()?)
        } else {
            let uid = u64::try_from(legacy_user).map_err(|_| StorageError::Codec {
                reason: "negative legacy user id in dbiMtpAuthorization",
            })?;
            (uid, legacy_dc)
        };

        let keys = read_dc_keys(&mut r)?;
        let keys_to_destroy = read_dc_keys(&mut r)?;
        Ok(Self {
            user_id,
            main_dc_id,
            keys,
            keys_to_destroy,
        })
    }
}

fn write_dc_keys(w: &mut QDataWriter, keys: &[(i32, [u8; TDATA_KEY_LEN])]) {
    let count = i32::try_from(keys.len()).unwrap_or(i32::MAX);
    w.write_i32(count);
    for (dc_id, key_bytes) in keys.iter().take(usize::try_from(count).unwrap_or(0)) {
        w.write_i32(*dc_id);
        w.write_raw(key_bytes);
    }
}

fn read_dc_keys(r: &mut QDataReader<'_>) -> Result<Vec<(i32, [u8; TDATA_KEY_LEN])>, StorageError> {
    let count = r.read_i32()?;
    let count_usize = usize::try_from(count).map_err(|_| StorageError::Codec {
        reason: "negative DC key count in dbiMtpAuthorization",
    })?;
    if count_usize > 256 {
        return Err(StorageError::Oversized {
            field: "dbiMtpAuthorization.keys",
            actual: u64::try_from(count_usize).unwrap_or(u64::MAX),
            limit: 256,
        });
    }
    let mut keys = Vec::with_capacity(count_usize);
    for _ in 0..count_usize {
        let dc_id = r.read_i32()?;
        keys.push((dc_id, r.read_fixed::<TDATA_KEY_LEN>()?));
    }
    Ok(keys)
}

pub(crate) struct UnlockedKeyState {
    pub(crate) open_salt: [u8; TDATA_SALT_LEN],
    pub(crate) local_key: Zeroizing<[u8; TDATA_KEY_LEN]>,
    pub(crate) slots: Vec<i32>,
    pub(crate) active_slot: i32,
}

pub(crate) fn new_unlocked_key_state() -> UnlockedKeyState {
    UnlockedKeyState {
        open_salt: random_bytes_32(),
        local_key: random_local_key(),
        slots: Vec::new(),
        active_slot: 0,
    }
}

fn random_local_key() -> Zeroizing<[u8; TDATA_KEY_LEN]> {
    let mut key = Zeroizing::new([0_u8; TDATA_KEY_LEN]);
    for chunk in key.chunks_exact_mut(TDATA_SALT_LEN) {
        chunk.copy_from_slice(&random_bytes_32());
    }
    key
}

pub(crate) fn read_existing_key_data(
    tdata_dir: &Path,
    passcode: &[u8],
) -> Result<Option<UnlockedKeyState>, StorageError> {
    let Some((_version, stream_bytes)) = read_tdf_file(tdata_dir, KEY_DATA_TDF_NAME)? else {
        return Ok(None);
    };

    let mut r = QDataReader::new(&stream_bytes);
    let open_salt: [u8; TDATA_SALT_LEN] =
        r.read_bytes()?
            .try_into()
            .map_err(|_| StorageError::Codec {
                reason: "invalid openSalt length in key_datas",
            })?;
    let open_key_encrypted = r.read_bytes()?;
    let info_encrypted = r.read_bytes()?;

    let strong_pass_key = create_local_key(passcode, &open_salt);
    let local_key_vec = decrypt_local(&open_key_encrypted, &strong_pass_key)
        .or_else(|_| {
            let legacy_pass_key = create_legacy_local_key(passcode, &open_salt);
            decrypt_local(&open_key_encrypted, &legacy_pass_key)
        })
        .map_err(|_| StorageError::Crypto {
            reason: "tdata local passcode mismatch or corrupt key_datas",
        })?;
    let local_key = Zeroizing::new(local_key_vec.try_into().map_err(|_| StorageError::Codec {
        reason: "invalid localKey byte length in key_datas",
    })?);

    let info_plain = decrypt_local(&info_encrypted, &local_key)?;
    let (slots, active_slot) = decode_key_data_info(&info_plain)?;
    Ok(Some(UnlockedKeyState {
        open_salt,
        local_key,
        slots,
        active_slot,
    }))
}

fn decode_key_data_info(bytes: &[u8]) -> Result<(Vec<i32>, i32), StorageError> {
    let mut r = QDataReader::new(bytes);
    let count = usize::try_from(r.read_i32()?).map_err(|_| StorageError::Codec {
        reason: "negative account count in key_datas info",
    })?;
    if count > MAX_ACCOUNT_SLOTS {
        return Err(StorageError::Oversized {
            field: "key_datas.accounts",
            actual: u64::try_from(count).unwrap_or(u64::MAX),
            limit: u64::try_from(MAX_ACCOUNT_SLOTS).unwrap_or(u64::MAX),
        });
    }
    let mut slots = Vec::with_capacity(count);
    for _ in 0..count {
        slots.push(r.read_i32()?);
    }
    let active_slot = if r.is_at_end() {
        slots.first().copied().unwrap_or(0)
    } else {
        r.read_i32()?
    };
    Ok((slots, active_slot))
}

pub(crate) fn write_key_data(
    tdata_dir: &Path,
    passcode: &[u8],
    state: &UnlockedKeyState,
) -> Result<(), StorageError> {
    let pass_key = create_local_key(passcode, &state.open_salt);
    let open_key_encrypted = prepare_encrypted(state.local_key.as_slice(), &pass_key)?;

    let mut info = QDataWriter::new();
    info.write_i32(i32::try_from(state.slots.len()).unwrap_or(i32::MAX));
    for &idx in &state.slots {
        info.write_i32(idx);
    }
    info.write_i32(state.active_slot);
    let info_encrypted = prepare_encrypted(&info.into_bytes(), &state.local_key)?;

    let mut trailer = QDataWriter::new();
    trailer.write_u32(K_KEY_DATA_MAGIC);
    trailer.write_u32(K_KEY_DATA_FORMAT_VERSION);
    trailer.write_u32(1);
    trailer.write_u32(0);

    let mut outer = QDataWriter::new();
    outer.write_bytes(Some(&state.open_salt));
    outer.write_bytes(Some(&open_key_encrypted));
    outer.write_bytes(Some(&info_encrypted));
    outer.write_bytes(Some(&trailer.into_bytes()));

    write_tdf_file_atomic(
        tdata_dir,
        KEY_DATA_TDF_NAME,
        TDF_APP_VERSION,
        &outer.into_bytes(),
    )
}

pub(crate) fn read_mtp_authorization_slot(
    tdata_dir: &Path,
    file_part: &str,
    local_key: &[u8; TDATA_KEY_LEN],
) -> Result<Option<MtpAuthorizationBlob>, StorageError> {
    let Some((_version, outer_bytes)) = read_tdf_file(tdata_dir, file_part)? else {
        return Ok(None);
    };
    let mut outer = QDataReader::new(&outer_bytes);
    let inner_bytes = decrypt_local(&outer.read_bytes()?, local_key)?;

    let mut inner = QDataReader::new(&inner_bytes);
    if !inner.is_at_end() && inner.read_u32()? == DBI_MTP_AUTHORIZATION {
        let serialized = inner.read_bytes()?;
        return MtpAuthorizationBlob::decode(&serialized).map(Some);
    }
    Ok(None)
}

pub(crate) fn write_mtp_authorization_slot(
    tdata_dir: &Path,
    file_part: &str,
    local_key: &[u8; TDATA_KEY_LEN],
    auth: &MtpAuthorizationBlob,
) -> Result<(), StorageError> {
    let mut inner = QDataWriter::new();
    inner.write_u32(DBI_MTP_AUTHORIZATION);
    inner.write_bytes(Some(&auth.encode()));
    let encrypted = prepare_encrypted(&inner.into_zeroizing_bytes(), local_key)?;

    let mut outer = QDataWriter::new();
    outer.write_bytes(Some(&encrypted));
    write_tdf_file_atomic(tdata_dir, file_part, TDF_APP_VERSION, &outer.into_bytes())
}

pub(crate) fn encode_session_state(blob: &SessionBlob) -> Vec<u8> {
    let key_bytes = blob.key_id.as_str().as_bytes();
    let key_len = u32::try_from(key_bytes.len()).unwrap_or(0);
    let mut out = Vec::with_capacity(4 + 1 + 4 + key_bytes.len() + 2 + blob.payload.len());
    out.extend_from_slice(&SESSION_STATE_MAGIC);
    out.push(SESSION_STATE_VERSION);
    out.extend_from_slice(&key_len.to_be_bytes());
    out.extend_from_slice(key_bytes);
    out.extend_from_slice(&blob.home_dc.get().to_le_bytes());
    out.extend_from_slice(&blob.payload);
    out
}

pub(crate) fn decode_session_state(plain: &[u8]) -> Result<SessionBlob, StorageError> {
    let Some(header) = plain.get(..9) else {
        return Err(StorageError::Codec {
            reason: "truncated tdata session_state header",
        });
    };
    if header[..4] != SESSION_STATE_MAGIC || header[4] != SESSION_STATE_VERSION {
        return Err(StorageError::Codec {
            reason: "invalid tdata session_state magic or version",
        });
    }
    let key_len = usize::try_from(u32::from_be_bytes([
        header[5], header[6], header[7], header[8],
    ]))
    .unwrap_or(usize::MAX);
    let key_end = 9_usize.checked_add(key_len).ok_or(StorageError::Codec {
        reason: "session_state key length overflow",
    })?;
    let dc_end = key_end.checked_add(2).ok_or(StorageError::Codec {
        reason: "session_state header overflow",
    })?;
    let key_slice = plain.get(9..key_end).ok_or(StorageError::Codec {
        reason: "truncated session_state key_id",
    })?;
    let dc_slice = plain.get(key_end..dc_end).ok_or(StorageError::Codec {
        reason: "truncated session_state home_dc",
    })?;
    let key_str = core::str::from_utf8(key_slice).map_err(|_| StorageError::Codec {
        reason: "non-utf8 key_id in session_state",
    })?;
    let key_id = SessionKeyId::try_new(key_str)?;
    let home_dc = DcId::try_new(u16::from_le_bytes([dc_slice[0], dc_slice[1]]))?;
    let payload = Bytes::copy_from_slice(plain.get(dc_end..).unwrap_or_default());
    Ok(SessionBlob {
        key_id,
        home_dc,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtp_authorization_wide_and_legacy_roundtrip() {
        let auth = MtpAuthorizationBlob {
            user_id: 9_876_543_210,
            main_dc_id: 2,
            keys: vec![(2, [0xAB_u8; TDATA_KEY_LEN]), (4, [0xCD_u8; TDATA_KEY_LEN])],
            keys_to_destroy: vec![(1, [0x11_u8; TDATA_KEY_LEN])],
        };
        assert_eq!(
            MtpAuthorizationBlob::decode(&auth.encode()).expect("decode wide"),
            auth
        );

        let mut legacy = QDataWriter::new();
        legacy.write_i32(123_456);
        legacy.write_i32(5);
        legacy.write_i32(1);
        legacy.write_i32(5);
        legacy.write_raw(&[0x77_u8; TDATA_KEY_LEN]);
        legacy.write_i32(0);
        let decoded = MtpAuthorizationBlob::decode(&legacy.into_bytes()).expect("decode legacy");
        assert_eq!(decoded.user_id, 123_456);
        assert_eq!(decoded.main_dc_id, 5);
        assert_eq!(decoded.keys.len(), 1);
    }
}
