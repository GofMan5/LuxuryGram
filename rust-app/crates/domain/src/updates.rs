//! Asynchronous `MTProto` dialog summaries, live update stream events, and media downloads.

use core::fmt;

use bytes::Bytes;
use compact_str::CompactString;
use serde::{Deserialize, Serialize};

use crate::boundary::DialogRowFlags;
use crate::ids::{AccountId, FullMsgId, MsgId, PeerId, TopicId};
use crate::models::MessageRecord;
use crate::settings::ToggleState;

/// Dialog entry fetched from Telegram `messages.getDialogs` via [`crate::TransportPort`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportDialog {
    /// Target dialog peer ID (Bot API convention).
    pub peer: PeerId,
    /// Active forum topic (`TopicId::NONE` for root dialogs).
    pub topic: TopicId,
    /// Resolved chat or user title.
    pub title: CompactString,
    /// Optional `@username` without `@`.
    pub username: Option<CompactString>,
    /// Latest single-line sanitized message snippet.
    pub preview: CompactString,
    /// Timestamp of latest message in Unix seconds.
    pub last_message_unix: i64,
    /// Top message ID in this dialog, if any.
    pub top_message_id: Option<MsgId>,
    /// Server unread message count.
    pub unread_count: u32,
    /// Server unread mention count.
    pub unread_mentions: u32,
    /// Whether dialog is pinned by the user.
    pub is_pinned: bool,
    /// Whether notifications are muted for this dialog.
    pub is_muted: bool,
    /// Whether user peer is currently online.
    pub is_online: bool,
    /// Whether active account has administrator rights in this chat/channel.
    pub admin: ToggleState,
    /// Cloud folder filter IDs containing this dialog.
    pub folder_ids: Vec<i32>,
    /// Peer presence/member status subtitle (`"в сети"`, `"last seen recently"`, `"N members"`).
    #[serde(default)]
    pub status_label: CompactString,
    /// Extended dialog metadata flags (`LAST_OUT`, `LAST_READ`, `IS_CONTACT`, `IS_BOT`, `IS_ARCHIVED`, etc.).
    #[serde(default)]
    pub dialog_flags: DialogRowFlags,
}

impl TransportDialog {
    /// Returns `true` if peer is an address-book contact.
    pub const fn is_contact(&self) -> bool {
        self.dialog_flags.contains(DialogRowFlags::IS_CONTACT)
    }

    /// Returns `true` if peer is a Telegram bot.
    pub const fn is_bot(&self) -> bool {
        self.dialog_flags.contains(DialogRowFlags::IS_BOT)
    }

    /// Returns `true` if dialog is archived (`folder_id == 1`).
    pub const fn is_archived(&self) -> bool {
        self.dialog_flags.contains(DialogRowFlags::IS_ARCHIVED)
    }

    /// Returns `true` if the top message was sent outgoing by the active user.
    pub const fn last_message_out(&self) -> bool {
        self.dialog_flags.contains(DialogRowFlags::LAST_OUT)
    }

    /// Returns `true` if the top outgoing message has been read by the peer.
    pub const fn last_message_read(&self) -> bool {
        self.dialog_flags.contains(DialogRowFlags::LAST_READ)
    }
}

/// Incremental file transfer progress emitted by [`crate::TransportPort::download_media_file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportTransferProgress {
    /// Target message key.
    pub id: FullMsgId,
    /// Bytes received so far.
    pub bytes_done: u64,
    /// Expected total bytes when supplied by Telegram document/photo size metadata.
    pub bytes_total: Option<u64>,
}

/// Downloaded media payload returned by [`crate::TransportPort::download_media_file`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaDownloadOutput {
    /// Target message key.
    pub id: FullMsgId,
    /// Complete zero-copy payload bytes.
    pub bytes: Bytes,
    /// Original filename if known.
    pub file_name: Option<CompactString>,
    /// MIME type if known.
    pub mime_type: Option<CompactString>,
}

impl fmt::Debug for MediaDownloadOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaDownloadOutput")
            .field("id", &self.id)
            .field("byte_len", &self.bytes.len())
            .field("file_name", &self.file_name)
            .field("mime_type", &self.mime_type)
            .finish()
    }
}

/// Typed live events produced by [`crate::TransportPort::subscribe_updates`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum TransportUpdate {
    /// New incoming or outgoing message delivered from the update pump.
    NewMessage {
        /// Account receiving the update.
        account: AccountId,
        /// Mapped domain message record.
        message: MessageRecord,
    },
    /// Existing message edited on server.
    MessageEdited {
        /// Account receiving the update.
        account: AccountId,
        /// Updated message snapshot.
        message: MessageRecord,
    },
    /// Server-side message deletion notice feeding Anti-Recall.
    MessagesDeleted {
        /// Account receiving the update.
        account: AccountId,
        /// Channel/group peer if specified (`None` for private/legacy inbox deletions).
        peer: Option<PeerId>,
        /// Deleted server message IDs.
        msg_ids: Vec<MsgId>,
    },
    /// Peer online/offline presence change feeding Watcher.
    UserStatus {
        /// Account observing the status update.
        account: AccountId,
        /// User peer ID.
        peer: PeerId,
        /// Whether peer is currently online.
        is_online: bool,
        /// Online expiration or `was_online` Unix timestamp in seconds.
        status_unix: i64,
    },
    /// Active peer typing/recording action for dialog & chat header indicators.
    UserTyping {
        /// Account observing the action.
        account: AccountId,
        /// Chat peer ID.
        peer: PeerId,
        /// Forum topic ID if inside a topic.
        topic: TopicId,
        /// Localized/human-readable action hint (`None` when cancelled/idle).
        action_label: Option<CompactString>,
    },
}
