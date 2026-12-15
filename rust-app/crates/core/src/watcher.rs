//! Anti-Recall message preservation, `PresenceTracker`, Watcher 200-cap logs, and Watch Media.

use std::collections::VecDeque;

use compact_str::CompactString;
use foldhash::HashMap;
use luxurygram_domain::{
    AccountId, ArchiveTopicScope, DomainError, FullMsgId, MessageRecord, MsgFlags, OnlineSession,
    PeerId, SpyToggles, TopicId, WatcherEvent, WatcherEventKind,
};

use crate::error::CoreError;
pub use crate::watcher_presence::{
    PresenceTracker, PresenceTransition, SLEEP_GAP_THRESHOLD_SECS, ServerUserStatus,
    TrackingPermission,
};

/// Rolling per-peer cap for Watcher online sessions and profile events (`200`).
pub const MAX_WATCHER_RECORDS_PER_PEER: usize = 200;

/// Maximum simultaneously watched dialogs (`_watchedDialogs` cap = `4096`).
pub const MAX_WATCHED_DIALOGS: usize = 4096;

/// Maximum per-file Watched Media prefetch size (`64 MiB`).
pub const MAX_WATCHED_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum total Watched Media pending/kept storage budget (`2 GiB`).
pub const MAX_WATCHED_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Local passcode screen state used by [`is_message_savable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant passcode lock state"
)]
pub enum PasscodeLockState {
    /// Application is unlocked.
    Unlocked,
    /// Application is behind the local passcode screen.
    Locked,
}

/// Whether a chat is explicitly opted into per-chat Watch Media / Watcher monitoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant dialog watched state"
)]
pub enum WatchedDialogState {
    /// Not explicitly watched.
    NotWatched,
    /// Explicitly watched (overrides global save switches).
    Watched,
}

/// Peer kind classification for `saveForBots` filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant bot peer classifier"
)]
pub enum BotPeerKind {
    /// Human user, group, or channel.
    HumanOrGroup,
    /// Telegram bot user (`saveForBots` gate applies).
    Bot,
}

/// Inputs evaluated by [`is_message_savable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavabilityContext<'a> {
    /// Current local passcode lock state.
    pub lock_state: PasscodeLockState,
    /// Active Spy/Anti-Recall settings mask.
    pub spy: SpyToggles,
    /// Whether this dialog is explicitly watched.
    pub watched: WatchedDialogState,
    /// Whether the peer is a bot.
    pub bot_kind: BotPeerKind,
    /// Message text body (`originalText`).
    pub original_text: &'a str,
    /// Notification fallback text (`notificationText`).
    pub notification_text: &'a str,
}

/// Evaluates whether a deleted or TTL message must be preserved by Anti-Recall.
///
/// Enforces:
/// 1. `saveDeletedMessagesEvenWhenLocked` opt-out while locked;
/// 2. Zero false deletions: rejects items with empty `original_text` AND `notification_text`;
/// 3. Per-chat `Watched` override above global switches;
/// 4. `saveForBots` gate for bot dialogs.
pub const fn is_message_savable(ctx: SavabilityContext<'_>) -> bool {
    if matches!(ctx.lock_state, PasscodeLockState::Locked)
        && !ctx.spy.contains(SpyToggles::SAVE_DELETED_EVEN_WHEN_LOCKED)
    {
        return false;
    }
    if ctx.original_text.is_empty() && ctx.notification_text.is_empty() {
        return false;
    }
    if matches!(ctx.watched, WatchedDialogState::Watched) {
        return true;
    }
    if !ctx.spy.contains(SpyToggles::SAVE_DELETED_MESSAGES) {
        return false;
    }
    if matches!(ctx.bot_kind, BotPeerKind::Bot) && !ctx.spy.contains(SpyToggles::SAVE_FOR_BOTS) {
        return false;
    }
    true
}

