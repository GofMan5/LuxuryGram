//! `SoA` timeline manager, 15-minute message grouping, rekey tracking, and pseudo-reply conversion.

use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use foldhash::HashMap;
use luxurygram_domain::{
    EntitySpan, FilterEpoch, FullMsgId, MediaMeta, MessageChunkSoA, MessageRecord,
    MessageRowSnapshot, MsgFlags, MsgId, PeerId, ToggleState, TopicId, apply_grouping_columns,
    fold_rekey_anchor,
};
use smallvec::SmallVec;

pub use crate::message_details::{
    MAX_DETAILS_FILENAME_CHARS, MediaDetailsInput, MessageDetailsField, MessageDetailsInput,
    MessageDetailsReport, TimestampPrecision, format_calendar_date, format_clock_time,
    format_datetime_with_seconds, format_message_details, user_id_from_pack_id,
};
use crate::timeline_reply::cut_to_max_chars;
pub use crate::timeline_reply::{
    MAX_PSEUDO_REPLY_CHARS, PseudoReplyRequest, PseudoReplyResult, ReplyChatContext,
    ReplyTargetState, pseudo_reply_prefix,
};

/// Controls whether filter-hidden rows are withheld or included in UI snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant filtered visibility toggle"
)]
pub enum FilterDisplayMode {
    /// Omit rows carrying `MsgFlags::FILTERED`.
    HideFiltered,
    /// Include rows carrying `MsgFlags::FILTERED`.
    RevealFiltered,
}

/// Interned sender index table shared across [`TimelineManager`] `SoA` feeds.
#[derive(Debug, Clone, Default)]
pub struct SenderTable {
    slots: HashMap<PeerId, u32>,
    peers: Vec<PeerId>,
}

impl SenderTable {
    /// Returns an existing `u32` slot or interns `peer` as a new contiguous slot.
    ///
    /// # Panics
    ///
    /// Panics only if more than `u32::MAX` distinct senders are interned in one process.
    pub fn intern(&mut self, peer: PeerId) -> u32 {
        if let Some(&slot) = self.slots.get(&peer) {
            return slot;
        }
        let slot = u32::try_from(self.peers.len()).expect("sender slot count fits u32");
        self.peers.push(peer);
        self.slots.insert(peer, slot);
        slot
    }

    /// Resolves an interned slot back to its [`PeerId`].
    pub fn peer(&self, slot: u32) -> Option<PeerId> {
        usize::try_from(slot)
            .ok()
            .and_then(|ix| self.peers.get(ix).copied())
    }
}

#[derive(Debug, Clone, Default)]
struct TimelineFeed {
    chunk: MessageChunkSoA,
    index_by_id: HashMap<FullMsgId, usize>,
}

impl TimelineFeed {
    fn rebuild_index(&mut self) {
        self.index_by_id.clear();
        self.index_by_id.reserve(self.chunk.len());
        for (ix, (&peer, &msg)) in self
            .chunk
            .hot
            .peer_ids
            .iter()
            .zip(self.chunk.hot.msg_ids.iter())
            .enumerate()
        {
            self.index_by_id.insert(FullMsgId::new(peer, msg), ix);
        }
    }
}

/// `SoA` timeline coordinator managing per-chat message columns, 15-min grouping, and `rekeys`.
#[derive(Debug, Clone, Default)]
pub struct TimelineManager {
    senders: SenderTable,
    feeds: HashMap<(PeerId, TopicId), TimelineFeed>,
    pending_rekeys: SmallVec<[(FullMsgId, FullMsgId); 4]>,
}

