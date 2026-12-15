//! Content-addressed `blake3` disk media cache (`64 MiB`/file, `2 GiB` total)
//! and `Watched Media` `pending/` -> `kept/` attachment preservation ledger.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use luxurygram_domain::{BoxFuture, DomainError, FullMsgId, MediaCachePort, PeerId};
use parking_lot::Mutex;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::error::StorageError;
use crate::settings_store::atomic_write_bytes;

/// Maximum individual media blob / Watched Media file size (`64 MiB`).
pub const MAX_MEDIA_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum total disk footprint across cached blobs & Watched Media (`2 GiB`).
pub const MAX_MEDIA_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

// (peer_id, msg_id) -> 48 bytes: [digest: 32][byte_len: 8][lru_seq: 8]
const MSG_MEDIA_TABLE: TableDefinition<'_, [u8; 16], [u8; 48]> =
    TableDefinition::new("message_media");
// digest -> (byte_len, ref_count)
const BLOB_META_TABLE: TableDefinition<'_, [u8; 32], (u64, u64)> =
    TableDefinition::new("blob_meta");
// lru_seq -> (peer_id, msg_id)
const LRU_TABLE: TableDefinition<'_, u64, [u8; 16]> = TableDefinition::new("media_lru");

/// Disk-backed `blake3` media cache & `Watched Media` manager implementing [`MediaCachePort`].
#[derive(Debug)]
pub struct DiskMediaCache {
    root: PathBuf,
    blobs_dir: PathBuf,
    watched_pending_dir: PathBuf,
    watched_kept_dir: PathBuf,
    db: Database,
    io_lock: Mutex<()>,
    next_seq: AtomicU64,
    max_file_bytes: u64,
    max_total_bytes: u64,
}