/// Returns `true` when a message should appear in profile Shared Media tabs and counts.
///
/// Locally retained deleted messages (`MsgFlags::DELETED`) are always excluded from Shared Media.
pub const fn is_shared_media_visible(flags: MsgFlags) -> bool {
    !flags.contains(MsgFlags::DELETED) && flags.contains(MsgFlags::HAS_MEDIA)
}

/// View-once / timer TTL local retention state after Anti-Recall capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetainedDeletedEntry {
    /// Owning account.
    pub account: AccountId,
    /// Preserved message record with `MsgFlags::DELETED` set.
    pub record: MessageRecord,
    /// Remaining server TTL timestamp cleared to `None` when preserved locally.
    pub ttl_destroy_at: Option<i64>,
    /// Whether view-once media had its TTL cleared on local preservation.
    pub ttl_cleared: bool,
}

/// Watched Media filename builder (`v2_<session>_<dialog>_<msg>_<media>_<nonce>.<ext>`).
pub fn format_watched_media_filename(
    account: AccountId,
    dialog: PeerId,
    msg_id: i64,
    media_id: u64,
    nonce: u64,
    extension: &str,
) -> CompactString {
    let clean_ext = extension.trim_start_matches('.');
    if clean_ext.is_empty() {
        CompactString::from(format!(
            "v2_{}_{}_{}_{}_{}",
            account.get(),
            dialog.get(),
            msg_id,
            media_id,
            nonce
        ))
    } else {
        CompactString::from(format!(
            "v2_{}_{}_{}_{}_{}.{}",
            account.get(),
            dialog.get(),
            msg_id,
            media_id,
            nonce,
            clean_ext
        ))
    }
}

/// Coordinator for Anti-Recall deleted/edited records, `PresenceTracker`, Watcher logs, and Watch Media.
#[derive(Debug, Default)]
pub struct AntiRecallAndWatcher {
    deleted: HashMap<(AccountId, PeerId), Vec<RetainedDeletedEntry>>,
    pending_revisions: HashMap<(AccountId, FullMsgId), Vec<MessageRecord>>,
    trackers: HashMap<(AccountId, PeerId), PresenceTracker>,
    sessions: HashMap<(AccountId, PeerId), VecDeque<OnlineSession>>,
    events: HashMap<(AccountId, PeerId), VecDeque<WatcherEvent>>,
    watched_dialogs: HashMap<(AccountId, PeerId), u64>,
    watched_bytes_total: u64,
    next_sequence_id: u64,
    last_observed_unix: Option<i64>,
}

impl AntiRecallAndWatcher {
    /// Creates an empty Anti-Recall & Watcher coordinator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Retains a deleted or burned TTL message when [`is_message_savable`] passes.
    ///
    /// Clears `ttl_destroy_at` locally and marks `MsgFlags::DELETED`.
    pub fn retain_deleted(
        &mut self,
        account: AccountId,
        mut record: MessageRecord,
        ctx: SavabilityContext<'_>,
        ttl_destroy_at: Option<i64>,
    ) -> Option<RetainedDeletedEntry> {
        if !is_message_savable(ctx) {
            return None;
        }
        let had_ttl = ttl_destroy_at.is_some() || record.flags.contains(MsgFlags::VIEW_ONCE);
        record.flags.insert(MsgFlags::DELETED);
        let entry = RetainedDeletedEntry {
            account,
            record,
            ttl_destroy_at: None,
            ttl_cleared: had_ttl,
        };
        let list = self
            .deleted
            .entry((account, entry.record.id.peer))
            .or_default();
        if !list.iter().any(|item| item.record.id == entry.record.id) {
            list.push(entry.clone());
        }
        Some(entry)
    }

    /// Queries retained deleted messages honoring forum `(topicId = ? OR topicId = 0)`.
    pub fn query_deleted(
        &self,
        account: AccountId,
        dialog: PeerId,
        scope: ArchiveTopicScope,
    ) -> Vec<&RetainedDeletedEntry> {
        let Some(list) = self.deleted.get(&(account, dialog)) else {
            return Vec::new();
        };
        list.iter()
            .filter(|entry| match scope {
                ArchiveTopicScope::AllTopics => true,
                ArchiveTopicScope::TopicWithLegacyFallback(topic) => {
                    entry.record.topic == topic || entry.record.topic == TopicId::NONE
                }
                _ => false,
            })
            .collect()
    }

