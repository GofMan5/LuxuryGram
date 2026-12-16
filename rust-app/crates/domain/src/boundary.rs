//! Typed command, event, and immutable UI snapshot contracts between `core` and `ui`.

use core::fmt;
use std::sync::Arc;

use bitflags::bitflags;
use bytes::Bytes;
use compact_str::CompactString;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::features::{
    DialogFilterBar, DialogSortMode, DownloadCategory, DownloadScope, DownloadsSnapshot,
    FunStatSnapshot, MarkReadMode, MediaMeta, PlayerSnapshot,
};
use crate::ids::{AccountId, DcId, FullMsgId, MsgId, PeerId, TopicId};
use crate::models::{
    AccountProfile, AuthState, EntitySpan, FolderSpec, OnlineSession, ReactionCount,
    RegexFilterSpec, WatcherEvent,
};
use crate::settings::{
    AppIconKind, GhostFlags, LuxurySettings, MsgFlags, ProxyConfig, ThemePreset, ToggleState,
    WsTransportMode,
};

/// Send sound policy override for an individual outgoing message (`SendWithSound` vs silent).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SendSoundOverride {
    /// Follow account Ghost Mode / global default.
    #[default]
    UseDefault,
    /// Force silent send (`silent = true`).
    ForceSilent,
    /// Force send with sound (`ignoreGhostSilent`), when permitted by chat rules.
    ForceWithSound,
}

/// Outgoing forwarding attribution choice replacing raw boolean arguments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ForwardAttribution {
    /// Keep original sender/channel forward header.
    #[default]
    PreserveAuthor,
    /// Re-upload / strip sender attribution (`Hide Author`).
    HideAuthor,
    /// Preserve author but strip text captions (`Hide Captions`).
    HideCaptions,
    /// Strip both author and captions.
    HideAuthorAndCaptions,
}

/// Live connection pill state rendered in the GPUI custom titlebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ConnectionPhase {
    /// Connected cleanly.
    Connected {
        /// Whether `MTProto` is routed through built-in WebSocket transport.
        via_websocket: bool,
        /// Active datacenter ID.
        dc_id: DcId,
        /// Observed round-trip latency in milliseconds.
        rtt_ms: u32,
    },
    /// Connecting or reconnecting across DCs.
    Connecting,
    /// Explicit network power-off (`Account turned off`).
    PoweredOff,
    /// Waiting to reconnect after network error or flood wait.
    Waiting {
        /// Seconds remaining if known.
        retry_in_secs: u32,
    },
}

bitflags! {
    /// Compact bitflags for dialog row indicators rendered in `uniform_list`.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct DialogRowFlags: u16 {
        /// Chat is pinned in this list/folder.
        const PINNED = 1 << 0;
        /// Chat notifications are muted.
        const MUTED = 1 << 1;
        /// Peer is currently online.
        const ONLINE = 1 << 2;
        /// Local Watch Media / Watcher monitoring is enabled for this chat.
        const WATCHED = 1 << 3;
        /// Top/latest message in this dialog was sent outgoing by active user.
        const LAST_OUT = 1 << 4;
        /// Top outgoing message has been read by peer (`top_message <= read_outbox_max_id`).
        const LAST_READ = 1 << 5;
        /// Peer is in active account's address-book contacts.
        const IS_CONTACT = 1 << 6;
        /// Peer is a Telegram bot user.
        const IS_BOT = 1 << 7;
        /// Dialog lives in Telegram archive folder (`folder_id == 1`).
        const IS_ARCHIVED = 1 << 8;
    }
}

/// Immutable dialog list row pushed into GPUI `uniform_list`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogRowSnapshot {
    /// Target dialog peer ID.
    pub peer: PeerId,
    /// Forum topic ID when showing a topic sublist row.
    pub topic: TopicId,
    /// Peer display title.
    pub title: CompactString,
    /// Compact preview snippet (empty/redacted if filtered or streamer-hidden).
    pub preview: CompactString,
    /// Formatted timestamp string.
    pub time_label: CompactString,
    /// Unread message counter.
    pub unread_count: u32,
    /// Unread mention counter.
    pub unread_mentions: u32,
    /// Packed pinned/muted/online/watched/read/contact/bot/archived flags.
    pub flags: DialogRowFlags,
    /// Active typing/recording action string if any.
    pub action_label: Option<CompactString>,
    /// Peer presence/member status subtitle (`"в сети"`, `"last seen recently"`, `"N members"`).
    #[serde(default)]
    pub status_label: CompactString,
    /// Up to 3 matching custom folder badges `(folder_title, optional_color_id)`.
    #[serde(default)]
    pub folder_tags: SmallVec<[(CompactString, Option<i32>); 3]>,
    /// Cached circular avatar JPEG/PNG bytes when fetched.
    #[serde(default)]
    pub avatar_bytes: Option<Bytes>,
}