/// Parameters passed to [`TimelineManager::build_snapshot_rows`].
#[derive(Debug, Clone, Copy)]
pub struct TimelineSnapshotQuery<'a> {
    /// Target dialog peer.
    pub peer: PeerId,
    /// Target forum topic (`TopicId::NONE` for root/non-forum chats).
    pub topic: TopicId,
    /// Clock formatting precision (`Minutes` or `Seconds`).
    pub precision: TimestampPrecision,
    /// Whether filtered rows remain hidden or temporarily revealed.
    pub filter_mode: FilterDisplayMode,
    /// Per-message captured edit revision counters.
    pub revision_counts: &'a HashMap<FullMsgId, u16>,
    /// Inline translated message text map.
    pub translations: &'a HashMap<FullMsgId, CompactString>,
    /// Local timezone offset from UTC in seconds.
    pub utc_offset_seconds: i32,
}

impl TimelineManager {
    /// Creates an empty `SoA` timeline manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or updates a batch of messages into `(peer, topic)` and recomputes grouping.
    ///
    /// Rows are kept sorted oldest-to-newest `(date_unix, msg_id)` and grouped via
    /// [`apply_grouping_columns`] using Telegram's 15-minute (`900 s`) threshold.
    pub fn ingest_messages(
        &mut self,
        peer: PeerId,
        topic: TopicId,
        records: Vec<MessageRecord>,
        utc_offset_seconds: i32,
    ) {
        let feed = self.feeds.entry((peer, topic)).or_default();
        let mut combined = extract_records(&feed.chunk, &self.senders);
        for rec in records {
            if let Some(pos) = combined.iter().position(|existing| existing.id == rec.id) {
                combined[pos] = rec;
            } else {
                combined.push(rec);
            }
        }
        combined.sort_by_key(|rec| (rec.date_unix, rec.id.msg.get()));

        let mut next = MessageChunkSoA::with_capacity(combined.len());
        for rec in combined {
            let slot = self.senders.intern(rec.sender);
            next.push(rec, slot, None);
        }
        next.recompute_grouping(utc_offset_seconds);
        feed.chunk = next;
        feed.rebuild_index();
    }

    /// Rekeys a pending local message `(old)` to its server-assigned `(new)` ID.
    ///
    /// Returns the folded scroll anchor when `anchor` is provided.
    pub fn apply_rekey(
        &mut self,
        peer: PeerId,
        topic: TopicId,
        old: FullMsgId,
        new: FullMsgId,
        anchor: Option<FullMsgId>,
    ) -> Option<FullMsgId> {
        self.pending_rekeys.push((old, new));
        if let Some(feed) = self.feeds.get_mut(&(peer, topic)) {
            feed.chunk.apply_rekeys(&[(old, new)]);
            feed.rebuild_index();
        }
        anchor.map(|id| fold_rekey_anchor(id, &[(old, new)]))
    }

    /// Drains accumulated `(old, new)` ID rekeys since the previous published UI snapshot.
    pub fn drain_rekeys(&mut self) -> Arc<[(FullMsgId, FullMsgId)]> {
        if self.pending_rekeys.is_empty() {
            return Arc::from([]);
        }
        let drained: Vec<_> = self.pending_rekeys.drain(..).collect();
        Arc::from(drained)
    }

    /// Marks an existing message in `(peer, topic)` as deleted by Anti-Recall.
    pub fn mark_deleted(&mut self, peer: PeerId, topic: TopicId, id: FullMsgId) -> bool {
        let Some(feed) = self.feeds.get_mut(&(peer, topic)) else {
            return false;
        };
        let Some(&row) = feed.index_by_id.get(&id) else {
            return false;
        };
        feed.chunk.hot.flags[row].insert(MsgFlags::DELETED);
        true
    }