impl DiskMediaCache {
    /// Opens or creates a [`DiskMediaCache`] rooted at `root` with the standard
    /// `64 MiB` per-file and `2 GiB` total caps.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if directory creation or `redb` ledger opening fails.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, StorageError> {
        Self::open_with_limits(root, MAX_MEDIA_FILE_BYTES, MAX_MEDIA_TOTAL_BYTES)
    }

    /// Opens or creates a [`DiskMediaCache`] with custom per-file and total byte caps.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on invalid limits, filesystem errors, or `redb` init failure.
    pub fn open_with_limits(
        root: impl AsRef<Path>,
        max_file_bytes: u64,
        max_total_bytes: u64,
    ) -> Result<Self, StorageError> {
        let root_path = root.as_ref().to_path_buf();
        let blobs_dir = root_path.join("blobs");
        let watched_pending_dir = root_path.join("luxury_media").join("pending");
        let watched_kept_dir = root_path.join("luxury_media").join("kept");

        fs::create_dir_all(&blobs_dir).map_err(|e| StorageError::io("create blobs dir", e))?;
        fs::create_dir_all(&watched_pending_dir)
            .map_err(|e| StorageError::io("create watched pending dir", e))?;
        fs::create_dir_all(&watched_kept_dir)
            .map_err(|e| StorageError::io("create watched kept dir", e))?;

        let ledger_path = root_path.join("media_ledger.redb");
        let db = Database::create(&ledger_path).map_err(|e| StorageError::RedbDatabase {
            context: "open media cache ledger",
            source: Box::new(e),
        })?;

        let tx = db.begin_write()?;
        {
            drop(tx.open_table(MSG_MEDIA_TABLE)?);
            drop(tx.open_table(BLOB_META_TABLE)?);
            drop(tx.open_table(LRU_TABLE)?);
        }
        tx.commit()?;

        let max_seq = Self::scan_max_lru_seq(&db)?;

        Ok(Self {
            root: root_path,
            blobs_dir,
            watched_pending_dir,
            watched_kept_dir,
            db,
            io_lock: Mutex::new(()),
            next_seq: AtomicU64::new(max_seq.saturating_add(1).max(1)),
            max_file_bytes: max_file_bytes.max(1),
            max_total_bytes: max_total_bytes.max(max_file_bytes.max(1)),
        })
    }

    /// Stores `data` keyed by `id` under `blake3` content addressing and returns the digest.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Oversized`] if `data` exceeds `max_file_bytes`, or I/O / `redb` error.
    pub fn put_media_sync(&self, id: FullMsgId, data: &Bytes) -> Result<[u8; 32], StorageError> {
        let byte_len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        if byte_len > self.max_file_bytes {
            return Err(StorageError::Oversized {
                field: "media_cache_blob",
                actual: byte_len,
                limit: self.max_file_bytes,
            });
        }

        let digest = *blake3::hash(data).as_bytes();
        let msg_key = encode_msg_key(id);
        let new_seq = self.next_seq.fetch_add(1, Ordering::AcqRel);

        let _guard = self.io_lock.lock();
        let blob_path = self.blob_path(&digest);
        if !blob_path.exists() {
            let temp = self
                .blobs_dir
                .join(format!(".{}.tmp.{new_seq}", hex_encode(&digest[..8])));
            atomic_write_bytes(&temp, &blob_path, data)?;
        }

        let mut evicted_blobs = Vec::new();
        let tx = self.db.begin_write()?;
        {
            let mut msgs = tx.open_table(MSG_MEDIA_TABLE)?;
            let mut blobs = tx.open_table(BLOB_META_TABLE)?;
            let mut lru = tx.open_table(LRU_TABLE)?;

            if let Some(prev_guard) = msgs.remove(&msg_key)? {
                let (old_digest, _, old_seq) = decode_msg_entry(&prev_guard.value());
                drop(lru.remove(old_seq)?);
                if decrement_blob_ref(&mut blobs, &old_digest)? {
                    evicted_blobs.push(old_digest);
                }
            }

            let existing_blob = blobs.get(&digest)?.map(|v| v.value());
            let (curr_len, curr_refs) = existing_blob.unwrap_or((byte_len, 0));
            blobs.insert(&digest, (curr_len, curr_refs.saturating_add(1)))?;
            msgs.insert(&msg_key, encode_msg_entry(&digest, byte_len, new_seq))?;
            lru.insert(new_seq, &msg_key)?;

            Self::evict_if_over_budget(
                &mut msgs,
                &mut blobs,
                &mut lru,
                self.max_total_bytes,
                &msg_key,
                &mut evicted_blobs,
            )?;
        }
        tx.commit()?;

        for stale in evicted_blobs {
            if stale != digest {
                let _ = fs::remove_file(self.blob_path(&stale));
            }
        }

        Ok(digest)
    }

    /// Reads cached media bytes for `id` if present.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read error or filesystem read error.
    pub fn get_media_sync(&self, id: FullMsgId) -> Result<Option<Bytes>, StorageError> {
        let msg_key = encode_msg_key(id);
        let digest = {
            let tx = self.db.begin_read()?;
            let msgs = tx.open_table(MSG_MEDIA_TABLE)?;
            let Some(guard) = msgs.get(&msg_key)? else {
                return Ok(None);
            };
            let (digest, _, _) = decode_msg_entry(&guard.value());
            digest
        };

        let path = self.blob_path(&digest);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(Bytes::from(bytes))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(StorageError::io("read cached media blob", err)),
        }
    }

    /// Removes cached media mapped to `id` (`Clear Cache`), deleting its underlying
    /// content-addressed blob only when no other message references it.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` write/commit failure.
    pub fn purge_media_sync(&self, id: FullMsgId) -> Result<(), StorageError> {
        let msg_key = encode_msg_key(id);
        let _guard = self.io_lock.lock();
        let mut stale_digest: Option<[u8; 32]> = None;

        let tx = self.db.begin_write()?;
        {
            let mut msgs = tx.open_table(MSG_MEDIA_TABLE)?;
            let mut blobs = tx.open_table(BLOB_META_TABLE)?;
            let mut lru = tx.open_table(LRU_TABLE)?;

            if let Some(prev_guard) = msgs.remove(&msg_key)? {
                let (digest, _, seq) = decode_msg_entry(&prev_guard.value());
                drop(lru.remove(seq)?);
                if decrement_blob_ref(&mut blobs, &digest)? {
                    stale_digest = Some(digest);
                }
            }
        }
        tx.commit()?;

        if let Some(digest) = stale_digest {
            let _ = fs::remove_file(self.blob_path(&digest));
        }

        Ok(())
    }

    /// Returns total deduplicated byte size currently tracked in the blob ledger.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read error.
    pub fn total_blob_bytes(&self) -> Result<u64, StorageError> {
        let tx = self.db.begin_read()?;
        let blobs = tx.open_table(BLOB_META_TABLE)?;
        let mut total = 0_u64;
        for entry in blobs.iter()? {
            let (_, val_guard) = entry?;
            let (len, _) = val_guard.value();
            total = total.saturating_add(len);
        }
        Ok(total)
    }

    /// Writes a pre-fetched `Watched Media` attachment into `luxury_media/pending/`
    /// using the canonical `v2_<session>_<dialog>_<msg>_<media>_<nonce>.<ext>` name.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on invalid `nonce`, oversized payload, or disk write failure.
    pub fn store_watched_pending(
        &self,
        session_id: u64,
        id: FullMsgId,
        media_id: u64,
        nonce: &str,
        ext: &str,
        data: &[u8],
    ) -> Result<PathBuf, StorageError> {
        validate_nonce(nonce)?;
        let byte_len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        if byte_len > self.max_file_bytes {
            return Err(StorageError::Oversized {
                field: "watched_media_file",
                actual: byte_len,
                limit: self.max_file_bytes,
            });
        }

        let safe_ext = sanitize_ext(ext);
        let file_name = format!(
            "v2_{session_id}_{}_{}_{media_id}_{nonce}.{safe_ext}",
            id.peer.get(),
            id.msg.get()
        );
        let target = self.watched_pending_dir.join(&file_name);
        let seq = self.next_seq.fetch_add(1, Ordering::AcqRel);
        let temp = self
            .watched_pending_dir
            .join(format!(".{file_name}.tmp.{seq}"));

        let _guard = self.io_lock.lock();
        atomic_write_bytes(&temp, &target, data)?;
        Ok(target)
    }

    /// Promotes matching `v2_<session>_<dialog>_<msg>_*` attachments from `pending/`
    /// into `kept/` atomically when a watched message is deleted.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on directory read or file move error.
    pub fn promote_watched_to_kept(
        &self,
        session_id: u64,
        id: FullMsgId,
    ) -> Result<Vec<PathBuf>, StorageError> {
        let prefix = watched_message_prefix(session_id, id);
        let _guard = self.io_lock.lock();
        let mut promoted = Vec::new();

        for entry in fs::read_dir(&self.watched_pending_dir)
            .map_err(|e| StorageError::io("scan watched pending dir", e))?
        {
            let entry = entry.map_err(|e| StorageError::io("read watched pending entry", e))?;
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            if name_str.starts_with(&prefix) {
                let dst = self.watched_kept_dir.join(name_str);
                fs::rename(entry.path(), &dst)
                    .map_err(|e| StorageError::io("promote watched media to kept", e))?;
                promoted.push(dst);
            }
        }

        Ok(promoted)
    }

    /// Lists all `kept/` attachments belonging to `id` (strictly matching `v2_<session>_<dialog>_<msg>_`).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if scanning `kept/` fails.
    pub fn list_watched_kept(
        &self,
        session_id: u64,
        id: FullMsgId,
    ) -> Result<Vec<PathBuf>, StorageError> {
        let prefix = watched_message_prefix(session_id, id);
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.watched_kept_dir)
            .map_err(|e| StorageError::io("scan watched kept dir", e))?
        {
            let entry = entry.map_err(|e| StorageError::io("read watched kept entry", e))?;
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&prefix))
            {
                found.push(entry.path());
            }
        }
        found.sort();
        Ok(found)
    }

    /// Deletes all `pending/` and `kept/` Watched Media files for `(session_id, dialog)`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on directory iteration or removal failure.
    pub fn purge_watched_dialog(
        &self,
        session_id: u64,
        dialog: PeerId,
    ) -> Result<usize, StorageError> {
        let prefix = format!("v2_{session_id}_{}_", dialog.get());
        let _guard = self.io_lock.lock();
        let mut removed = 0_usize;
        for dir in [&self.watched_pending_dir, &self.watched_kept_dir] {
            for entry in fs::read_dir(dir).map_err(|e| StorageError::io("scan watched dir", e))? {
                let entry = entry.map_err(|e| StorageError::io("read watched dir entry", e))?;
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&prefix))
                {
                    fs::remove_file(entry.path())
                        .map_err(|e| StorageError::io("remove watched media file", e))?;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    /// Returns cache root path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn blob_path(&self, digest: &[u8; 32]) -> PathBuf {
        self.blobs_dir.join(format!("{}.bin", hex_encode(digest)))
    }

    fn scan_max_lru_seq(db: &Database) -> Result<u64, StorageError> {
        let tx = db.begin_read()?;
        let lru = tx.open_table(LRU_TABLE)?;
        let mut max_seq = 0_u64;
        if let Some(last) = lru.iter()?.next_back() {
            let (k, _) = last?;
            max_seq = k.value();
        }
        Ok(max_seq)
    }

    fn evict_if_over_budget(
        msgs: &mut redb::Table<'_, [u8; 16], [u8; 48]>,
        blobs: &mut redb::Table<'_, [u8; 32], (u64, u64)>,
        lru: &mut redb::Table<'_, u64, [u8; 16]>,
        max_total_bytes: u64,
        pinned_msg_key: &[u8; 16],
        evicted_blobs: &mut Vec<[u8; 32]>,
    ) -> Result<(), StorageError> {
        let mut total = 0_u64;
        for entry in blobs.iter()? {
            let (_, val_guard) = entry?;
            total = total.saturating_add(val_guard.value().0);
        }

        if total <= max_total_bytes {
            return Ok(());
        }

        let mut candidates = Vec::new();
        for entry in lru.iter()? {
            let (seq_guard, msg_guard) = entry?;
            let msg_key = msg_guard.value();
            if &msg_key != pinned_msg_key {
                candidates.push((seq_guard.value(), msg_key));
            }
        }

        let mut unlinked = HashSet::new();
        for (seq, msg_key) in candidates {
            if total <= max_total_bytes {
                break;
            }
            drop(lru.remove(seq)?);
            if let Some(prev_guard) = msgs.remove(&msg_key)? {
                let (digest, byte_len, _) = decode_msg_entry(&prev_guard.value());
                if decrement_blob_ref(blobs, &digest)? && unlinked.insert(digest) {
                    total = total.saturating_sub(byte_len);
                    evicted_blobs.push(digest);
                }
            }
        }

        Ok(())
    }
}

