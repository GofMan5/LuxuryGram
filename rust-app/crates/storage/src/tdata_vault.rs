//! Pure-Rust `Telegram Desktop` (`tdesktop`) `tdata` multi-account session vault.
//!
//! Manages genuine `tdata/key_datas`, `tdata/<file_part>s` (`dbiMtpAuthorization`),
//! and encrypted `tdata/<file_part>/session_state.dat` without any plaintext `vault.key`
//! or C `libsql` dependency.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use grammers_session::SessionData;
use grammers_session::types::{DcOption, PeerId, PeerInfo, UpdatesState};
use luxurygram_domain::{
    BoxFuture, DcId, DomainError, SessionBlob, SessionKeyId, SessionVaultPort,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::error::StorageError;
use crate::settings_store::atomic_write_bytes;
use crate::tdata_crypto::{compute_data_name_key, decrypt_local, prepare_encrypted, to_file_part};
use crate::tdata_keydata::{
    MAX_ACCOUNT_SLOTS, MtpAuthorizationBlob, UnlockedKeyState, decode_session_state,
    encode_session_state, new_unlocked_key_state, read_existing_key_data,
    read_mtp_authorization_slot, write_key_data, write_mtp_authorization_slot,
};

const SESSION_STATE_FILE: &str = "session_state.dat";
static VAULT_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SerializableSessionSnapshot {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<(PeerId, PeerInfo)>,
    updates_state: UpdatesState,
}

impl SerializableSessionSnapshot {
    fn from_session_data(data: &SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data
                .peer_infos
                .iter()
                .map(|(&id, info)| (id, info.clone()))
                .collect(),
            updates_state: data.updates_state.clone(),
        }
    }
}

/// Encrypted `Telegram Desktop`-compatible `tdata/` session vault implementing [`SessionVaultPort`].
pub struct TdesktopSessionVault {
    tdata_dir: PathBuf,
    passcode: Zeroizing<Vec<u8>>,
    state: Mutex<Option<UnlockedKeyState>>,
}

impl fmt::Debug for TdesktopSessionVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let locked = self.state.lock().is_none();
        f.debug_struct("TdesktopSessionVault")
            .field("tdata_dir", &self.tdata_dir)
            .field("has_passcode", &(!self.passcode.is_empty()))
            .field("key_material_uninitialized", &locked)
            .finish_non_exhaustive()
    }
}

impl TdesktopSessionVault {
    /// Opens a `tdata/` vault using an empty local passcode (standard `tdesktop` default).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if existing `key_datas` fails `TDF$` or passcode verification.
    pub fn open(tdata_dir: &Path) -> Result<Self, StorageError> {
        Self::open_with_passcode(tdata_dir, b"")
    }

    /// Opens a `tdata/` vault protected by `passcode`.
    ///
    /// When `key_datas` already exists on disk, its `openKeyEncrypted` and `infoEncrypted`
    /// blocks are unlocked immediately using `passcode`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Crypto`] when `passcode` is wrong or ciphertext is tampered,
    /// or [`StorageError::Codec`] / [`StorageError::Io`] on corrupted `key_datas`.
    pub fn open_with_passcode(tdata_dir: &Path, passcode: &[u8]) -> Result<Self, StorageError> {
        fs::create_dir_all(tdata_dir).map_err(|e| StorageError::io("create tdata dir", e))?;
        let unlocked = read_existing_key_data(tdata_dir, passcode)?;
        Ok(Self {
            tdata_dir: tdata_dir.to_path_buf(),
            passcode: Zeroizing::new(passcode.to_vec()),
            state: Mutex::new(unlocked),
        })
    }

    /// Returns the root `tdata` directory backing this vault.
    pub fn tdata_dir(&self) -> &Path {
        &self.tdata_dir
    }

    /// Computes Telegram Desktop's account data string (`"data"` for slot `0`, `"data#<N+1>"` otherwise).
    pub fn compose_data_string(base_name: &str, index: u32) -> String {
        if index == 0 {
            base_name.to_owned()
        } else {
            format!("{base_name}#{}", index.saturating_add(1))
        }
    }