    /// Clears deleted rows for one forum `topic`, leaving `TopicId::NONE` legacy rows intact.
    pub fn clear_deleted_topic(&mut self, account: AccountId, dialog: PeerId, topic: TopicId) {
        if let Some(list) = self.deleted.get_mut(&(account, dialog)) {
            list.retain(|entry| entry.record.topic != topic);
        }
    }

    /// Synchronously records a pre-edit message snapshot into `PendingRevisions`.
    pub fn record_edit_revision(&mut self, account: AccountId, prior: MessageRecord) {
        self.pending_revisions
            .entry((account, prior.id))
            .or_default()
            .push(prior);
    }

    /// Synchronous probe (`hasRevisions()`) checking pending in-memory edits without blocking on DB.
    pub fn has_pending_revisions(&self, account: AccountId, id: FullMsgId) -> bool {
        self.pending_revisions
            .get(&(account, id))
            .is_some_and(|revs| !revs.is_empty())
    }

    /// Returns captured edit revisions for `(account, id)` newest-first.
    pub fn edit_revisions(&self, account: AccountId, id: FullMsgId) -> Vec<MessageRecord> {
        self.pending_revisions
            .get(&(account, id))
            .map(|revs| revs.iter().rev().cloned().collect())
            .unwrap_or_default()
    }

    /// Checks wall-clock continuity (`now_unix`), breaking all active sessions across sleep or rollback.
    ///
    /// Returns `true` when continuity was broken.
    pub fn check_clock_continuity(&mut self, now_unix: i64) -> bool {
        let jumped = self.last_observed_unix.is_some_and(|prev| {
            now_unix < prev || now_unix.saturating_sub(prev) > SLEEP_GAP_THRESHOLD_SECS
        });
        self.last_observed_unix = Some(now_unix);
        if jumped {
            self.break_continuity_all();
        }
        jumped
    }

    /// Breaks online-session continuity across ALL accounts (disconnect, reset, or system sleep).
    ///
    /// Leaves open sessions with `end_unix = None` and `end_known = false` rather than bridging gaps.
    pub fn break_continuity_all(&mut self) {
        for tracker in self.trackers.values_mut() {
            tracker.reset();
        }
    }

    /// Records a genuine server `MTPUserStatus` observation for `(account, peer)`.
    pub fn observe_server_presence(
        &mut self,
        account: AccountId,
        peer: PeerId,
        status: ServerUserStatus,
        permission: TrackingPermission,
        now_unix: i64,
    ) -> Option<OnlineSession> {
        let _ = self.check_clock_continuity(now_unix);
        let tracker = self.trackers.entry((account, peer)).or_default();
        let transition = tracker.observe(status, permission, now_unix)?;

        match transition {
            PresenceTransition::CameOnline { at_unix } => {
                self.next_sequence_id = self.next_sequence_id.saturating_add(1);
                let session = OnlineSession {
                    sequence_id: self.next_sequence_id,
                    account,
                    peer,
                    start_unix: at_unix,
                    end_unix: None,
                    start_known: true,
                    end_known: false,
                };
                self.push_session(account, peer, session);
                Some(session)
            }
            PresenceTransition::WentOffline { was_online_unix } => {
                let sessions = self.sessions.entry((account, peer)).or_default();
                if let Some(open) = sessions.iter_mut().rev().find(|s| s.end_unix.is_none()) {
                    open.end_unix = Some(was_online_unix);
                    open.end_known = true;
                    return Some(*open);
                }
                self.next_sequence_id = self.next_sequence_id.saturating_add(1);
                let closed = OnlineSession {
                    sequence_id: self.next_sequence_id,
                    account,
                    peer,
                    start_unix: was_online_unix,
                    end_unix: Some(was_online_unix),
                    start_known: false,
                    end_known: true,
                };
                self.push_session(account, peer, closed);
                Some(closed)
            }
        }
    }

