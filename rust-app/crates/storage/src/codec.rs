//! Zero-copy `rkyv` codecs and thresholded `LZ4` packing (`>= 128 B`, `>= 16 B` savings).

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    AccountId, EntityKind, EntitySpan, FullMsgId, MediaAttachmentKind, MediaMeta, MessageRecord,
    MsgFlags, MsgId, OnlineSession, PeerId, ReactionCount, RegexFilterSpec, TopicId, WatcherEvent,
    WatcherEventKind,
};
use rkyv::api::high::HighValidator;
use rkyv::bytecheck::CheckBytes;
use rkyv::de::pooling::Pool;
use rkyv::rancor::{Error as RkyvError, Strategy};
use rkyv::util::AlignedVec;
use rkyv::{Archive, Deserialize, Serialize};
use smallvec::SmallVec;

use crate::error::StorageError;

/// Minimum serialized size in bytes before attempting `LZ4` compression (`kPackMinBytes`).
pub const PACK_MIN_BYTES: usize = 128;
/// Minimum compression savings in bytes required to retain `LZ4` form (`kPackMinSavingsBytes`).
pub const PACK_MIN_SAVINGS_BYTES: usize = 16;
/// Hard uncompressed payload cap guarding against corrupted decompression headers (`16 MiB`).
pub const MAX_PACKED_UNCOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