    /// Computes the 16-character uppercase `ToFilePart(ComputeDataNameKey(...))` directory/file stem.
    pub fn compose_data_file_part(base_name: &str, index: u32) -> String {
        let name = Self::compose_data_string(base_name, index);
        to_file_part(compute_data_name_key(&name))
    }

    /// Synchronously loads all stored accounts from `key_datas`, `<file_part>s`, and `session_state.dat`.
    ///
    /// When a slot has `<file_part>s` without `session_state.dat` (bare C++ `tdata/` copy),
    /// a valid `grammers` `SerializableSessionSnapshot` JSON payload is synthesized from
    /// `dbiMtpAuthorization`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `TDF$` checksum failure, decryption failure, or corrupt payloads.
    pub fn load_sessions_sync(&self) -> Result<Vec<SessionBlob>, StorageError> {
        let mut guard = self.state.lock();
        if guard.is_none() {
            *guard = read_existing_key_data(&self.tdata_dir, &self.passcode)?;
        }
        let Some(state) = guard.as_ref() else {
            return Ok(Vec::new());
        };

        let mut out = Vec::with_capacity(state.slots.len());
        for &slot_idx in &state.slots {
            let Ok(idx_u32) = u32::try_from(slot_idx) else {
                continue;
            };
            let file_part = Self::compose_data_file_part("data", idx_u32);
            let state_path = self.tdata_dir.join(&file_part).join(SESSION_STATE_FILE);
            if state_path.exists() {
                let encrypted = fs::read(&state_path)
                    .map_err(|e| StorageError::io("read tdata session_state.dat", e))?;
                let mut plain = Zeroizing::new(decrypt_local(&encrypted, &state.local_key)?);
                let blob = decode_session_state(&plain)?;
                plain.zeroize();
                out.push(blob);
                continue;
            }
            if let Some(auth) =
                read_mtp_authorization_slot(&self.tdata_dir, &file_part, &state.local_key)?
            {
                out.push(synthesize_blob_from_mtp_auth(idx_u32, &auth)?);
            }
        }
        Ok(out)
    }

    /// Synchronously persists `blob` to `tdata/<file_part>s` (`dbiMtpAuthorization`),
    /// `tdata/<file_part>/session_state.dat`, and `tdata/key_datas`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on encryption, serialization, or atomic disk write failures.
    pub fn save_session_sync(&self, blob: &SessionBlob) -> Result<(), StorageError> {
        fs::create_dir_all(&self.tdata_dir).map_err(|e| StorageError::io("create tdata dir", e))?;
        let mut guard = self.state.lock();
        if guard.is_none() {
            *guard = Some(
                read_existing_key_data(&self.tdata_dir, &self.passcode)?
                    .unwrap_or_else(new_unlocked_key_state),
            );
        }
        let state = guard.as_mut().ok_or(StorageError::Crypto {
            reason: "tdata local key state unavailable",
        })?;

        let slot_idx = resolve_or_allocate_slot(&self.tdata_dir, state, &blob.key_id)?;
        let slot_u32 = u32::try_from(slot_idx).map_err(|_| StorageError::Codec {
            reason: "negative tdata account slot index",
        })?;
        let file_part = Self::compose_data_file_part("data", slot_u32);

        let mtp_auth = extract_mtp_authorization(blob);
        write_mtp_authorization_slot(&self.tdata_dir, &file_part, &state.local_key, &mtp_auth)?;

        let slot_dir = self.tdata_dir.join(&file_part);
        fs::create_dir_all(&slot_dir).map_err(|e| StorageError::io("create tdata slot dir", e))?;
        let envelope = Zeroizing::new(encode_session_state(blob));
        let encrypted_state = prepare_encrypted(&envelope, &state.local_key)?;
        let seq = VAULT_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let temp_name = format!(".{SESSION_STATE_FILE}.tmp.{}.{seq}", std::process::id());
        atomic_write_bytes(
            &slot_dir.join(temp_name),
            &slot_dir.join(SESSION_STATE_FILE),
            &encrypted_state,
        )?;

        if !state.slots.contains(&slot_idx) {
            if state.slots.len() >= MAX_ACCOUNT_SLOTS {
                return Err(StorageError::Oversized {
                    field: "tdata_account_slots",
                    actual: u64::try_from(state.slots.len() + 1).unwrap_or(u64::MAX),
                    limit: u64::try_from(MAX_ACCOUNT_SLOTS).unwrap_or(u64::MAX),
                });
            }
            state.slots.push(slot_idx);
            state.slots.sort_unstable();
        }
        state.active_slot = slot_idx;

        write_key_data(&self.tdata_dir, &self.passcode, state)
    }