    fn push_session(&mut self, account: AccountId, peer: PeerId, session: OnlineSession) {
        let deque = self.sessions.entry((account, peer)).or_default();
        while deque.len() >= MAX_WATCHER_RECORDS_PER_PEER {
            deque.pop_front();
        }
        deque.push_back(session);
    }

    /// Returns stored online sessions for `(account, peer)` newest-first (capped at 200).
    pub fn online_sessions(&self, account: AccountId, peer: PeerId) -> Vec<OnlineSession> {
        self.sessions
            .get(&(account, peer))
            .map(|d| d.iter().rev().copied().collect())
            .unwrap_or_default()
    }

    /// Records a [`WatcherEvent`] (`WatchKind` 1..=7) enforcing same-second order and 200-cap.
    pub fn record_watch_event(
        &mut self,
        account: AccountId,
        dialog: PeerId,
        kind: WatcherEventKind,
        timestamp_unix: i64,
        old_value: CompactString,
        new_value: CompactString,
    ) -> WatcherEvent {
        self.next_sequence_id = self.next_sequence_id.saturating_add(1);
        let event = WatcherEvent {
            sequence_id: self.next_sequence_id,
            account,
            dialog,
            kind,
            timestamp_unix,
            old_value,
            new_value,
        };
        let deque = self.events.entry((account, dialog)).or_default();
        while deque.len() >= MAX_WATCHER_RECORDS_PER_PEER {
            deque.pop_front();
        }
        deque.push_back(event.clone());
        event
    }

    /// Returns stored [`WatcherEvent`]s for `(account, dialog)` newest-first (capped at 200).
    pub fn watch_events(&self, account: AccountId, dialog: PeerId) -> Vec<WatcherEvent> {
        self.events
            .get(&(account, dialog))
            .map(|d| d.iter().rev().cloned().collect())
            .unwrap_or_default()
    }

    /// Enables or disables per-chat Watch Media (`4096` dialog cap) for `(account, dialog)`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] when exceeding [`MAX_WATCHED_DIALOGS`].
    pub fn set_watched_dialog(
        &mut self,
        account: AccountId,
        dialog: PeerId,
        state: WatchedDialogState,
    ) -> Result<(), CoreError> {
        match state {
            WatchedDialogState::Watched => {
                if !self.watched_dialogs.contains_key(&(account, dialog))
                    && self.watched_dialogs.len() >= MAX_WATCHED_DIALOGS
                {
                    return Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                        max: MAX_WATCHED_DIALOGS,
                    }));
                }
                self.watched_dialogs.entry((account, dialog)).or_insert(0);
                Ok(())
            }
            WatchedDialogState::NotWatched => {
                if let Some(bytes) = self.watched_dialogs.remove(&(account, dialog)) {
                    self.watched_bytes_total = self.watched_bytes_total.saturating_sub(bytes);
                }
                Ok(())
            }
        }
    }

    /// Returns whether `(account, dialog)` is currently watched.
    pub fn is_watched(&self, account: AccountId, dialog: PeerId) -> WatchedDialogState {
        if self.watched_dialogs.contains_key(&(account, dialog)) {
            WatchedDialogState::Watched
        } else {
            WatchedDialogState::NotWatched
        }
    }

    /// Checks whether a Watched Media file of `file_bytes` fits inside the `64 MiB` / `2 GiB` quotas.
    pub fn admit_watched_media(
        &mut self,
        account: AccountId,
        dialog: PeerId,
        file_bytes: u64,
    ) -> bool {
        if file_bytes > MAX_WATCHED_FILE_BYTES
            || self.watched_bytes_total.saturating_add(file_bytes) > MAX_WATCHED_TOTAL_BYTES
        {
            return false;
        }
        let Some(entry) = self.watched_dialogs.get_mut(&(account, dialog)) else {
            return false;
        };
        *entry = entry.saturating_add(file_bytes);
        self.watched_bytes_total = self.watched_bytes_total.saturating_add(file_bytes);
        true
    }
}
