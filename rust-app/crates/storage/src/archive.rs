//! Pure-Rust `redb` Anti-Recall, Edit History, Watcher, and Filter repository.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use luxurygram_domain::{
    AccountId, ArchivePageQuery, ArchiveRepository, ArchiveTopicScope, BoxFuture, DomainError,
    FullMsgId, MessageRecord, OnlineSession, PeerId, RegexFilterSpec, TopicId, WatcherEvent,
};
use parking_lot::Mutex;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::codec::{
    pack_filter_table, pack_message_record, pack_online_session, pack_watcher_event,
    unpack_filter_table, unpack_message_record, unpack_online_session, unpack_watcher_event,
};
use crate::error::StorageError;

/// Default maximum Watcher / `OnlineSession` rows retained per `(account, peer)` (`kMax*PerPeer`).
pub const MAX_WATCHER_ROWS_PER_PEER: usize = 200;

const DELETED_TABLE: TableDefinition<'_, [u8; 24], &[u8]> =
    TableDefinition::new("deleted_messages");
const DIALOG_COUNTS_TABLE: TableDefinition<'_, [u8; 16], u64> =
    TableDefinition::new("dialog_message_counts");
const EDITS_TABLE: TableDefinition<'_, [u8; 32], &[u8]> = TableDefinition::new("edited_revisions");
const WATCHER_TABLE: TableDefinition<'_, [u8; 32], &[u8]> = TableDefinition::new("watcher_events");
const ONLINE_TABLE: TableDefinition<'_, [u8; 32], &[u8]> = TableDefinition::new("online_sessions");
const FILTERS_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("regex_filters");
const FILTERS_SINGLE_KEY: &str = "all";

#[derive(Debug, Default)]
struct PendingRevisions {
    counts: Mutex<HashMap<(AccountId, FullMsgId), usize>>,
}

impl PendingRevisions {
    fn enter(&self, account: AccountId, id: FullMsgId) -> PendingRevisionGuard<'_> {
        {
            let mut guard = self.counts.lock();
            *guard.entry((account, id)).or_insert(0) += 1;
        }
        PendingRevisionGuard {
            tracker: self,
            account,
            id,
        }
    }

    fn contains(&self, account: AccountId, id: FullMsgId) -> bool {
        self.counts
            .lock()
            .get(&(account, id))
            .is_some_and(|count| *count > 0)
    }
}

struct PendingRevisionGuard<'a> {
    tracker: &'a PendingRevisions,
    account: AccountId,
    id: FullMsgId,
}

impl Drop for PendingRevisionGuard<'_> {
    fn drop(&mut self) {
        let mut guard = self.tracker.counts.lock();
        if let Some(count) = guard.get_mut(&(self.account, self.id)) {
            if *count <= 1 {
                guard.remove(&(self.account, self.id));
            } else {
                *count -= 1;
            }
        }
    }
}

/// Pure-Rust ACID archive repository backed by `redb`, `rkyv`, and `lz4_flex`.
#[derive(Debug)]
pub struct RedbArchiveRepository {
    db: Database,
    pending_revisions: PendingRevisions,
    next_seq: AtomicU64,
    watcher_cap_per_peer: usize,
}

