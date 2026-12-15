//! Pure-Rust encrypted ACID session vault (`redb` + `Argon2id` + `ChaCha20-Poly1305`)
//! and `grammers_session::Session` bridge adapter with zero C `libsql`.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use argon2::Argon2;
use bytes::Bytes;
use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture as GrammersBoxFuture, Session, SessionData};
use luxurygram_domain::{
    BoxFuture, DcId, DomainError, SessionBlob, SessionKeyId, SessionVaultPort,
};
use parking_lot::RwLock;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use zeroize::{Zeroize, Zeroizing};

use crate::error::StorageError;

const VAULT_META_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("vault_meta");
const SESSIONS_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("sessions");
const GRAMMERS_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("grammers_sessions");

const META_SALT_KEY: &str = "argon2_salt";
const META_VERIFIER_KEY: &str = "key_verifier";
const VERIFIER_AAD: &[u8] = b"luxurygram:vault:verifier:v1";
const VERIFIER_PLAINTEXT: &[u8] = b"luxurygram-encrypted-vault-check";
const NONCE_LEN: usize = 12;
const SALT_LEN: usize = 16;

type VaultMetaHeader = ([u8; SALT_LEN], Vec<u8>);

/// `redb`-backed encrypted session vault protected by `Argon2id` and `ChaCha20-Poly1305`.
pub struct RedbSessionVault {
    db: Database,
    master_key: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for RedbSessionVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedbSessionVault")
            .field("master_key", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

impl RedbSessionVault {
    /// Opens or initializes an encrypted `redb` session vault using `passphrase`.
    ///
    /// On first creation, generates a random 16-byte OS CSPRNG salt and stores an
    /// authenticated key verifier. Subsequent opens verify the derived `Argon2id`
    /// key before permitting any read or write.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Crypto`] when `passphrase` is wrong or verifier tag
    /// validation fails, or [`StorageError`] on `redb` initialization errors.
    pub fn open_with_passphrase(
        path: impl AsRef<Path>,
        passphrase: &[u8],
    ) -> Result<Self, StorageError> {
        if passphrase.is_empty() {
            return Err(StorageError::Crypto {
                reason: "vault passphrase cannot be empty",
            });
        }

        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::io("create vault dir", e))?;
        }

        let db = Database::create(path_ref).map_err(|e| StorageError::RedbDatabase {
            context: "open session vault redb",
            source: Box::new(e),
        })?;

        Self::init_tables(&db)?;

        let existing = Self::read_meta_salt_and_verifier(&db)?;
        let master_key = if let Some((salt, verifier_blob)) = existing {
            let derived = derive_key_argon2id(passphrase, &salt)?;
            let verified = aead_decrypt(&derived, VERIFIER_AAD, &verifier_blob)?;
            if verified.as_slice() != VERIFIER_PLAINTEXT {
                return Err(StorageError::Crypto {
                    reason: "vault key verifier payload mismatch",
                });
            }
            derived
        } else {
            let salt = generate_salt_16();
            let derived = derive_key_argon2id(passphrase, &salt)?;
            let verifier_blob = aead_encrypt(&derived, VERIFIER_AAD, VERIFIER_PLAINTEXT)?;
            let tx = db.begin_write()?;
            {
                let mut meta = tx.open_table(VAULT_META_TABLE)?;
                meta.insert(META_SALT_KEY, salt.as_slice())?;
                meta.insert(META_VERIFIER_KEY, verifier_blob.as_slice())?;
            }
            tx.commit()?;
            derived
        };

        Ok(Self { db, master_key })
    }

    /// Loads and decrypts every persisted [`SessionBlob`] synchronously.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read error, corrupt DC framing, or AEAD failure.
    pub fn load_sessions_sync(&self) -> Result<Vec<SessionBlob>, StorageError> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(SESSIONS_TABLE)?;
        let mut blobs = Vec::new();