impl fmt::Debug for DialogRowSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogRowSnapshot")
            .field("peer", &self.peer)
            .field("topic", &self.topic)
            .field("title", &self.title)
            .field("preview", &self.preview)
            .field("time_label", &self.time_label)
            .field("unread_count", &self.unread_count)
            .field("unread_mentions", &self.unread_mentions)
            .field("flags", &self.flags)
            .field("action_label", &self.action_label)
            .field("status_label", &self.status_label)
            .field("folder_tags", &self.folder_tags)
            .field("avatar_len", &self.avatar_bytes.as_ref().map(Bytes::len))
            .finish()
    }
}

/// Immutable message row pushed into GPUI `list()` (`ListAlignment::Bottom`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageRowSnapshot {
    /// Unique `(peer, msg)` identifier.
    pub id: FullMsgId,
    /// Sender peer ID.
    pub sender: PeerId,
    /// Sender display name.
    pub sender_name: CompactString,
    /// Formatted timestamp (`HH:MM` or `HH:MM:SS`).
    pub time_label: CompactString,
    /// Calendar day label for date capsule when `show_date_header` is true.
    pub date_label: CompactString,
    /// Whether to show a date capsule above this bubble.
    pub show_date_header: bool,
    /// Whether this bubble starts a new sender group.
    pub first_in_group: bool,
    /// Status bitflags (`OUTGOING`, `DELETED`, `EDITED`, `SILENT`, `FILTERED`, etc.).
    pub flags: MsgFlags,
    /// Optional reply snippet target.
    pub reply_preview: Option<CompactString>,
    /// Message text body.
    pub text: CompactString,
    /// Sorted UTF-8 entity spans for `StyledText`.
    pub entities: SmallVec<[EntitySpan; 4]>,
    /// Reaction pills.
    pub reactions: SmallVec<[ReactionCount; 4]>,
    /// Cached edit revision count when `EDITED`.
    pub revision_count: u16,
    /// Optional inline translation result.
    pub translated_text: Option<CompactString>,
    /// Optional structured attachment or webpage metadata.
    #[serde(default)]
    pub media: Option<MediaMeta>,
    /// Cached sender circular avatar JPEG/PNG bytes when fetched.
    #[serde(default)]
    pub avatar_bytes: Option<Bytes>,
    /// Cached inline photo/sticker/thumbnail bytes when fetched.
    #[serde(default)]
    pub media_bytes: Option<Bytes>,
}

impl fmt::Debug for MessageRowSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageRowSnapshot")
            .field("id", &self.id)
            .field("sender", &self.sender)
            .field("sender_name", &self.sender_name)
            .field("time_label", &self.time_label)
            .field("date_label", &self.date_label)
            .field("show_date_header", &self.show_date_header)
            .field("first_in_group", &self.first_in_group)
            .field("flags", &self.flags)
            .field("reply_preview", &self.reply_preview)
            .field("text", &self.text)
            .field("entities", &self.entities)
            .field("reactions", &self.reactions)
            .field("revision_count", &self.revision_count)
            .field("translated_text", &self.translated_text)
            .field("media", &self.media)
            .field("avatar_len", &self.avatar_bytes.as_ref().map(Bytes::len))
            .field("media_len", &self.media_bytes.as_ref().map(Bytes::len))
            .finish()
    }
}

/// Collapsible right inspector drawer state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorSnapshot {
    /// Selected chat peer ID (`None` when inspector closed or no chat open).
    pub peer: Option<PeerId>,
    /// Peer title.
    pub title: CompactString,
    /// Optional `@username`.
    pub username: Option<CompactString>,
    /// Formatted peer ID pill per `ShowPeerIdMode`.
    pub formatted_peer_id: Option<CompactString>,
    /// Optional bio / description.
    pub bio: CompactString,
    /// Captured deleted messages for this peer.
    pub deleted_history: Arc<[MessageRowSnapshot]>,
    /// Recorded profile/message Watcher events (`WatchEvent`).
    pub watcher_events: Arc<[WatcherEvent]>,
    /// Recorded server online sessions (`OnlineSession`).
    pub online_sessions: Arc<[OnlineSession]>,
}