impl MediaCachePort for DiskMediaCache {
    fn put_media(
        &self,
        id: FullMsgId,
        data: Bytes,
    ) -> BoxFuture<'_, Result<[u8; 32], DomainError>> {
        let res = self
            .put_media_sync(id, &data)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn get_media(&self, id: FullMsgId) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        let res = self
            .get_media_sync(id)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn purge_media(&self, id: FullMsgId) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .purge_media_sync(id)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }
}

fn decrement_blob_ref(
    blobs: &mut redb::Table<'_, [u8; 32], (u64, u64)>,
    digest: &[u8; 32],
) -> Result<bool, StorageError> {
    let Some(existing) = blobs.get(digest)?.map(|v| v.value()) else {
        return Ok(false);
    };
    let (byte_len, refs) = existing;
    if refs <= 1 {
        drop(blobs.remove(digest)?);
        Ok(true)
    } else {
        blobs.insert(digest, (byte_len, refs - 1))?;
        Ok(false)
    }
}

fn watched_message_prefix(session_id: u64, id: FullMsgId) -> String {
    format!("v2_{session_id}_{}_{}_", id.peer.get(), id.msg.get())
}

fn validate_nonce(nonce: &str) -> Result<(), StorageError> {
    if nonce.is_empty()
        || nonce.len() > 64
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(StorageError::InvalidPath {
            reason: "watched media nonce must be 1..=64 safe ASCII chars",
        });
    }
    Ok(())
}