    /// Updates message text/entities and flags `MsgFlags::EDITED` in place.
    pub fn apply_edit(
        &mut self,
        peer: PeerId,
        topic: TopicId,
        id: FullMsgId,
        new_text: CompactString,
        new_entities: SmallVec<[EntitySpan; 4]>,
        edit_date_unix: i64,
    ) -> Option<MessageRecord> {
        let feed = self.feeds.get_mut(&(peer, topic))?;
        let &row = feed.index_by_id.get(&id)?;
        let prev = row_to_record(&feed.chunk, &self.senders, row)?;
        let payload_ix = usize::try_from(feed.chunk.hot.payload_refs[row]).ok()?;
        feed.chunk.hot.flags[row].insert(MsgFlags::EDITED);
        feed.chunk.cold.texts[payload_ix] = new_text;
        feed.chunk.cold.entities[payload_ix] = new_entities;
        feed.chunk.cold.edit_dates[payload_ix] = Some(edit_date_unix);
        Some(prev)
    }

    /// Updates `MsgFlags::FILTERED` and `FilterEpoch` columns for `(peer, topic)`.
    pub fn apply_filter_verdicts(
        &mut self,
        peer: PeerId,
        topic: TopicId,
        epoch: FilterEpoch,
        verdicts: &[(FullMsgId, bool)],
    ) {
        let Some(feed) = self.feeds.get_mut(&(peer, topic)) else {
            return;
        };
        for &(id, hidden) in verdicts {
            if let Some(&row) = feed.index_by_id.get(&id) {
                feed.chunk.hot.flags[row].set(MsgFlags::FILTERED, hidden);
                feed.chunk.hot.filter_epochs[row] = epoch;
            }
        }
    }

    /// Returns a read-only reference to the `SoA` chunk for `(peer, topic)`.
    pub fn chunk(&self, peer: PeerId, topic: TopicId) -> Option<&MessageChunkSoA> {
        self.feeds.get(&(peer, topic)).map(|f| &f.chunk)
    }

    /// Looks up a single [`MessageRecord`] by `(peer, topic, id)`.
    pub fn get_record(&self, peer: PeerId, topic: TopicId, id: FullMsgId) -> Option<MessageRecord> {
        let feed = self.feeds.get(&(peer, topic))?;
        let &row = feed.index_by_id.get(&id)?;
        row_to_record(&feed.chunk, &self.senders, row)
    }

    /// Projects `SoA` columns into immutable [`MessageRowSnapshot`] rows for GPUI rendering.
    pub fn build_snapshot_rows(
        &self,
        query: &TimelineSnapshotQuery<'_>,
    ) -> Arc<[MessageRowSnapshot]> {
        self.build_snapshot_rows_cached(query, None, None)
    }