    /// Synchronously deletes all `tdata` files for `key_id` and updates `key_datas`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `I/O` or `key_datas` rewrite failures.
    pub fn destroy_session_sync(&self, key_id: &SessionKeyId) -> Result<(), StorageError> {
        let mut guard = self.state.lock();
        if guard.is_none() {
            *guard = read_existing_key_data(&self.tdata_dir, &self.passcode)?;
        }
        let Some(state) = guard.as_mut() else {
            return Ok(());
        };
        let Some(slot_idx) = find_existing_slot(&self.tdata_dir, state, key_id) else {
            return Ok(());
        };
        if let Ok(slot_u32) = u32::try_from(slot_idx) {
            let file_part = Self::compose_data_file_part("data", slot_u32);
            for suffix in ["s", "0", "1"] {
                let map_path = self.tdata_dir.join(format!("{file_part}{suffix}"));
                if map_path.exists() {
                    fs::remove_file(&map_path)
                        .map_err(|e| StorageError::io("remove tdata map file", e))?;
                }
            }
            let slot_dir = self.tdata_dir.join(&file_part);
            if slot_dir.exists() {
                fs::remove_dir_all(&slot_dir)
                    .map_err(|e| StorageError::io("remove tdata slot directory", e))?;
            }
        }

        state.slots.retain(|&idx| idx != slot_idx);
        if state.active_slot == slot_idx {
            state.active_slot = state.slots.first().copied().unwrap_or(0);
        }
        write_key_data(&self.tdata_dir, &self.passcode, state)
    }
}

impl SessionVaultPort for TdesktopSessionVault {
    fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>> {
        Box::pin(async move {
            self.load_sessions_sync()
                .map_err(StorageError::into_domain_error)
        })
    }

    fn save_session(&self, blob: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            self.save_session_sync(&blob)
                .map_err(StorageError::into_domain_error)
        })
    }

    fn destroy_session(&self, key_id: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>> {
        let key_id = key_id.clone();
        Box::pin(async move {
            self.destroy_session_sync(&key_id)
                .map_err(StorageError::into_domain_error)
        })
    }
}

fn find_existing_slot(
    tdata_dir: &Path,
    state: &UnlockedKeyState,
    key_id: &SessionKeyId,
) -> Option<i32> {
    for &slot_idx in &state.slots {
        let Ok(idx_u32) = u32::try_from(slot_idx) else {
            continue;
        };
        let file_part = TdesktopSessionVault::compose_data_file_part("data", idx_u32);
        let state_path = tdata_dir.join(&file_part).join(SESSION_STATE_FILE);
        if let Ok(encrypted) = fs::read(&state_path)
            && let Ok(plain) = decrypt_local(&encrypted, &state.local_key)
            && let Ok(blob) = decode_session_state(&plain)
            && &blob.key_id == key_id
        {
            return Some(slot_idx);
        }
    }
    (key_id.as_str() == "data" && state.slots.contains(&0)).then_some(0)
}

fn resolve_or_allocate_slot(
    tdata_dir: &Path,
    state: &UnlockedKeyState,
    key_id: &SessionKeyId,
) -> Result<i32, StorageError> {
    if let Some(existing) = find_existing_slot(tdata_dir, state, key_id) {
        return Ok(existing);
    }
    if key_id.as_str() == "data" && !state.slots.contains(&0) {
        return Ok(0);
    }
    for candidate in 0..i32::try_from(MAX_ACCOUNT_SLOTS).unwrap_or(16) {
        if !state.slots.contains(&candidate) {
            return Ok(candidate);
        }
    }
    Err(StorageError::Oversized {
        field: "tdata_account_slots",
        actual: u64::try_from(state.slots.len() + 1).unwrap_or(u64::MAX),
        limit: u64::try_from(MAX_ACCOUNT_SLOTS).unwrap_or(u64::MAX),
    })
}