fn sanitize_ext(ext: &str) -> String {
    let cleaned: String = ext
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect();
    if cleaned.is_empty() {
        "bin".to_owned()
    } else {
        cleaned.to_ascii_lowercase()
    }
}

fn encode_msg_key(id: FullMsgId) -> [u8; 16] {
    let mut out = [0_u8; 16];
    out[..8].copy_from_slice(&id.peer.get().to_be_bytes());
    out[8..16].copy_from_slice(&id.msg.get().to_be_bytes());
    out
}

fn encode_msg_entry(digest: &[u8; 32], byte_len: u64, seq: u64) -> [u8; 48] {
    let mut out = [0_u8; 48];
    out[..32].copy_from_slice(digest);
    out[32..40].copy_from_slice(&byte_len.to_le_bytes());
    out[40..48].copy_from_slice(&seq.to_le_bytes());
    out
}

fn decode_msg_entry(raw: &[u8; 48]) -> ([u8; 32], u64, u64) {
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(&raw[..32]);
    let byte_len = u64::from_le_bytes([
        raw[32], raw[33], raw[34], raw[35], raw[36], raw[37], raw[38], raw[39],
    ]);
    let seq = u64::from_le_bytes([
        raw[40], raw[41], raw[42], raw[43], raw[44], raw[45], raw[46], raw[47],
    ]);
    (digest, byte_len, seq)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = usize::from(b >> 4);
        let lo = usize::from(b & 0x0F);
        out.push(char::from(HEX[hi]));
        out.push(char::from(HEX[lo]));
    }
    out
}
