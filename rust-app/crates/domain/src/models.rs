//! Pure Telegram and `LuxuryGram` domain models (accounts, auth, folders, watcher, filters, messages).

use bitflags::bitflags;
use compact_str::CompactString;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::features::MediaMeta;
use crate::ids::{AccountId, DcId, MsgId, PeerId, SessionKeyId, TopicId};
use crate::settings::MsgFlags;

/// Network power state for an individual account (`feat/network-speed-poweroff`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AccountNetworkPower {
    /// Connections active normally.
    #[default]
    Online,
    /// Account explicitly turned off (`Account turned off`); queued actions wait until resumed.
    PoweredOff,
}

/// Account profile summary across multi-account slots (max 100 standard / 200 premium).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountProfile {
    /// Positive Telegram user ID.
    pub id: AccountId,
    /// Local storage key name (`"data"` or `-key <name>`).
    pub session_key: SessionKeyId,
    /// Display name.
    pub display_name: CompactString,
    /// Optional `@username` without leading `@`.
    pub username: Option<CompactString>,
    /// Masked phone string safe for UI display (`+1 *** **90`).
    pub phone_masked: CompactString,
    /// Whether this account currently holds Telegram Premium.
    pub is_premium: bool,
    /// Home datacenter ID.
    pub home_dc: DcId,
    /// Total unread message badge count.
    pub unread_count: u32,
    /// Network power-off state.
    pub network_power: AccountNetworkPower,
}

/// Authentication onboarding state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AuthState {
    /// Signed out; onboarding can start QR or Phone login.
    LoggedOut,
    /// QR login token exported (`tg://login?token=...`).
    QrTokenPending {
        /// Base64url login URL ready for QR encoding.
        login_url: String,
        /// Unix timestamp when current token expires.
        expires_at_unix: i64,
    },
    /// Waiting for user phone number input.
    AwaitingPhone,
    /// Waiting for OTP verification code sent by Telegram.
    AwaitingCode {
        /// Masked phone target.
        phone_masked: CompactString,
        /// Expected OTP digit count (`5` typical).
        code_length: u8,
    },
    /// Cloud 2FA SRP password required.
    AwaitingPassword {
        /// Optional password hint configured by user.
        hint: Option<CompactString>,
    },
    /// Signed in and ready.
    Authorized {
        /// Active user ID.
        account: AccountId,
    },
    /// Local passcode lock screen engaged.
    Locked,
}

/// Built-in and custom folder icon classifications (`FilterIcon`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FolderIcon {
    /// "All Chats" synthetic tab.
    #[default]
    All,
    /// Private chats / Contacts.
    Contacts,
    /// Basic groups & supergroups.
    Groups,
    /// Broadcast channels.
    Channels,
    /// Bots.
    Bots,
    /// Unread filter.
    Unread,
    /// Custom user folder icon.
    Custom(u32),
}

bitflags! {
    /// Cloud folder filter inclusion flags matching Telegram `DialogFilter` (`Layer 233`).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct DialogFilterFlags: u16 {
        /// Include address-book contacts (`contacts`).
        const CONTACTS = 1 << 0;
        /// Include non-contact users (`non_contacts`).
        const NON_CONTACTS = 1 << 1;
        /// Include basic groups and supergroups (`groups`).
        const GROUPS = 1 << 2;
        /// Include broadcast channels (`broadcasts`).
        const BROADCASTS = 1 << 3;
        /// Include bots (`bots`).
        const BOTS = 1 << 4;
        /// Exclude muted dialogs (`exclude_muted`).
        const EXCLUDE_MUTED = 1 << 5;
        /// Exclude already-read dialogs (`exclude_read`).
        const EXCLUDE_READ = 1 << 6;
        /// Exclude archived dialogs (`exclude_archived`).
        const EXCLUDE_ARCHIVED = 1 << 7;
    }
}

/// Telegram chat folder specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSpec {
    /// Cloud folder filter ID (`0` = All Chats).
    pub id: i32,
    /// Folder tab title.
    pub title: CompactString,
    /// Folder icon variant.
    pub icon: FolderIcon,
    /// Total unread messages matching this folder.
    pub unread_count: u32,
    /// Whether any matching dialog with unread messages is unmuted (red vs grey badge).
    #[serde(default)]
    pub has_unmuted_unread: bool,
    /// Telegram filter category/exclusion flags.
    #[serde(default)]
    pub flags: DialogFilterFlags,
    /// Pinned explicit peers inside this folder.
    #[serde(default)]
    pub pinned_peers: Vec<PeerId>,
    /// Included explicit peers.
    pub include_peers: Vec<PeerId>,
    /// Excluded explicit peers.
    pub exclude_peers: Vec<PeerId>,
    /// Optional Telegram folder badge color index (`0..=6`).
    #[serde(default)]
    pub color_id: Option<i32>,
}

/// Watch event classification (`WatchKind` 1..=7 matching `luxury/data/entities.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum WatcherEventKind {
    /// Gift sent (`WatchKind = 1`).
    GiftSent,
    /// Gift received (`WatchKind = 2`).
    GiftReceived,
    /// Display name changed (`WatchKind = 3`).
    NameChanged,
    /// Username changed (`WatchKind = 4`).
    UsernameChanged,
    /// Profile photo updated (`WatchKind = 5`).
    PhotoUpdated,
    /// Message reactions changed (`WatchKind = 6`).
    ReactionsChanged,
    /// Message edited (`WatchKind = 7`).
    MessageEdited,
}