    /// Projects `SoA` columns with optional in-memory avatar and inline media thumbnail caches.
    pub(crate) fn build_snapshot_rows_cached(
        &self,
        query: &TimelineSnapshotQuery<'_>,
        avatars: Option<&HashMap<PeerId, Bytes>>,
        media_thumbs: Option<&HashMap<FullMsgId, Bytes>>,
    ) -> Arc<[MessageRowSnapshot]> {
        let Some(feed) = self.feeds.get(&(query.peer, query.topic)) else {
            return Arc::from([]);
        };
        let chunk = &feed.chunk;
        let visible_indices: Vec<usize> = chunk
            .hot
            .flags
            .iter()
            .enumerate()
            .filter_map(|(ix, &flags)| {
                (query.filter_mode == FilterDisplayMode::RevealFiltered
                    || !flags.contains(MsgFlags::FILTERED))
                .then_some(ix)
            })
            .collect();

        let vis_dates: Vec<i64> = visible_indices
            .iter()
            .map(|&ix| chunk.hot.dates[ix])
            .collect();
        let vis_senders: Vec<u32> = visible_indices
            .iter()
            .map(|&ix| chunk.hot.sender_slots[ix])
            .collect();
        let vis_flags: Vec<MsgFlags> = visible_indices
            .iter()
            .map(|&ix| chunk.hot.flags[ix])
            .collect();
        let mut show_dates = vec![false; visible_indices.len()];
        let mut first_group = vec![false; visible_indices.len()];
        apply_grouping_columns(
            &vis_dates,
            &vis_senders,
            &vis_flags,
            &mut show_dates,
            &mut first_group,
            query.utc_offset_seconds,
        );

        let mut rows = Vec::with_capacity(visible_indices.len());
        for (vis_pos, &row_ix) in visible_indices.iter().enumerate() {
            let Some(payload_ix) = usize::try_from(chunk.hot.payload_refs[row_ix]).ok() else {
                continue;
            };
            let full_id = FullMsgId::new(chunk.hot.peer_ids[row_ix], chunk.hot.msg_ids[row_ix]);
            let sender = self
                .senders
                .peer(chunk.hot.sender_slots[row_ix])
                .unwrap_or(query.peer);
            let ts = chunk.hot.dates[row_ix];
            let reply_preview = chunk.cold.reply_tos[payload_ix]
                .and_then(|reply_msg| feed.index_by_id.get(&FullMsgId::new(query.peer, reply_msg)))
                .and_then(|&r_ix| usize::try_from(chunk.hot.payload_refs[r_ix]).ok())
                .map(|r_pay| cut_to_max_chars(&chunk.cold.texts[r_pay], 64));
            let media = chunk
                .cold
                .media_metas
                .get(payload_ix)
                .and_then(Clone::clone);
            let avatar_bytes = avatars.and_then(|map| map.get(&sender).cloned());
            let media_bytes = media_thumbs
                .and_then(|map| map.get(&full_id).cloned())
                .or_else(|| media.as_ref().and_then(|m| m.thumbnail_bytes.clone()));

            rows.push(MessageRowSnapshot {
                id: full_id,
                sender,
                sender_name: chunk.cold.sender_names[payload_ix].clone(),
                time_label: format_clock_time(ts, query.utc_offset_seconds, query.precision),
                date_label: format_calendar_date(ts, query.utc_offset_seconds),
                show_date_header: show_dates[vis_pos],
                first_in_group: first_group[vis_pos],
                flags: chunk.hot.flags[row_ix],
                reply_preview,
                text: chunk.cold.texts[payload_ix].clone(),
                entities: chunk.cold.entities[payload_ix].clone(),
                reactions: chunk.cold.reactions[payload_ix].clone(),
                revision_count: query.revision_counts.get(&full_id).copied().unwrap_or(0),
                translated_text: query.translations.get(&full_id).cloned(),
                media,
                avatar_bytes,
                media_bytes,
            });
        }
        Arc::from(rows)
    }

    /// Locates `(peer, topic, record)` by message ID across `scope_peer` or all loaded feeds.
    #[must_use]
    pub fn find_by_msg_id(
        &self,
        scope_peer: Option<PeerId>,
        msg_id: MsgId,
    ) -> Option<(PeerId, TopicId, MessageRecord)> {
        for (&(peer, topic), feed) in &self.feeds {
            if scope_peer.is_some_and(|target| target != peer) {
                continue;
            }
            let key = FullMsgId::new(peer, msg_id);
            if let Some(&row) = feed.index_by_id.get(&key)
                && let Some(rec) = row_to_record(&feed.chunk, &self.senders, row)
            {
                return Some((peer, topic, rec));
            }
        }
        None
    }

    /// Updates structured attachment metadata on an already-loaded message row.
    pub fn update_media_meta(
        &mut self,
        peer: PeerId,
        topic: TopicId,
        id: FullMsgId,
        media: MediaMeta,
    ) -> bool {
        let Some(feed) = self.feeds.get_mut(&(peer, topic)) else {
            return false;
        };
        let Some(&row) = feed.index_by_id.get(&id) else {
            return false;
        };
        let Ok(payload_ix) = usize::try_from(feed.chunk.hot.payload_refs[row]) else {
            return false;
        };
        if let Some(slot) = feed.chunk.cold.media_metas.get_mut(payload_ix) {
            feed.chunk.hot.flags[row].insert(MsgFlags::HAS_MEDIA);
            *slot = Some(media);
            true
        } else {
            false
        }
    }