const CODEC_TAG_RAW: u8 = 0x00;
const CODEC_TAG_LZ4_PREPENDED: u8 = 0x01;

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredEntitySpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) kind_tag: u8,
    pub(crate) payload: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredReactionCount {
    pub(crate) emoji: String,
    pub(crate) count: u32,
    pub(crate) chosen_by_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredMediaMeta {
    pub(crate) kind_tag: u8,
    pub(crate) file_name: Option<String>,
    pub(crate) size_bytes: Option<u64>,
    pub(crate) mime_type: Option<String>,
    pub(crate) duration_secs: Option<u32>,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) waveform: Option<Vec<u8>>,
    pub(crate) webpage_title: Option<String>,
    pub(crate) webpage_description: Option<String>,
    pub(crate) webpage_url: Option<String>,
    pub(crate) album_group_id: Option<i64>,
    pub(crate) thumbnail_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredMessageRecord {
    pub(crate) peer_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) topic_id: i32,
    pub(crate) sender_id: i64,
    pub(crate) sender_name: String,
    pub(crate) reply_to: Option<i64>,
    pub(crate) date_unix: i64,
    pub(crate) edit_date_unix: Option<i64>,
    pub(crate) flags_bits: u32,
    pub(crate) text: String,
    pub(crate) entities: Vec<StoredEntitySpan>,
    pub(crate) reactions: Vec<StoredReactionCount>,
    pub(crate) media: Option<StoredMediaMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredWatcherEvent {
    pub(crate) sequence_id: u64,
    pub(crate) account_id: i64,
    pub(crate) dialog_id: i64,
    pub(crate) kind_tag: u8,
    pub(crate) timestamp_unix: i64,
    pub(crate) old_value: String,
    pub(crate) new_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredOnlineSession {
    pub(crate) sequence_id: u64,
    pub(crate) account_id: i64,
    pub(crate) peer_id: i64,
    pub(crate) start_unix: i64,
    pub(crate) end_unix: Option<i64>,
    pub(crate) start_known: bool,
    pub(crate) end_known: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredRegexFilter {
    pub(crate) id: u64,
    pub(crate) dialog_scope: Option<i64>,
    pub(crate) pattern: String,
    pub(crate) case_insensitive: bool,
    pub(crate) reversed: bool,
    pub(crate) enabled: bool,
    pub(crate) excluded_dialogs: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Archive, Serialize, Deserialize)]
pub(crate) struct StoredFilterTable {
    pub(crate) filters: Vec<StoredRegexFilter>,
}

/// Encodes `payload` with `LZ4` only when `payload.len() >= 128` and savings are `>= 16 B`.
pub(crate) fn pack_payload(raw: &[u8]) -> Vec<u8> {
    if raw.len() >= PACK_MIN_BYTES {
        let compressed = lz4_flex::block::compress_prepend_size(raw);
        let packed_len = 1_usize.saturating_add(compressed.len());
        if raw.len().saturating_sub(packed_len) >= PACK_MIN_SAVINGS_BYTES {
            let mut out = Vec::with_capacity(packed_len);
            out.push(CODEC_TAG_LZ4_PREPENDED);
            out.extend_from_slice(&compressed);
            return out;
        }
    }

    let mut out = Vec::with_capacity(1_usize.saturating_add(raw.len()));
    out.push(CODEC_TAG_RAW);
    out.extend_from_slice(raw);
    out
}

/// Unpacks a payload framed by [`pack_payload`], enforcing [`MAX_PACKED_UNCOMPRESSED_BYTES`].
pub(crate) fn unpack_payload(framed: &[u8]) -> Result<Vec<u8>, StorageError> {
    let Some((&tag, body)) = framed.split_first() else {
        return Err(StorageError::Codec {
            reason: "empty storage record frame",
        });
    };

    match tag {
        CODEC_TAG_RAW => Ok(body.to_vec()),
        CODEC_TAG_LZ4_PREPENDED => {
            let Some(header_bytes) = body.get(..4) else {
                return Err(StorageError::Codec {
                    reason: "truncated LZ4 uncompressed size header",
                });
            };
            let header: [u8; 4] = header_bytes.try_into().map_err(|_| StorageError::Codec {
                reason: "invalid LZ4 size prefix",
            })?;
            let declared_len =
                usize::try_from(u32::from_le_bytes(header)).map_err(|_| StorageError::Codec {
                    reason: "LZ4 uncompressed size overflows usize",
                })?;
            if declared_len > MAX_PACKED_UNCOMPRESSED_BYTES {
                return Err(StorageError::Oversized {
                    field: "packed_archive_record",
                    actual: u64::try_from(declared_len).unwrap_or(u64::MAX),
                    limit: u64::try_from(MAX_PACKED_UNCOMPRESSED_BYTES).unwrap_or(u64::MAX),
                });
            }
            lz4_flex::block::decompress_size_prepended(body).map_err(|_| StorageError::Codec {
                reason: "LZ4 block decompression failed",
            })
        }
        _ => Err(StorageError::Codec {
            reason: "unknown compression framing tag",
        }),
    }
}

fn from_aligned_rkyv<T>(bytes: &[u8], reason: &'static str) -> Result<T, StorageError>
where
    T: Archive,
    T::Archived: for<'a> CheckBytes<HighValidator<'a, RkyvError>>
        + Deserialize<T, Strategy<Pool, RkyvError>>,
{
    if bytes
        .as_ptr()
        .align_offset(core::mem::align_of::<T::Archived>())
        == 0
    {
        rkyv::from_bytes::<T, RkyvError>(bytes).map_err(|_| StorageError::Codec { reason })
    } else {
        let mut aligned = AlignedVec::<16>::with_capacity(bytes.len());
        aligned.extend_from_slice(bytes);
        rkyv::from_bytes::<T, RkyvError>(aligned.as_slice())
            .map_err(|_| StorageError::Codec { reason })
    }
}

pub(crate) fn pack_message_record(record: &MessageRecord) -> Result<Vec<u8>, StorageError> {
    let stored = StoredMessageRecord::try_from_domain(record)?;
    let bytes = rkyv::to_bytes::<RkyvError>(&stored).map_err(|_| StorageError::Codec {
        reason: "rkyv serialization failed for MessageRecord",
    })?;
    Ok(pack_payload(&bytes))
}

/// Unpacks and deserializes an archive `MessageRecord` safely across unaligned buffers.
pub(crate) fn unpack_message_record(framed: &[u8]) -> Result<MessageRecord, StorageError> {
    let unpacked = unpack_payload(framed)?;
    let stored: StoredMessageRecord = from_aligned_rkyv(
        &unpacked,
        "rkyv bytecheck/deserialization failed for MessageRecord",
    )?;
    stored.try_into_domain()
}

pub(crate) fn pack_watcher_event(event: &WatcherEvent) -> Result<Vec<u8>, StorageError> {
    let stored = StoredWatcherEvent {
        sequence_id: event.sequence_id,
        account_id: event.account.get(),
        dialog_id: event.dialog.get(),
        kind_tag: encode_watch_kind(event.kind),
        timestamp_unix: event.timestamp_unix,
        old_value: event.old_value.to_string(),
        new_value: event.new_value.to_string(),
    };
    let bytes = rkyv::to_bytes::<RkyvError>(&stored).map_err(|_| StorageError::Codec {
        reason: "rkyv serialization failed for WatcherEvent",
    })?;
    Ok(pack_payload(&bytes))
}

pub(crate) fn unpack_watcher_event(framed: &[u8]) -> Result<WatcherEvent, StorageError> {
    let unpacked = unpack_payload(framed)?;
    let stored: StoredWatcherEvent = from_aligned_rkyv(
        &unpacked,
        "rkyv bytecheck/deserialization failed for WatcherEvent",
    )?;
    Ok(WatcherEvent {
        sequence_id: stored.sequence_id,
        account: AccountId::try_new(stored.account_id)?,
        dialog: PeerId::try_new(stored.dialog_id)?,
        kind: decode_watch_kind(stored.kind_tag)?,
        timestamp_unix: stored.timestamp_unix,
        old_value: CompactString::from(stored.old_value),
        new_value: CompactString::from(stored.new_value),
    })
}

pub(crate) fn pack_online_session(session: &OnlineSession) -> Result<Vec<u8>, StorageError> {
    let stored = StoredOnlineSession {
        sequence_id: session.sequence_id,
        account_id: session.account.get(),
        peer_id: session.peer.get(),
        start_unix: session.start_unix,
        end_unix: session.end_unix,
        start_known: session.start_known,
        end_known: session.end_known,
    };
    let bytes = rkyv::to_bytes::<RkyvError>(&stored).map_err(|_| StorageError::Codec {
        reason: "rkyv serialization failed for OnlineSession",
    })?;
    Ok(bytes.to_vec())
}

pub(crate) fn unpack_online_session(bytes: &[u8]) -> Result<OnlineSession, StorageError> {
    let stored: StoredOnlineSession = from_aligned_rkyv(
        bytes,
        "rkyv bytecheck/deserialization failed for OnlineSession",
    )?;
    Ok(OnlineSession {
        sequence_id: stored.sequence_id,
        account: AccountId::try_new(stored.account_id)?,
        peer: PeerId::try_new(stored.peer_id)?,
        start_unix: stored.start_unix,
        end_unix: stored.end_unix,
        start_known: stored.start_known,
        end_known: stored.end_known,
    })
}

pub(crate) fn pack_filter_table(filters: &[RegexFilterSpec]) -> Result<Vec<u8>, StorageError> {
    let stored = StoredFilterTable {
        filters: filters
            .iter()
            .map(|f| StoredRegexFilter {
                id: f.id,
                dialog_scope: f.dialog_scope.map(PeerId::get),
                pattern: f.pattern.clone(),
                case_insensitive: f.case_insensitive,
                reversed: f.reversed,
                enabled: f.enabled,
                excluded_dialogs: f.excluded_dialogs.iter().map(|p| p.get()).collect(),
            })
            .collect(),
    };
    let bytes = rkyv::to_bytes::<RkyvError>(&stored).map_err(|_| StorageError::Codec {
        reason: "rkyv serialization failed for RegexFilterSpec table",
    })?;
    Ok(pack_payload(&bytes))
}

pub(crate) fn unpack_filter_table(framed: &[u8]) -> Result<Vec<RegexFilterSpec>, StorageError> {
    let unpacked = unpack_payload(framed)?;
    let stored: StoredFilterTable = from_aligned_rkyv(
        &unpacked,
        "rkyv bytecheck/deserialization failed for RegexFilterSpec table",
    )?;
    stored
        .filters
        .into_iter()
        .map(|f| {
            let dialog_scope = f.dialog_scope.map(PeerId::try_new).transpose()?;
            let excluded_dialogs = f
                .excluded_dialogs
                .into_iter()
                .map(PeerId::try_new)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(RegexFilterSpec {
                id: f.id,
                dialog_scope,
                pattern: f.pattern,
                case_insensitive: f.case_insensitive,
                reversed: f.reversed,
                enabled: f.enabled,
                excluded_dialogs,
            })
        })
        .collect()
}

impl StoredMessageRecord {
    fn try_from_domain(record: &MessageRecord) -> Result<Self, StorageError> {
        let entities = record
            .entities
            .iter()
            .map(|span| {
                let start = u32::try_from(span.start).map_err(|_| StorageError::Oversized {
                    field: "entity_start",
                    actual: u64::try_from(span.start).unwrap_or(u64::MAX),
                    limit: u64::from(u32::MAX),
                })?;
                let end = u32::try_from(span.end).map_err(|_| StorageError::Oversized {
                    field: "entity_end",
                    actual: u64::try_from(span.end).unwrap_or(u64::MAX),
                    limit: u64::from(u32::MAX),
                })?;
                Ok(StoredEntitySpan {
                    start,
                    end,
                    kind_tag: encode_entity_kind(span.kind),
                    payload: span.payload.as_ref().map(ToString::to_string),
                })
            })
            .collect::<Result<Vec<_>, StorageError>>()?;

        let reactions = record
            .reactions
            .iter()
            .map(|r| StoredReactionCount {
                emoji: r.emoji.to_string(),
                count: r.count,
                chosen_by_me: r.chosen_by_me,
            })
            .collect();

        let media = record.media.as_ref().map(|m| StoredMediaMeta {
            kind_tag: encode_media_kind(m.kind),
            file_name: m.file_name.as_ref().map(ToString::to_string),
            size_bytes: m.size_bytes,
            mime_type: m.mime_type.as_ref().map(ToString::to_string),
            duration_secs: m.duration_secs,
            width: m.width,
            height: m.height,
            waveform: m.waveform.clone(),
            webpage_title: m.webpage_title.as_ref().map(ToString::to_string),
            webpage_description: m.webpage_description.as_ref().map(ToString::to_string),
            webpage_url: m.webpage_url.clone(),
            album_group_id: m.album_group_id,
            thumbnail_bytes: m.thumbnail_bytes.as_ref().map(|b| b.to_vec()),
        });

        Ok(Self {
            peer_id: record.id.peer.get(),
            msg_id: record.id.msg.get(),
            topic_id: record.topic.get(),
            sender_id: record.sender.get(),
            sender_name: record.sender_name.to_string(),
            reply_to: record.reply_to.map(MsgId::get),
            date_unix: record.date_unix,
            edit_date_unix: record.edit_date_unix,
            flags_bits: record.flags.bits(),
            text: record.text.to_string(),
            entities,
            reactions,
            media,
        })
    }

    fn try_into_domain(self) -> Result<MessageRecord, StorageError> {
        let peer = PeerId::try_new(self.peer_id)?;
        let msg = MsgId::try_new(self.msg_id)?;
        let topic = TopicId::try_new(self.topic_id)?;
        let sender = PeerId::try_new(self.sender_id)?;
        let reply_to = self.reply_to.map(MsgId::try_new).transpose()?;

        let entities = self
            .entities
            .into_iter()
            .map(|e| {
                let start = usize::try_from(e.start).map_err(|_| StorageError::Codec {
                    reason: "entity start overflows usize",
                })?;
                let end = usize::try_from(e.end).map_err(|_| StorageError::Codec {
                    reason: "entity end overflows usize",
                })?;
                Ok(EntitySpan {
                    start,
                    end,
                    kind: decode_entity_kind(e.kind_tag)?,
                    payload: e.payload.map(CompactString::from),
                })
            })
            .collect::<Result<Vec<_>, StorageError>>()?;

        let reactions = self
            .reactions
            .into_iter()
            .map(|r| ReactionCount {
                emoji: CompactString::from(r.emoji),
                count: r.count,
                chosen_by_me: r.chosen_by_me,
            })
            .collect::<Vec<_>>();

        let media = self
            .media
            .map(|m| {
                Ok::<_, StorageError>(MediaMeta {
                    kind: decode_media_kind(m.kind_tag)?,
                    file_name: m.file_name.map(CompactString::from),
                    size_bytes: m.size_bytes,
                    mime_type: m.mime_type.map(CompactString::from),
                    duration_secs: m.duration_secs,
                    width: m.width,
                    height: m.height,
                    waveform: m.waveform,
                    webpage_title: m.webpage_title.map(CompactString::from),
                    webpage_description: m.webpage_description.map(CompactString::from),
                    webpage_url: m.webpage_url,
                    album_group_id: m.album_group_id,
                    thumbnail_bytes: m.thumbnail_bytes.map(Bytes::from),
                })
            })
            .transpose()?;

        Ok(MessageRecord {
            id: FullMsgId::new(peer, msg),
            topic,
            sender,
            sender_name: CompactString::from(self.sender_name),
            reply_to,
            date_unix: self.date_unix,
            edit_date_unix: self.edit_date_unix,
            flags: MsgFlags::from_bits_truncate(self.flags_bits),
            text: CompactString::from(self.text),
            entities: SmallVec::from_vec(entities),
            reactions: SmallVec::from_vec(reactions),
            media,
        })
    }
}

const fn encode_media_kind(kind: MediaAttachmentKind) -> u8 {
    match kind {
        MediaAttachmentKind::Photo => 1,
        MediaAttachmentKind::Video => 2,
        MediaAttachmentKind::Voice => 3,
        MediaAttachmentKind::VideoNote => 4,
        MediaAttachmentKind::Sticker => 5,
        MediaAttachmentKind::Document => 6,
        MediaAttachmentKind::WebPage => 7,
        _ => 0,
    }
}

const fn decode_media_kind(tag: u8) -> Result<MediaAttachmentKind, StorageError> {
    match tag {
        1 => Ok(MediaAttachmentKind::Photo),
        2 => Ok(MediaAttachmentKind::Video),
        3 => Ok(MediaAttachmentKind::Voice),
        4 => Ok(MediaAttachmentKind::VideoNote),
        5 => Ok(MediaAttachmentKind::Sticker),
        6 => Ok(MediaAttachmentKind::Document),
        7 => Ok(MediaAttachmentKind::WebPage),
        _ => Err(StorageError::Codec {
            reason: "unknown MediaAttachmentKind tag",
        }),
    }
}

const fn encode_entity_kind(kind: EntityKind) -> u8 {
    match kind {
        EntityKind::Bold => 1,
        EntityKind::Italic => 2,
        EntityKind::Underline => 3,
        EntityKind::Strike => 4,
        EntityKind::Spoiler => 5,
        EntityKind::Code => 6,
        EntityKind::Pre => 7,
        EntityKind::Blockquote => 8,
        EntityKind::CollapsibleBlockquote => 9,
        EntityKind::Url => 10,
        EntityKind::TextUrl => 11,
        EntityKind::Mention => 12,
        EntityKind::MentionName => 13,
        EntityKind::CustomEmoji => 14,
        EntityKind::FormattedDate => 15,
        _ => 0,
    }
}

const fn decode_entity_kind(tag: u8) -> Result<EntityKind, StorageError> {
    match tag {
        1 => Ok(EntityKind::Bold),
        2 => Ok(EntityKind::Italic),
        3 => Ok(EntityKind::Underline),
        4 => Ok(EntityKind::Strike),
        5 => Ok(EntityKind::Spoiler),
        6 => Ok(EntityKind::Code),
        7 => Ok(EntityKind::Pre),
        8 => Ok(EntityKind::Blockquote),
        9 => Ok(EntityKind::CollapsibleBlockquote),
        10 => Ok(EntityKind::Url),
        11 => Ok(EntityKind::TextUrl),
        12 => Ok(EntityKind::Mention),
        13 => Ok(EntityKind::MentionName),
        14 => Ok(EntityKind::CustomEmoji),
        15 => Ok(EntityKind::FormattedDate),
        _ => Err(StorageError::Codec {
            reason: "unknown entity kind tag",
        }),
    }
}

const fn encode_watch_kind(kind: WatcherEventKind) -> u8 {
    match kind {
        WatcherEventKind::GiftSent => 1,
        WatcherEventKind::GiftReceived => 2,
        WatcherEventKind::NameChanged => 3,
        WatcherEventKind::UsernameChanged => 4,
        WatcherEventKind::PhotoUpdated => 5,
        WatcherEventKind::ReactionsChanged => 6,
        WatcherEventKind::MessageEdited => 7,
        _ => 0,
    }
}

const fn decode_watch_kind(tag: u8) -> Result<WatcherEventKind, StorageError> {
    match tag {
        1 => Ok(WatcherEventKind::GiftSent),
        2 => Ok(WatcherEventKind::GiftReceived),
        3 => Ok(WatcherEventKind::NameChanged),
        4 => Ok(WatcherEventKind::UsernameChanged),
        5 => Ok(WatcherEventKind::PhotoUpdated),
        6 => Ok(WatcherEventKind::ReactionsChanged),
        7 => Ok(WatcherEventKind::MessageEdited),
        _ => Err(StorageError::Codec {
            reason: "unknown WatcherEventKind tag",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_enforces_min_size_savings_and_bomb_guard() {
        let small = vec![b'A'; 64];
        let packed_small = pack_payload(&small);
        assert_eq!(
            packed_small.first().copied(),
            Some(CODEC_TAG_RAW),
            "payloads < 128 B must not be LZ4-packed"
        );
        assert_eq!(
            unpack_payload(&packed_small).expect("unpack small raw"),
            small,
            "raw unpack mismatch"
        );

        let compressible = vec![b'Z'; 512];
        let packed_lz4 = pack_payload(&compressible);
        assert_eq!(
            packed_lz4.first().copied(),
            Some(CODEC_TAG_LZ4_PREPENDED),
            "compressible payload >= 128 B saving >= 16 B must use LZ4 framing"
        );
        assert!(
            packed_lz4.len() <= compressible.len() - PACK_MIN_SAVINGS_BYTES,
            "LZ4 payload must honor savings threshold"
        );
        assert_eq!(
            unpack_payload(&packed_lz4).expect("unpack lz4"),
            compressible,
            "LZ4 unpack mismatch"
        );

        let mut bomb = vec![CODEC_TAG_LZ4_PREPENDED];
        let oversized_len = u32::try_from(MAX_PACKED_UNCOMPRESSED_BYTES + 1).expect("fits u32");
        bomb.extend_from_slice(&oversized_len.to_le_bytes());
        bomb.extend_from_slice(&[0_u8; 8]);
        assert!(
            matches!(unpack_payload(&bomb), Err(StorageError::Oversized { .. })),
            "declared decompressed size > 16 MiB must fail before allocation"
        );
    }

    #[test]
    fn message_record_zero_copy_rkyv_access_roundtrip() {
        let peer = PeerId::try_new(123).expect("peer");
        let record = MessageRecord {
            id: FullMsgId::new(peer, MsgId::try_new(99).expect("msg")),
            topic: TopicId::NONE,
            sender: peer,
            sender_name: CompactString::from("Alice"),
            reply_to: None,
            date_unix: 1_700_000_000,
            edit_date_unix: None,
            flags: MsgFlags::DELETED,
            text: CompactString::from("Zero-copy rkyv archive text check"),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            media: Some(MediaMeta {
                kind: MediaAttachmentKind::Voice,
                file_name: Some(CompactString::from("voice.ogg")),
                size_bytes: Some(4096),
                mime_type: Some(CompactString::from("audio/ogg")),
                duration_secs: Some(14),
                width: None,
                height: None,
                waveform: Some(vec![1, 5, 12, 31]),
                webpage_title: None,
                webpage_description: None,
                webpage_url: None,
                album_group_id: None,
                thumbnail_bytes: Some(Bytes::from_static(&[0xFF, 0xD8, 0xFF])),
            }),
        };

        let packed = pack_message_record(&record).expect("pack record");
        let unpacked = unpack_payload(&packed).expect("unpack payload");
        let mut aligned = AlignedVec::<16>::with_capacity(unpacked.len());
        aligned.extend_from_slice(&unpacked);
        let archived = rkyv::access::<ArchivedStoredMessageRecord, RkyvError>(aligned.as_slice())
            .expect("validate archived MessageRecord via bytecheck");
        assert_eq!(
            archived.text.as_str(),
            "Zero-copy rkyv archive text check",
            "zero-copy archived text view mismatch"
        );
        assert_eq!(
            unpack_message_record(&packed).expect("full roundtrip"),
            record,
            "domain MessageRecord roundtrip mismatch"
        );

        let session = OnlineSession {
            sequence_id: 7,
            account: AccountId::try_new(1).expect("account"),
            peer,
            start_unix: 1_700_000_000,
            end_unix: Some(1_700_000_010),
            start_known: true,
            end_known: true,
        };
        let encoded_session = pack_online_session(&session).expect("pack online session");
        let mut unaligned = Vec::with_capacity(encoded_session.len() + 1);
        unaligned.push(0_u8);
        unaligned.extend_from_slice(&encoded_session);
        assert_eq!(
            unpack_online_session(&unaligned[1..])
                .expect("decode from 1-byte shifted unaligned slice"),
            session,
            "unaligned slice OnlineSession decoding mismatch"
        );
    }
}