impl RedbArchiveRepository {
    /// Opens or initializes an archive database at `path` with the standard
    /// 200-row per-peer Watcher cap.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if directory creation or `redb` opening fails.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        Self::open_with_watcher_cap(path, MAX_WATCHER_ROWS_PER_PEER)
    }

    /// Opens or initializes an archive database with a custom per-peer Watcher cap.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` open/initialization errors.
    pub fn open_with_watcher_cap(
        path: impl AsRef<Path>,
        watcher_cap_per_peer: usize,
    ) -> Result<Self, StorageError> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| StorageError::io("create archive dir", e))?;
        }

        let db = Database::create(path_ref).map_err(|e| StorageError::RedbDatabase {
            context: "open archive redb",
            source: Box::new(e),
        })?;

        let tx = db.begin_write()?;
        {
            let _ = tx.open_table(DELETED_TABLE)?;
            let _ = tx.open_table(DIALOG_COUNTS_TABLE)?;
            let _ = tx.open_table(EDITS_TABLE)?;
            let _ = tx.open_table(WATCHER_TABLE)?;
            let _ = tx.open_table(ONLINE_TABLE)?;
            let _ = tx.open_table(FILTERS_TABLE)?;
        }
        tx.commit()?;

        let max_seq = Self::scan_max_seq(&db)?;

        Ok(Self {
            db,
            pending_revisions: PendingRevisions::default(),
            next_seq: AtomicU64::new(max_seq.saturating_add(1).max(1)),
            watcher_cap_per_peer: watcher_cap_per_peer.max(1),
        })
    }

    /// Saves a batch of deleted messages atomically and updates per-dialog counters.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on serialization or `redb` transaction failure.
    pub fn save_deleted_messages_sync(
        &self,
        account: AccountId,
        messages: &[MessageRecord],
    ) -> Result<(), StorageError> {
        if messages.is_empty() {
            return Ok(());
        }

        let encoded = messages
            .iter()
            .map(|msg| {
                Ok((
                    encode_msg_key(account, msg.id),
                    msg.id.peer,
                    pack_message_record(msg)?,
                ))
            })
            .collect::<Result<Vec<_>, StorageError>>()?;

        let tx = self.db.begin_write()?;
        {
            let mut deleted = tx.open_table(DELETED_TABLE)?;
            let mut counts = tx.open_table(DIALOG_COUNTS_TABLE)?;

            for (key, dialog, payload) in &encoded {
                let inserted_new = deleted.insert(key, payload.as_slice())?.is_none();
                if inserted_new {
                    let count_key = encode_dialog_key(account, *dialog);
                    let prev = counts.get(&count_key)?.map_or(0, |v| v.value());
                    counts.insert(&count_key, prev.saturating_add(1))?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Persists an edit revision while maintaining `PendingRevisions` visibility.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on serialization or `redb` commit failure.
    pub fn save_edited_revision_sync(
        &self,
        account: AccountId,
        revision: &MessageRecord,
    ) -> Result<(), StorageError> {
        let _guard = self.pending_revisions.enter(account, revision.id);
        let packed = pack_message_record(revision)?;
        let seq = self.next_seq.fetch_add(1, Ordering::AcqRel);
        let key = encode_edit_key(account, revision.id, seq);

        let tx = self.db.begin_write()?;
        {
            let mut table = tx.open_table(EDITS_TABLE)?;
            table.insert(&key, packed.as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Fast probe matching C++ `hasRevisions`: checks in-flight `PendingRevisions`
    /// first, then probes `edited_revisions` in `O(log N)`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read error.
    pub fn has_revisions(&self, account: AccountId, id: FullMsgId) -> Result<bool, StorageError> {
        if self.pending_revisions.contains(account, id) {
            return Ok(true);
        }

        let start = encode_edit_key(account, id, 0);
        let end = encode_edit_key(account, id, u64::MAX);
        let tx = self.db.begin_read()?;
        let table = tx.open_table(EDITS_TABLE)?;
        let mut range = table.range(start..=end)?;
        Ok(range.next().transpose()?.is_some())
    }

    /// Returns cached deleted message count for `(account, dialog)`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read error.
    pub fn dialog_message_count(
        &self,
        account: AccountId,
        dialog: PeerId,
    ) -> Result<u64, StorageError> {
        let tx = self.db.begin_read()?;
        let counts = tx.open_table(DIALOG_COUNTS_TABLE)?;
        Ok(counts
            .get(&encode_dialog_key(account, dialog))?
            .map_or(0, |v| v.value()))
    }

    /// Queries paginated deleted messages ordered by `message_id DESC` (`LIMIT limit`),
    /// honoring `TopicWithLegacyFallback` (`topic == T || topic == 0`).
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read or record decode failure.
    pub fn query_deleted_messages_sync(
        &self,
        query: ArchivePageQuery,
    ) -> Result<Vec<MessageRecord>, StorageError> {
        let target_limit = usize::from(query.limit);
        if target_limit == 0 {
            return Ok(Vec::new());
        }

        let start = encode_msg_key_raw(query.account, query.dialog, i64::MIN);
        let (end, inclusive_end) = match query.max_msg_id {
            Some(max_id) => (
                encode_msg_key_raw(query.account, query.dialog, max_id.get()),
                false,
            ),
            None => (
                encode_msg_key_raw(query.account, query.dialog, i64::MAX),
                true,
            ),
        };

        let tx = self.db.begin_read()?;
        let table = tx.open_table(DELETED_TABLE)?;
        let iter = if inclusive_end {
            table.range(start..=end)?
        } else {
            table.range(start..end)?
        };

        let mut results = Vec::with_capacity(target_limit.min(128));
        for entry in iter.rev() {
            let (_, val_guard) = entry?;
            let record = unpack_message_record(val_guard.value())?;
            let matches_topic =
                if let ArchiveTopicScope::TopicWithLegacyFallback(topic) = query.topic_scope {
                    record.topic == topic || record.topic == TopicId::NONE
                } else {
                    true
                };
            if matches_topic {
                results.push(record);
                if results.len() >= target_limit {
                    break;
                }
            }
        }

        Ok(results)
    }

    /// Reads edit revisions for `(account, id)` sorted by `edit_date DESC`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read or record decode failure.
    pub fn query_edit_revisions_sync(
        &self,
        account: AccountId,
        id: FullMsgId,
    ) -> Result<Vec<MessageRecord>, StorageError> {
        let start = encode_edit_key(account, id, 0);
        let end = encode_edit_key(account, id, u64::MAX);

        let tx = self.db.begin_read()?;
        let table = tx.open_table(EDITS_TABLE)?;
        let mut tagged = Vec::new();

        for entry in table.range(start..=end)? {
            let (key_guard, val_guard) = entry?;
            let key_bytes = key_guard.value();
            let seq = decode_u64_tail(&key_bytes);
            let record = unpack_message_record(val_guard.value())?;
            tagged.push((
                record.edit_date_unix.unwrap_or(record.date_unix),
                seq,
                record,
            ));
        }

        tagged.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        Ok(tagged.into_iter().map(|(_, _, record)| record).collect())
    }

    /// Appends a [`WatcherEvent`] with monotonic `sequence_id` and prunes oldest
    /// rows beyond the 200-row per `(account, dialog)` cap.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on codec or `redb` transaction failure.
    pub fn record_watcher_event_sync(&self, event: &WatcherEvent) -> Result<(), StorageError> {
        let assigned_seq = if event.sequence_id > 0 {
            self.bump_seq_at_least(event.sequence_id);
            event.sequence_id
        } else {
            self.next_seq.fetch_add(1, Ordering::AcqRel)
        };

        let mut normalized = event.clone();
        normalized.sequence_id = assigned_seq;
        let packed = pack_watcher_event(&normalized)?;
        let key = encode_timed_key(
            event.account,
            event.dialog,
            event.timestamp_unix,
            assigned_seq,
        );

        let tx = self.db.begin_write()?;
        {
            let mut table = tx.open_table(WATCHER_TABLE)?;
            table.insert(&key, packed.as_slice())?;
            let prefix_start = encode_timed_key(event.account, event.dialog, i64::MIN, 0);
            let prefix_end = encode_timed_key(event.account, event.dialog, i64::MAX, u64::MAX);
            prune_oldest_beyond_cap(
                &mut table,
                prefix_start..=prefix_end,
                self.watcher_cap_per_peer,
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Queries newest Watcher events for `(account, dialog)` ordered newest-first.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read or decode error.
    pub fn query_watcher_events(
        &self,
        account: AccountId,
        dialog: PeerId,
        limit: usize,
    ) -> Result<Vec<WatcherEvent>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let start = encode_timed_key(account, dialog, i64::MIN, 0);
        let end = encode_timed_key(account, dialog, i64::MAX, u64::MAX);

        let tx = self.db.begin_read()?;
        let table = tx.open_table(WATCHER_TABLE)?;
        let mut out = Vec::with_capacity(limit.min(self.watcher_cap_per_peer));
        for entry in table.range(start..=end)?.rev() {
            let (_, val_guard) = entry?;
            out.push(unpack_watcher_event(val_guard.value())?);
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    /// Appends or closes an [`OnlineSession`], pruning beyond 200 per `(account, peer)`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on codec or `redb` transaction failure.
    pub fn record_online_session_sync(&self, session: &OnlineSession) -> Result<(), StorageError> {
        let tx = self.db.begin_write()?;
        {
            let mut table = tx.open_table(ONLINE_TABLE)?;
            let prefix_start = encode_timed_key(session.account, session.peer, i64::MIN, 0);
            let prefix_end = encode_timed_key(session.account, session.peer, i64::MAX, u64::MAX);

            let mut existing_key: Option<[u8; 32]> = None;
            let mut existing_seq: Option<u64> = None;

            for entry in table.range(prefix_start..=prefix_end)? {
                let (key_guard, val_guard) = entry?;
                let existing = unpack_online_session(val_guard.value())?;
                let same_seq =
                    session.sequence_id > 0 && existing.sequence_id == session.sequence_id;
                let closes_open_session = existing.end_unix.is_none()
                    && existing.start_unix == session.start_unix
                    && session.end_unix.is_some();
                if same_seq || closes_open_session {
                    existing_key = Some(key_guard.value());
                    existing_seq = Some(existing.sequence_id);
                    break;
                }
            }

            let effective_seq = existing_seq.unwrap_or_else(|| {
                if session.sequence_id > 0 {
                    self.bump_seq_at_least(session.sequence_id);
                    session.sequence_id
                } else {
                    self.next_seq.fetch_add(1, Ordering::AcqRel)
                }
            });

            let mut normalized = *session;
            normalized.sequence_id = effective_seq;
            let packed = pack_online_session(&normalized)?;
            let target_key = existing_key.unwrap_or_else(|| {
                encode_timed_key(
                    session.account,
                    session.peer,
                    session.start_unix,
                    effective_seq,
                )
            });

            table.insert(&target_key, packed.as_slice())?;
            prune_oldest_beyond_cap(
                &mut table,
                prefix_start..=prefix_end,
                self.watcher_cap_per_peer,
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Queries recorded [`OnlineSession`] entries for `(account, peer)` ordered newest-first.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read or decode error.
    pub fn query_online_sessions(
        &self,
        account: AccountId,
        peer: PeerId,
        limit: usize,
    ) -> Result<Vec<OnlineSession>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let start = encode_timed_key(account, peer, i64::MIN, 0);
        let end = encode_timed_key(account, peer, i64::MAX, u64::MAX);

        let tx = self.db.begin_read()?;
        let table = tx.open_table(ONLINE_TABLE)?;
        let mut out = Vec::with_capacity(limit.min(self.watcher_cap_per_peer));
        for entry in table.range(start..=end)?.rev() {
            let (_, val_guard) = entry?;
            out.push(unpack_online_session(val_guard.value())?);
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    /// Loads persisted regex filter rules.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `redb` read or codec error.
    pub fn load_filters_sync(&self) -> Result<Vec<RegexFilterSpec>, StorageError> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(FILTERS_TABLE)?;
        let Some(guard) = table.get(FILTERS_SINGLE_KEY)? else {
            return Ok(Vec::new());
        };
        unpack_filter_table(guard.value())
    }

    /// Atomically replaces the persisted regex filter table.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on codec or `redb` commit failure.
    pub fn save_filters_sync(&self, filters: &[RegexFilterSpec]) -> Result<(), StorageError> {
        let packed = pack_filter_table(filters)?;
        let tx = self.db.begin_write()?;
        {
            let mut table = tx.open_table(FILTERS_TABLE)?;
            table.insert(FILTERS_SINGLE_KEY, packed.as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    fn bump_seq_at_least(&self, seq: u64) {
        let mut current = self.next_seq.load(Ordering::Acquire);
        while current <= seq {
            match self.next_seq.compare_exchange_weak(
                current,
                seq.saturating_add(1),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(observed) => current = observed,
            }
        }
    }

    fn scan_max_seq(db: &Database) -> Result<u64, StorageError> {
        let tx = db.begin_read()?;
        let mut max_seq = 0_u64;

        let edits = tx.open_table(EDITS_TABLE)?;
        for entry in edits.iter()? {
            let (k, _) = entry?;
            max_seq = max_seq.max(decode_u64_tail(&k.value()));
        }

        let watcher = tx.open_table(WATCHER_TABLE)?;
        for entry in watcher.iter()? {
            let (k, _) = entry?;
            max_seq = max_seq.max(decode_u64_tail(&k.value()));
        }

        let online = tx.open_table(ONLINE_TABLE)?;
        for entry in online.iter()? {
            let (k, _) = entry?;
            max_seq = max_seq.max(decode_u64_tail(&k.value()));
        }

        Ok(max_seq)
    }
}

impl ArchiveRepository for RedbArchiveRepository {
    fn save_deleted_messages(
        &self,
        account: AccountId,
        messages: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .save_deleted_messages_sync(account, messages)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn save_edited_revision(
        &self,
        account: AccountId,
        revision: &MessageRecord,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .save_edited_revision_sync(account, revision)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn query_deleted_messages(
        &self,
        query: ArchivePageQuery,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        let res = self
            .query_deleted_messages_sync(query)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn query_edit_revisions(
        &self,
        account: AccountId,
        id: FullMsgId,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        let res = self
            .query_edit_revisions_sync(account, id)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn record_watcher_event(&self, event: &WatcherEvent) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .record_watcher_event_sync(event)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn record_online_session(
        &self,
        session: &OnlineSession,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .record_online_session_sync(session)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn load_filters(&self) -> BoxFuture<'_, Result<Vec<RegexFilterSpec>, DomainError>> {
        let res = self
            .load_filters_sync()
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn save_filters(&self, filters: &[RegexFilterSpec]) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .save_filters_sync(filters)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }
}

fn prune_oldest_beyond_cap(
    table: &mut redb::Table<'_, [u8; 32], &[u8]>,
    range: std::ops::RangeInclusive<[u8; 32]>,
    cap: usize,
) -> Result<(), StorageError> {
    let mut keys = Vec::new();
    for entry in table.range(range)? {
        let (k, _) = entry?;
        keys.push(k.value());
    }
    if keys.len() > cap {
        let excess = keys.len() - cap;
        for key in keys.into_iter().take(excess) {
            let _ = table.remove(&key)?;
        }
    }
    Ok(())
}

fn encode_i64_order_preserving(value: i64) -> [u8; 8] {
    let flipped = u64::from_be_bytes(value.to_be_bytes()) ^ (1_u64 << 63);
    flipped.to_be_bytes()
}

fn encode_dialog_key(account: AccountId, dialog: PeerId) -> [u8; 16] {
    let mut key = [0_u8; 16];
    key[..8].copy_from_slice(&encode_i64_order_preserving(account.get()));
    key[8..16].copy_from_slice(&encode_i64_order_preserving(dialog.get()));
    key
}

fn encode_msg_key(account: AccountId, id: FullMsgId) -> [u8; 24] {
    encode_msg_key_raw(account, id.peer, id.msg.get())
}

fn encode_msg_key_raw(account: AccountId, dialog: PeerId, msg_id: i64) -> [u8; 24] {
    let mut key = [0_u8; 24];
    key[..8].copy_from_slice(&encode_i64_order_preserving(account.get()));
    key[8..16].copy_from_slice(&encode_i64_order_preserving(dialog.get()));
    key[16..24].copy_from_slice(&encode_i64_order_preserving(msg_id));
    key
}

fn encode_edit_key(account: AccountId, id: FullMsgId, seq: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&encode_i64_order_preserving(account.get()));
    key[8..16].copy_from_slice(&encode_i64_order_preserving(id.peer.get()));
    key[16..24].copy_from_slice(&encode_i64_order_preserving(id.msg.get()));
    key[24..32].copy_from_slice(&seq.to_be_bytes());
    key
}

fn encode_timed_key(account: AccountId, peer: PeerId, ts: i64, seq: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&encode_i64_order_preserving(account.get()));
    key[8..16].copy_from_slice(&encode_i64_order_preserving(peer.get()));
    key[16..24].copy_from_slice(&encode_i64_order_preserving(ts));
    key[24..32].copy_from_slice(&seq.to_be_bytes());
    key
}

fn decode_u64_tail(key: &[u8; 32]) -> u64 {
    let tail: [u8; 8] = [
        key[24], key[25], key[26], key[27], key[28], key[29], key[30], key[31],
    ];
    u64::from_be_bytes(tail)
}