    /// Collects visible message IDs inclusively between `start_msg` and `end_msg`.
    #[must_use]
    pub fn select_between(
        &self,
        peer: PeerId,
        topic: TopicId,
        start_msg: MsgId,
        end_msg: MsgId,
        disable_limit: ToggleState,
    ) -> Vec<FullMsgId> {
        const STANDARD_SELECTION_LIMIT: usize = 100;
        let Some(feed) = self.feeds.get(&(peer, topic)) else {
            return Vec::new();
        };
        let lo = start_msg.get().min(end_msg.get());
        let hi = start_msg.get().max(end_msg.get());
        let mut selected = Vec::new();
        for ix in 0..feed.chunk.len() {
            if feed.chunk.hot.flags[ix].contains(MsgFlags::FILTERED) {
                continue;
            }
            let msg = feed.chunk.hot.msg_ids[ix];
            if (lo..=hi).contains(&msg.get()) {
                selected.push(FullMsgId::new(feed.chunk.hot.peer_ids[ix], msg));
                if !disable_limit.is_enabled() && selected.len() >= STANDARD_SELECTION_LIMIT {
                    break;
                }
            }
        }
        selected
    }

    /// Searches messages across a specific dialog or all loaded timelines (case-insensitive).
    pub fn search_loaded(
        &self,
        scope_peer: Option<PeerId>,
        query: &str,
        limit: usize,
    ) -> Vec<FullMsgId> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut matches = Vec::new();
        for (&(peer, _topic), feed) in &self.feeds {
            if scope_peer.is_some_and(|target| target != peer) {
                continue;
            }
            for ix in (0..feed.chunk.len()).rev() {
                if feed.chunk.hot.flags[ix].contains(MsgFlags::FILTERED) {
                    continue;
                }
                if let Some(pay_ix) = usize::try_from(feed.chunk.hot.payload_refs[ix]).ok()
                    && feed.chunk.cold.texts[pay_ix]
                        .to_lowercase()
                        .contains(&needle)
                {
                    matches.push(FullMsgId::new(
                        feed.chunk.hot.peer_ids[ix],
                        feed.chunk.hot.msg_ids[ix],
                    ));
                    if matches.len() >= limit {
                        return matches;
                    }
                }
            }
        }
        matches
    }
}

fn extract_records(chunk: &MessageChunkSoA, senders: &SenderTable) -> Vec<MessageRecord> {
    (0..chunk.len())
        .filter_map(|ix| row_to_record(chunk, senders, ix))
        .collect()
}

fn row_to_record(
    chunk: &MessageChunkSoA,
    senders: &SenderTable,
    row: usize,
) -> Option<MessageRecord> {
    let payload_ix = usize::try_from(chunk.hot.payload_refs.get(row).copied()?).ok()?;
    let peer = *chunk.hot.peer_ids.get(row)?;
    let msg = *chunk.hot.msg_ids.get(row)?;
    Some(MessageRecord {
        id: FullMsgId::new(peer, msg),
        topic: *chunk.hot.topic_ids.get(row)?,
        sender: senders
            .peer(*chunk.hot.sender_slots.get(row)?)
            .unwrap_or(peer),
        sender_name: chunk.cold.sender_names.get(payload_ix)?.clone(),
        reply_to: *chunk.cold.reply_tos.get(payload_ix)?,
        date_unix: *chunk.hot.dates.get(row)?,
        edit_date_unix: *chunk.cold.edit_dates.get(payload_ix)?,
        flags: *chunk.hot.flags.get(row)?,
        text: chunk.cold.texts.get(payload_ix)?.clone(),
        entities: chunk.cold.entities.get(payload_ix)?.clone(),
        reactions: chunk.cold.reactions.get(payload_ix)?.clone(),
        media: chunk.cold.media_metas.get(payload_ix)?.clone(),
    })
}