/// Recorded Watcher profile/message/gift change event (capped at 200 per peer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatcherEvent {
    /// Monotonic local sequence key preserving same-second ordering (`fakeId`).
    pub sequence_id: u64,
    /// Owning account ID.
    pub account: AccountId,
    /// Target dialog/peer ID.
    pub dialog: PeerId,
    /// Event kind.
    pub kind: WatcherEventKind,
    /// Server-side or observed Unix timestamp (seconds).
    pub timestamp_unix: i64,
    /// Previous value summary (e.g., old name or pre-edit snippet).
    pub old_value: CompactString,
    /// New value summary.
    pub new_value: CompactString,
}

/// Server-verified online presence interval (`OnlineEvent` capped at 200 per peer).
///
/// Continuity across disconnects/sleep is broken by setting `start_known` / `end_known` to `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineSession {
    /// Monotonic local sequence key (`fakeId`).
    pub sequence_id: u64,
    /// Owning account ID.
    pub account: AccountId,
    /// Observed user peer ID.
    pub peer: PeerId,
    /// Session start Unix timestamp (seconds), when observed online.
    pub start_unix: i64,
    /// Session end Unix timestamp (seconds), `None` while still online or severed by disconnect.
    pub end_unix: Option<i64>,
    /// Whether start boundary was observed cleanly (`false` if session already open on connect).
    pub start_known: bool,
    /// Whether end boundary was observed cleanly (`false` if severed by network drop/sleep).
    pub end_known: bool,
}

/// Regex filter specification (`RegexFilter` + `RegexFilterGlobalExclusion`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegexFilterSpec {
    /// Stable filter identifier.
    pub id: u64,
    /// `None` for global shared filter, `Some(peer)` for per-dialog rule.
    pub dialog_scope: Option<PeerId>,
    /// Raw regex pattern string.
    pub pattern: String,
    /// Match case-insensitively (`CASE_INSENSITIVE`).
    pub case_insensitive: bool,
    /// Invert verdict (`reversed` — keep only matching messages).
    pub reversed: bool,
    /// Whether this rule is currently enabled.
    pub enabled: bool,
    /// Global exclusion peer IDs exempted from this rule.
    pub excluded_dialogs: Vec<PeerId>,
}

/// Rich text formatting entity type aligned with Telegram TL entities and GPUI `StyledText`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum EntityKind {
    /// Bold text.
    Bold,
    /// Italic text.
    Italic,
    /// Underlined text.
    Underline,
    /// Strikethrough text.
    Strike,
    /// Click-to-reveal spoiler.
    Spoiler,
    /// Inline monospace code.
    Code,
    /// Fenced preformatted code block.
    Pre,
    /// Standard blockquote.
    Blockquote,
    /// Collapsible blockquote.
    CollapsibleBlockquote,
    /// Bare URL link.
    Url,
    /// Hyperlinked label (`textUrl`).
    TextUrl,
    /// `@username` mention.
    Mention,
    /// Numeric user ID mention (`MentionName` / `@123456`).
    MentionName,
    /// Custom animated/static emoji ID.
    CustomEmoji,
    /// Formatted date/time entity.
    FormattedDate,
}

/// UTF-8 byte-range text span inside a message body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySpan {
    /// Inclusive UTF-8 start byte offset.
    pub start: usize,
    /// Exclusive UTF-8 end byte offset.
    pub end: usize,
    /// Formatting/link category.
    pub kind: EntityKind,
    /// Optional target URL, pre-block language name, or numeric mention/custom-emoji ID.
    pub payload: Option<CompactString>,
}

/// Reaction pill summary attached to a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionCount {
    /// Unicode emoji or `"custom:<id>"`.
    pub emoji: CompactString,
    /// Total reaction count.
    pub count: u32,
    /// Whether the active account selected this reaction.
    pub chosen_by_me: bool,
}

/// Stored message record passed across repository/network boundaries before `SoA` ingestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageRecord {
    /// Globally unique `(peer, msg_id)` pair.
    pub id: crate::ids::FullMsgId,
    /// Owning forum topic (`TopicId::NONE` if root/topicless).
    pub topic: TopicId,
    /// Sender peer ID (or channel peer).
    pub sender: PeerId,
    /// Display name of sender (interned or inline `CompactString`).
    pub sender_name: CompactString,
    /// Reply target message ID, if any.
    pub reply_to: Option<MsgId>,
    /// Unix timestamp in seconds.
    pub date_unix: i64,
    /// Last edit Unix timestamp in seconds, if edited.
    pub edit_date_unix: Option<i64>,
    /// Packed status bitflags.
    pub flags: MsgFlags,
    /// Message text body.
    pub text: CompactString,
    /// Non-overlapping sorted UTF-8 entity spans.
    pub entities: SmallVec<[EntitySpan; 4]>,
    /// Reaction counters.
    pub reactions: SmallVec<[ReactionCount; 4]>,
    /// Optional attachment or webpage preview metadata.
    #[serde(default)]
    pub media: Option<MediaMeta>,
}