        for entry in table.iter()? {
            let (key_guard, val_guard) = entry?;
            let key_str = key_guard.value();
            let raw = val_guard.value();
            let (home_dc, encrypted) = split_session_envelope(raw)?;
            let plaintext = aead_decrypt(&self.master_key, key_str.as_bytes(), encrypted)?;
            blobs.push(SessionBlob {
                key_id: SessionKeyId::try_new(key_str)?,
                home_dc,
                payload: Bytes::from(plaintext),
            });
        }

        Ok(blobs)
    }

    /// Encrypts and atomically persists `blob` under `blob.key_id`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on AEAD encryption or `redb` commit failure.
    pub fn save_session_sync(&self, blob: &SessionBlob) -> Result<(), StorageError> {
        let encrypted = aead_encrypt(
            &self.master_key,
            blob.key_id.as_str().as_bytes(),
            &blob.payload,
        )?;
        let mut envelope = Vec::with_capacity(2_usize.saturating_add(encrypted.len()));
        envelope.extend_from_slice(&blob.home_dc.get().to_le_bytes());
        envelope.extend_from_slice(&encrypted);

        let tx = self.db.begin_write()?;
        {
            let mut table = tx.open_table(SESSIONS_TABLE)?;
            table.insert(blob.key_id.as_str(), envelope.as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Securely deletes a session slot and any companion `grammers` state (`KeysDestroyer` parity).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` write/commit failure.
    pub fn destroy_session_sync(&self, key_id: &SessionKeyId) -> Result<(), StorageError> {
        let key_str = key_id.as_str();
        let tx = self.db.begin_write()?;
        {
            let mut sessions = tx.open_table(SESSIONS_TABLE)?;
            if let Some(prev) = sessions.remove(key_str)? {
                drop(prev);
            }
            let mut grammers = tx.open_table(GRAMMERS_TABLE)?;
            if let Some(prev) = grammers.remove(key_str)? {
                drop(prev);
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Creates or loads a persistent encrypted [`RedbGrammersSession`] bridge for `key_id`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on vault read, AEAD failure, or JSON decode failure.
    pub fn open_grammers_session(
        self: &Arc<Self>,
        key_id: SessionKeyId,
    ) -> Result<RedbGrammersSession, StorageError> {
        let data = self.load_grammers_session_data(&key_id)?;
        Ok(RedbGrammersSession {
            vault: Arc::clone(self),
            key_id,
            cache: RwLock::new(data),
        })
    }

    pub(crate) fn load_grammers_session_data(
        &self,
        key_id: &SessionKeyId,
    ) -> Result<SessionData, StorageError> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(GRAMMERS_TABLE)?;
        let Some(guard) = table.get(key_id.as_str())? else {
            return Ok(SessionData::default());
        };
        let aad = grammers_aad(key_id);
        let mut plaintext = aead_decrypt(&self.master_key, aad.as_bytes(), guard.value())?;
        let parsed: PersistedGrammersSession =
            serde_json::from_slice(&plaintext).map_err(|_| StorageError::Codec {
                reason: "failed to decode persisted grammers SessionData",
            })?;
        plaintext.zeroize();
        Ok(parsed.into_session_data())
    }

    pub(crate) fn save_grammers_session_data(
        &self,
        key_id: &SessionKeyId,
        data: &SessionData,
    ) -> Result<(), StorageError> {
        let persisted = PersistedGrammersSession::from_session_data(data);
        let mut json =
            Zeroizing::new(
                serde_json::to_vec(&persisted).map_err(|_| StorageError::Codec {
                    reason: "failed to encode grammers SessionData",
                })?,
            );
        let aad = grammers_aad(key_id);
        let encrypted = aead_encrypt(&self.master_key, aad.as_bytes(), &json)?;
        json.zeroize();

        let tx = self.db.begin_write()?;
        {
            let mut table = tx.open_table(GRAMMERS_TABLE)?;
            table.insert(key_id.as_str(), encrypted.as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    fn init_tables(db: &Database) -> Result<(), StorageError> {
        let tx = db.begin_write()?;
        {
            let _ = tx.open_table(VAULT_META_TABLE)?;
            let _ = tx.open_table(SESSIONS_TABLE)?;
            let _ = tx.open_table(GRAMMERS_TABLE)?;
        }
        tx.commit()?;
        Ok(())
    }

    fn read_meta_salt_and_verifier(db: &Database) -> Result<Option<VaultMetaHeader>, StorageError> {
        let tx = db.begin_read()?;
        let meta = tx.open_table(VAULT_META_TABLE)?;
        let salt_opt = meta.get(META_SALT_KEY)?;
        let verifier_opt = meta.get(META_VERIFIER_KEY)?;

        match (salt_opt, verifier_opt) {
            (None, None) => Ok(None),
            (Some(salt_guard), Some(ver_guard)) => {
                let salt_bytes = salt_guard.value();
                let salt: [u8; SALT_LEN] =
                    salt_bytes.try_into().map_err(|_| StorageError::Crypto {
                        reason: "corrupted vault salt length",
                    })?;
                Ok(Some((salt, ver_guard.value().to_vec())))
            }
            _ => Err(StorageError::Crypto {
                reason: "incomplete vault metadata state",
            }),
        }
    }
}

impl SessionVaultPort for RedbSessionVault {
    fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>> {
        let res = self
            .load_sessions_sync()
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn save_session(&self, blob: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .save_session_sync(&blob)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn destroy_session(&self, key_id: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .destroy_session_sync(key_id)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }
}

/// Encrypted `grammers_session::Session` bridge backed by [`RedbSessionVault`].
pub struct RedbGrammersSession {
    vault: Arc<RedbSessionVault>,
    key_id: SessionKeyId,
    cache: RwLock<SessionData>,
}

impl fmt::Debug for RedbGrammersSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.cache.read();
        f.debug_struct("RedbGrammersSession")
            .field("key_id", &self.key_id)
            .field("home_dc", &guard.home_dc)
            .field("dc_count", &guard.dc_options.len())
            .field("peer_count", &guard.peer_infos.len())
            .finish_non_exhaustive()
    }
}

impl Session for RedbGrammersSession {
    type Error = StorageError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.cache.read().home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> GrammersBoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.cache.write();
            data.home_dc = dc_id;
            self.vault.save_grammers_session_data(&self.key_id, &data)
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.cache.read().dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(
        &self,
        dc_option: &DcOption,
    ) -> GrammersBoxFuture<'_, Result<(), Self::Error>> {
        let owned = dc_option.clone();
        Box::pin(async move {
            let mut data = self.cache.write();
            data.dc_options.insert(owned.id, owned);
            self.vault.save_grammers_session_data(&self.key_id, &data)
        })
    }

    fn peer(&self, peer: PeerId) -> GrammersBoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move { Ok(self.cache.read().peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(&self, peer: PeerInfo) -> GrammersBoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.cache.write();
            data.peer_infos
                .entry(peer.id())
                .or_insert_with(|| peer.clone())
                .extend_info(&peer);
            self.vault.save_grammers_session_data(&self.key_id, &data)
        })
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> GrammersBoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.cache.write();
            for peer in peers {
                data.peer_infos
                    .entry(peer.id())
                    .or_insert_with(|| peer.clone())
                    .extend_info(&peer);
            }
            self.vault.save_grammers_session_data(&self.key_id, &data)
        })
    }

    fn updates_state(&self) -> GrammersBoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move { Ok(self.cache.read().updates_state.clone()) })
    }

    fn set_update_state(
        &self,
        update: UpdateState,
    ) -> GrammersBoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.cache.write();
            match update {
                UpdateState::All(updates_state) => {
                    data.updates_state = updates_state;
                }
                UpdateState::Primary { pts, date, seq } => {
                    data.updates_state.pts = pts;
                    data.updates_state.date = date;
                    data.updates_state.seq = seq;
                }
                UpdateState::Secondary { qts } => {
                    data.updates_state.qts = qts;
                }
                UpdateState::Channel { id, pts } => {
                    data.updates_state.channels.retain(|c| c.id != id);
                    data.updates_state.channels.push(ChannelState { id, pts });
                }
            }
            self.vault.save_grammers_session_data(&self.key_id, &data)
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedGrammersSession {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<PeerInfo>,
    updates_state: UpdatesState,
}

impl PersistedGrammersSession {
    fn from_session_data(data: &SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data.peer_infos.values().cloned().collect(),
            updates_state: data.updates_state.clone(),
        }
    }

    fn into_session_data(self) -> SessionData {
        SessionData {
            home_dc: self.home_dc,
            dc_options: self.dc_options.into_iter().map(|d| (d.id, d)).collect(),
            peer_infos: self.peer_infos.into_iter().map(|p| (p.id(), p)).collect(),
            updates_state: self.updates_state,
        }
    }
}

fn generate_salt_16() -> [u8; SALT_LEN] {
    let part_a = Nonce::generate();
    let part_b = Nonce::generate();
    let mut hasher = blake3::Hasher::new();
    hasher.update(part_a.as_slice());
    hasher.update(part_b.as_slice());
    let digest = hasher.finalize();
    let mut salt = [0_u8; SALT_LEN];
    salt.copy_from_slice(&digest.as_bytes()[..SALT_LEN]);
    salt
}

fn derive_key_argon2id(
    passphrase: &[u8],
    salt: &[u8; SALT_LEN],
) -> Result<Zeroizing<[u8; 32]>, StorageError> {
    let mut key = Zeroizing::new([0_u8; 32]);
    Argon2::default()
        .hash_password_into(passphrase, salt, key.as_mut())
        .map_err(|_| StorageError::Crypto {
            reason: "argon2id key derivation failed",
        })?;
    Ok(key)
}

fn aead_encrypt(
    key_bytes: &Zeroizing<[u8; 32]>,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, StorageError> {
    let key = Key::try_from(key_bytes.as_slice()).map_err(|_| StorageError::Crypto {
        reason: "invalid encryption key length",
    })?;
    let cipher = ChaCha20Poly1305::new(&key);
    let nonce = Nonce::generate();
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| StorageError::Crypto {
            reason: "chacha20poly1305 encryption failed",
        })?;

    let mut out = Vec::with_capacity(NONCE_LEN.saturating_add(ciphertext.len()));
    out.extend_from_slice(nonce.as_slice());
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn aead_decrypt(
    key_bytes: &Zeroizing<[u8; 32]>,
    aad: &[u8],
    blob: &[u8],
) -> Result<Vec<u8>, StorageError> {
    let Some(nonce_slice) = blob.get(..NONCE_LEN) else {
        return Err(StorageError::Crypto {
            reason: "encrypted payload shorter than nonce",
        });
    };
    let ciphertext = blob.get(NONCE_LEN..).unwrap_or_default();
    let key = Key::try_from(key_bytes.as_slice()).map_err(|_| StorageError::Crypto {
        reason: "invalid encryption key length",
    })?;
    let cipher = ChaCha20Poly1305::new(&key);
    let nonce = Nonce::try_from(nonce_slice).map_err(|_| StorageError::Crypto {
        reason: "invalid AEAD nonce length",
    })?;
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| StorageError::Crypto {
            reason: "aead decryption failed (wrong key or tampered ciphertext)",
        })
}

fn split_session_envelope(raw: &[u8]) -> Result<(DcId, &[u8]), StorageError> {
    let Some(dc_bytes) = raw.get(..2) else {
        return Err(StorageError::Codec {
            reason: "truncated session DC envelope",
        });
    };
    let dc_arr: [u8; 2] = dc_bytes.try_into().map_err(|_| StorageError::Codec {
        reason: "invalid session DC header",
    })?;
    let home_dc = DcId::try_new(u16::from_le_bytes(dc_arr))?;
    let encrypted = raw.get(2..).unwrap_or_default();
    Ok((home_dc, encrypted))
}

fn grammers_aad(key_id: &SessionKeyId) -> String {
    format!("grammers:{}", key_id.as_str())
}