/// Live performance & resource HUD snapshot (`Ctrl+Shift+P`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    /// Last GPUI render frame time in microseconds.
    pub last_frame_us: u64,
    /// Visible rows currently rendered in message feed.
    pub rendered_feed_rows: usize,
    /// Total rows in active message feed snapshot.
    pub total_feed_rows: usize,
    /// Pending commands in core bounded bus.
    pub core_queue_depth: usize,
    /// Last DB paginated read latency in microseconds.
    pub db_read_us: u64,
    /// Last search query latency in microseconds.
    pub search_us: u64,
    /// Resident set size in KiB if reported.
    pub rss_kib: u64,
}

/// Control Center auxiliary snapshot (regex filters & active settings).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ControlCenterSnapshot {
    /// Active `LuxuryGram` settings.
    pub settings: LuxurySettings,
    /// Configured regex filters.
    pub filters: Arc<[RegexFilterSpec]>,
    /// Active Ghost Mode flags resolved for current account.
    pub effective_ghost: GhostFlags,
}

/// Root immutable UI snapshot published atomically via `ArcSwap` from `core` to `ui`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSnapshot {
    /// Monotonic snapshot sequence number.
    pub generation: u64,
    /// Authentication / lock state.
    pub auth: AuthState,
    /// All signed-in accounts.
    pub accounts: Arc<[AccountProfile]>,
    /// Currently selected account ID.
    pub active_account: Option<AccountId>,
    /// Live MTProto/WebSocket connection pill state.
    pub connection: ConnectionPhase,
    /// Folder tabs for active account.
    pub folders: Arc<[FolderSpec]>,
    /// Selected folder ID.
    pub active_folder_id: i32,
    /// Virtualized dialog list rows.
    pub dialogs: Arc<[DialogRowSnapshot]>,
    /// Active open chat peer ID.
    pub active_chat: Option<PeerId>,
    /// Active open forum topic ID.
    pub active_topic: TopicId,
    /// Virtualized message rows in oldest-to-newest display order.
    pub messages: Arc<[MessageRowSnapshot]>,
    /// Ordered ID transitions (`(old, new)`) since prior snapshot for scroll-anchor preservation.
    pub rekeys: Arc<[(FullMsgId, FullMsgId)]>,
    /// Right inspector drawer data.
    pub inspector: InspectorSnapshot,
    /// Control center & settings mirror.
    pub control_center: ControlCenterSnapshot,
    /// Downloads manager state & active transfer list.
    #[serde(default)]
    pub downloads: DownloadsSnapshot,
    /// Audio/voice player bar state & adaptive album palette accent.
    #[serde(default)]
    pub player: PlayerSnapshot,
    /// Active `FunStat` inspector/modal snapshot.
    #[serde(default)]
    pub funstat: FunStatSnapshot,
    /// Active dialog sort mode.
    #[serde(default)]
    pub dialog_sort_mode: DialogSortMode,
    /// Active quick dialog filter bar selection.
    #[serde(default)]
    pub dialog_filter_bar: DialogFilterBar,
    /// Whether concealed chats & accounts are currently revealed.
    #[serde(default)]
    pub hidden_entries_revealed: bool,
    /// Live telemetry metrics.
    pub telemetry: TelemetrySnapshot,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            auth: AuthState::LoggedOut,
            accounts: Arc::from([]),
            active_account: None,
            connection: ConnectionPhase::Connecting,
            folders: Arc::from([]),
            active_folder_id: 0,
            dialogs: Arc::from([]),
            active_chat: None,
            active_topic: TopicId::NONE,
            messages: Arc::from([]),
            rekeys: Arc::from([]),
            inspector: InspectorSnapshot::default(),
            control_center: ControlCenterSnapshot::default(),
            downloads: DownloadsSnapshot::default(),
            player: PlayerSnapshot::default(),
            funstat: FunStatSnapshot::default(),
            dialog_sort_mode: DialogSortMode::Default,
            dialog_filter_bar: DialogFilterBar::All,
            hidden_entries_revealed: false,
            telemetry: TelemetrySnapshot::default(),
        }
    }
}