fn extract_mtp_authorization(blob: &SessionBlob) -> MtpAuthorizationBlob {
    let mut main_dc_id = i32::from(blob.home_dc.get());
    let mut user_id = 0_u64;
    let mut keys = Vec::new();

    if let Ok(snap) = serde_json::from_slice::<SerializableSessionSnapshot>(&blob.payload) {
        if snap.home_dc > 0 {
            main_dc_id = snap.home_dc;
        }
        for (_, info) in &snap.peer_infos {
            if let PeerInfo::User {
                id,
                is_self: Some(true),
                ..
            } = info
                && let Ok(uid) = u64::try_from(*id)
            {
                user_id = uid;
                break;
            }
        }
        let mut dedup = BTreeMap::new();
        for dc in snap.dc_options {
            if let Some(auth_key) = dc.auth_key {
                dedup.insert(dc.id, auth_key);
            }
        }
        keys = dedup.into_iter().collect();
    }

    MtpAuthorizationBlob {
        user_id,
        main_dc_id,
        keys,
        keys_to_destroy: Vec::new(),
    }
}

fn synthesize_blob_from_mtp_auth(
    slot_idx: u32,
    auth: &MtpAuthorizationBlob,
) -> Result<SessionBlob, StorageError> {
    let mut data = SessionData::default();
    if auth.main_dc_id > 0 {
        data.home_dc = auth.main_dc_id;
    }
    for &(dc_id, auth_key) in &auth.keys {
        if let Some(existing) = data.dc_options.get_mut(&dc_id) {
            existing.auth_key = Some(auth_key);
        } else {
            data.dc_options.insert(
                dc_id,
                DcOption {
                    id: dc_id,
                    ipv4: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 443),
                    ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
                    auth_key: Some(auth_key),
                },
            );
        }
    }
    if auth.user_id > 0
        && let Ok(uid_i64) = i64::try_from(auth.user_id)
        && let Some(peer_id) = PeerId::user(uid_i64)
    {
        data.peer_infos.insert(
            peer_id,
            PeerInfo::User {
                id: uid_i64,
                auth: None,
                bot: None,
                is_self: Some(true),
            },
        );
    }

    let snap = SerializableSessionSnapshot::from_session_data(&data);
    let payload = Bytes::from(serde_json::to_vec(&snap).map_err(|_| StorageError::Codec {
        reason: "failed to synthesize session JSON from dbiMtpAuthorization",
    })?);
    let home_dc_u16 = u16::try_from(data.home_dc).unwrap_or(2);
    let home_dc = DcId::try_new(home_dc_u16).or_else(|_| DcId::try_new(2))?;
    let key_id = if slot_idx == 0 {
        SessionKeyId::default_profile()
    } else {
        SessionKeyId::try_new(&format!("data_{}", slot_idx.saturating_add(1)))?
    };

    Ok(SessionBlob {
        key_id,
        home_dc,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!(
            "luxurygram_tdata_vault_{label}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn data_name_matches_tdesktop_file_parts() {
        assert_eq!(TdesktopSessionVault::compose_data_string("data", 0), "data");
        assert_eq!(
            TdesktopSessionVault::compose_data_file_part("data", 0),
            "D877F783D5D3EF8C"
        );
        assert_eq!(
            TdesktopSessionVault::compose_data_string("data", 1),
            "data#2"
        );
    }

    #[test]
    fn wrong_passcode_rejected_on_open() {
        let dir = temp_dir("wrong_pass");
        let vault = TdesktopSessionVault::open_with_passcode(&dir, b"secret-123").expect("open");
        vault
            .save_session_sync(&SessionBlob {
                key_id: SessionKeyId::default_profile(),
                home_dc: DcId::try_new(2).expect("dc2"),
                payload: Bytes::from_static(b"raw-blob"),
            })
            .expect("save");
        drop(vault);

        assert!(
            TdesktopSessionVault::open_with_passcode(&dir, b"wrong-pass").is_err(),
            "wrong passcode must be rejected"
        );
        let reopened =
            TdesktopSessionVault::open_with_passcode(&dir, b"secret-123").expect("reopen");
        assert_eq!(reopened.load_sessions_sync().expect("load").len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