/// Typed commands dispatched from GPUI `crates/ui` over a bounded `flume` channel to `crates/core`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[expect(
    clippy::large_enum_variant,
    reason = "UpdateSettings carries full settings without breaking existing callers"
)]
pub enum CoreCommand {
    /// Begin QR login token export.
    StartQrLogin,
    /// Submit phone number for OTP code login.
    SubmitPhone {
        /// Phone number in international format.
        phone: CompactString,
    },
    /// Submit OTP verification code.
    SubmitAuthCode {
        /// Verification code digits.
        code: CompactString,
    },
    /// Submit Cloud 2FA password.
    SubmitPassword {
        /// Plaintext 2FA password (zeroized by core after SRP check).
        password: CompactString,
    },
    /// Switch active signed-in account.
    SelectAccount {
        /// Target account.
        account: AccountId,
    },
    /// Switch folder tab.
    SelectFolder {
        /// Folder ID (`0` for All Chats).
        folder_id: i32,
    },
    /// Open a chat/topic timeline.
    SelectChat {
        /// Target dialog peer.
        peer: PeerId,
        /// Optional forum topic.
        topic: TopicId,
    },
    /// Request older history page before `before_msg_id`.
    RequestHistoryPage {
        /// Target dialog peer.
        peer: PeerId,
        /// Pagination cursor.
        before_msg_id: MsgId,
        /// Page size limit.
        limit: u16,
    },
    /// Send a text message (with optional reply & sound override).
    SendTextMessage {
        /// Destination peer.
        peer: PeerId,
        /// Destination topic.
        topic: TopicId,
        /// UTF-8 message body.
        text: String,
        /// Optional reply target.
        reply_to: Option<MsgId>,
        /// Sound override (`UseDefault`, `ForceSilent`, `ForceWithSound`).
        sound: SendSoundOverride,
    },
    /// Edit an existing outgoing message.
    EditMessage {
        /// Message key.
        id: FullMsgId,
        /// Updated UTF-8 body.
        new_text: String,
    },
    /// Delete messages on server (with optional local Anti-Recall preservation).
    DeleteMessages {
        /// Message keys.
        ids: Vec<FullMsgId>,
        /// Target peer scope.
        peer: PeerId,
    },
    /// Forward messages with `LuxuryGram` attribution & caption control.
    ForwardMessages {
        /// Source message keys.
        ids: Vec<FullMsgId>,
        /// Destination peer.
        to_peer: PeerId,
        /// Destination topic.
        to_topic: TopicId,
        /// Attribution & caption stripping policy.
        attribution: ForwardAttribution,
    },
    /// Toggle master Ghost Mode or an individual Ghost flag / Shift-lock.
    SetGhostMode {
        /// Target account (`None` updates global profile).
        account: Option<AccountId>,
        /// Updated Ghost flag mask.
        flags: GhostFlags,
    },
    /// Toggle Streamer Mode capture exclusion.
    SetStreamerMode(ToggleState),
    /// Toggle Watch Media / Watcher monitoring for a dialog.
    SetWatchChat {
        /// Target peer.
        peer: PeerId,
        /// Desired watch state.
        state: ToggleState,
    },
    /// Update active theme preset immediately.
    SetThemePreset(ThemePreset),
    /// Update active app icon variant.
    SetAppIcon(AppIconKind),
    /// Apply full settings update.
    UpdateSettings(LuxurySettings),
    /// Configure proxy settings.
    SetProxy(ProxyConfig),
    /// Configure WebSocket `MTProto` transport mode.
    SetWsTransportMode(WsTransportMode),
    /// Power an account's network stack on or off (`feat/network-speed-poweroff`).
    SetAccountNetworkPower {
        /// Target account.
        account: AccountId,
        /// Target state.
        state: ToggleState,
    },
    /// Search dialogs, active chat, or Anti-Recall archive.
    Search {
        /// Query string.
        query: String,
        /// Optional dialog scope.
        scope_peer: Option<PeerId>,
    },
    /// Purge cached media for a single message (`feat/links-cache-playback`).
    ClearMessageMediaCache {
        /// Target message.
        id: FullMsgId,
    },
    /// Submit a `BotFather` token for bot authorization (`auth.importBotAuthorization`).
    SubmitBotToken {
        /// Bot token (`<bot_id>:<secret>`).
        token: CompactString,
    },
    /// Poll QR token acceptance (`auth.exportLoginToken`).
    PollQrLogin,
    /// Update quick dialog filter pill (`All` / `Unread` / `AdminsOnly`).
    SetDialogFilterBar(DialogFilterBar),
    /// Update dialog sort ordering (`Default` / `DateNewestFirst` / `DateOldestFirst`).
    SetDialogSortMode(DialogSortMode),
    /// Hide or unhide a dialog peer in the hidden-chats vault.
    SetHideChat {
        /// Target dialog peer.
        peer: PeerId,
        /// Desired hidden state.
        hidden: ToggleState,
    },
    /// Hide or unhide a signed-in account slot.
    SetHideAccount {
        /// Target account.
        account: AccountId,
        /// Desired hidden state.
        hidden: ToggleState,
    },
    /// Export `LuxurySettings` JSON backup (and optionally write to `path`).
    ExportSettingsBackup {
        /// Optional destination filesystem path.
        path: Option<String>,
    },
    /// Import `LuxurySettings` JSON backup from `path` or inline `raw_json`.
    ImportSettingsBackup {
        /// Optional source filesystem path.
        path: Option<String>,
        /// Optional inline JSON string.
        raw_json: Option<String>,
    },
    /// Queue or begin downloading attachment bytes for `id`.
    StartDownload {
        /// Target message attachment.
        id: FullMsgId,
        /// Classified media category.
        category: DownloadCategory,
    },
    /// Filter Downloads view by media category.
    SetDownloadCategory(DownloadCategory),
    /// Switch Downloads view between active account and all accounts.
    SetDownloadScope(DownloadScope),
    /// Load and play an audio/voice message starting at `start_secs`.
    PlayVoiceOrAudio {
        /// Target message audio.
        id: FullMsgId,
        /// Playback start offset in seconds.
        start_secs: u32,
    },
    /// Seek active player track to `position_secs`.
    PlayerSeek {
        /// Target offset in seconds.
        position_secs: u32,
    },
    /// Toggle play/pause on the active player track.
    PlayerTogglePlay,
    /// Fetch `FunStat` profile & analytics for `peer`.
    FetchFunStat {
        /// Target peer ID.
        peer: PeerId,
    },
    /// Load media payload bytes for the full-screen Media Viewer overlay.
    LoadMediaViewer {
        /// Target media message ID.
        id: FullMsgId,
    },
    /// Select an inclusive range between two messages inside `(peer, topic)`.
    SelectBetweenMessages {
        /// Target chat peer.
        peer: PeerId,
        /// Active forum topic.
        topic: TopicId,
        /// Range anchor message ID.
        start_msg: MsgId,
        /// Range endpoint message ID.
        end_msg: MsgId,
    },
    /// Upload and send a local file/media attachment with optional caption.
    SendMediaMessage {
        /// Destination peer.
        peer: PeerId,
        /// Destination topic.
        topic: TopicId,
        /// Local filesystem path to upload.
        path: String,
        /// Optional caption text.
        caption: Option<String>,
        /// Sound policy override.
        sound: SendSoundOverride,
    },
    /// Acknowledge read state locally (Ghost) or over `MTProto` up to `max_id`.
    MarkReadLocalOrServer {
        /// Target dialog peer.
        peer: PeerId,
        /// Highest message ID to mark read.
        max_id: MsgId,
        /// Local-only vs server RPC acknowledgment.
        mode: MarkReadMode,
    },
    /// Request graceful background shutdown.
    Shutdown,
}

/// Asynchronous events pushed from `crates/core` to wake GPUI immediately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CoreEvent {
    /// A newer immutable [`UiSnapshot`] has been published in `ArcSwap`.
    SnapshotReady {
        /// New snapshot generation.
        generation: u64,
    },
    /// Transient toast banner message for the user.
    Toast {
        /// Localized or formatted message.
        message: CompactString,
    },
    /// Authentication state transitioned.
    AuthChanged(AuthState),
    /// File/media transfer progress update.
    TransferProgress {
        /// Target message key.
        id: FullMsgId,
        /// Bytes transferred so far.
        bytes_done: u64,
        /// Total bytes when known.
        bytes_total: Option<u64>,
    },
    /// Decoded media payload ready for the lightbox Media Viewer overlay.
    MediaViewerReady {
        /// Target message key.
        id: FullMsgId,
        /// Full media bytes.
        bytes: Bytes,
        /// MIME type if known.
        mime_type: Option<CompactString>,
    },
    /// Settings backup JSON exported cleanly.
    SettingsBackupReady {
        /// Serialized JSON payload.
        json: String,
    },
    /// Non-fatal recoverable core error surfaced cleanly to UI.
    RecoverableError {
        /// Human-readable error summary.
        summary: CompactString,
    },
}
