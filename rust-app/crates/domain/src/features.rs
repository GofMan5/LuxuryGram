//! Domain models for Wave 5 parity: media metadata, downloads, audio player, `FunStat`,
//! dialog sorting/filtering, hidden entries, and global hotkeys.

use core::fmt;
use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use serde::{Deserialize, Serialize};

use crate::ids::{AccountId, FullMsgId, PeerId};

/// Dialog list sort order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DialogSortMode {
    /// Upstream pinned-first + server dialog date order.
    #[default]
    Default,
    /// Strict newest-first by last message timestamp.
    DateNewestFirst,
    /// Strict oldest-first by last message timestamp.
    DateOldestFirst,
}

/// Quick filter bar pills above the dialog list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DialogFilterBar {
    /// Show all dialogs in the active folder.
    #[default]
    All,
    /// Show only dialogs with unread messages or mentions.
    Unread,
    /// Show only groups/channels where the active account has admin rights.
    AdminsOnly,
}

/// Download manager category filter tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DownloadCategory {
    /// All downloaded or active items.
    #[default]
    All,
    /// Photos and compressed media.
    Compressed,
    /// Audio tracks and voice messages.
    Music,
    /// Videos and video notes.
    Video,
    /// Generic documents and archives.
    Other,
}

/// Download manager account scope.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DownloadScope {
    /// Show downloads for the currently selected account only.
    #[default]
    ActiveAccount,
    /// Show downloads across all signed-in accounts.
    AllAccounts,
}

/// Transfer lifecycle state for an item in [`DownloadsSnapshot`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DownloadStatus {
    /// Waiting in download queue.
    #[default]
    Queued,
    /// Actively transferring bytes.
    Downloading,
    /// Finished and cached/saved on disk.
    Completed,
    /// Paused by user or network power-off.
    Paused,
    /// Transfer failed cleanly.
    Failed,
}

/// Single entry inside the Downloads workspace pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadItemSnapshot {
    /// Owning message key.
    pub id: FullMsgId,
    /// Owning account.
    pub account: AccountId,
    /// Classified media category.
    pub category: DownloadCategory,
    /// Display filename.
    pub file_name: CompactString,
    /// MIME type string.
    pub mime_type: CompactString,
    /// Total file size in bytes.
    pub total_bytes: u64,
    /// Downloaded byte count so far.
    pub downloaded_bytes: u64,
    /// Transfer status.
    pub status: DownloadStatus,
    /// Optional local disk cache/saved path.
    pub local_path: Option<String>,
    /// Creation/update Unix timestamp in seconds.
    pub timestamp_unix: i64,
}

/// Downloads manager state projected into [`crate::UiSnapshot`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadsSnapshot {
    /// Active category tab.
    pub category: DownloadCategory,
    /// Active account scope.
    pub scope: DownloadScope,
    /// Visible download items matching filters.
    pub items: Arc<[DownloadItemSnapshot]>,
}

/// Categorized Telegram attachment type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum MediaAttachmentKind {
    /// Raster photo attachment.
    #[default]
    Photo,
    /// Video clip or GIF animation.
    Video,
    /// Ogg/Opus voice message with waveform.
    Voice,
    /// Round video note.
    VideoNote,
    /// Static, animated, or video sticker.
    Sticker,
    /// Arbitrary file attachment.
    Document,
    /// Link web page preview card.
    WebPage,
}

/// Structured attachment & webpage preview metadata carried by messages.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaMeta {
    /// Primary attachment category.
    pub kind: MediaAttachmentKind,
    /// Original filename if supplied.
    pub file_name: Option<CompactString>,
    /// Payload size in bytes when known.
    pub size_bytes: Option<u64>,
    /// MIME type string (e.g., `"image/webp"`, `"audio/ogg"`).
    pub mime_type: Option<CompactString>,
    /// Duration in seconds for audio/voice/video.
    pub duration_secs: Option<u32>,
    /// Media pixel width if known.
    pub width: Option<u32>,
    /// Media pixel height if known.
    pub height: Option<u32>,
    /// Compact 5-bit Telegram voice waveform samples.
    pub waveform: Option<Vec<u8>>,
    /// `WebPage` title or site name.
    pub webpage_title: Option<CompactString>,
    /// `WebPage` description snippet.
    pub webpage_description: Option<CompactString>,
    /// `WebPage` canonical URL.
    pub webpage_url: Option<String>,
    /// Telegram grouped album ID (`grouped_id`) for collage layout.
    pub album_group_id: Option<i64>,
    /// Optional inline stripped/JPEG thumbnail bytes.
    pub thumbnail_bytes: Option<Bytes>,
}

impl fmt::Debug for MediaMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaMeta")
            .field("kind", &self.kind)
            .field("file_name", &self.file_name)
            .field("size_bytes", &self.size_bytes)
            .field("mime_type", &self.mime_type)
            .field("duration_secs", &self.duration_secs)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("waveform_len", &self.waveform.as_ref().map(Vec::len))
            .field("webpage_title", &self.webpage_title)
            .field("webpage_description", &self.webpage_description)
            .field("webpage_url", &self.webpage_url)
            .field("album_group_id", &self.album_group_id)
            .field(
                "thumbnail_len",
                &self.thumbnail_bytes.as_ref().map(Bytes::len),
            )
            .finish()
    }
}

/// Live audio/voice player bar state projected into [`crate::UiSnapshot`].
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    /// Currently loaded audio message ID, if any.
    pub track_id: Option<FullMsgId>,
    /// Track or sender display title.
    pub track_title: CompactString,
    /// Artist or chat subtitle.
    pub artist: CompactString,
    /// Total duration in seconds.
    pub duration_secs: u32,
    /// Current playback offset in seconds.
    pub position_secs: u32,
    /// Whether audio playback is actively running.
    pub is_playing: bool,
    /// Optional album artwork bytes.
    pub cover_bytes: Option<Bytes>,
    /// Extracted adaptive accent tint (`0xRRGGBB`) from album art.
    pub adaptive_accent_rgb: Option<u32>,
}

impl fmt::Debug for PlayerSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlayerSnapshot")
            .field("track_id", &self.track_id)
            .field("track_title", &self.track_title)
            .field("artist", &self.artist)
            .field("duration_secs", &self.duration_secs)
            .field("position_secs", &self.position_secs)
            .field("is_playing", &self.is_playing)
            .field("cover_len", &self.cover_bytes.as_ref().map(Bytes::len))
            .field("adaptive_accent_rgb", &self.adaptive_accent_rgb)
            .finish()
    }
}

/// Structured row in the `FunStat` analytics panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunStatSummaryItem {
    /// Row label or endpoint section name.
    pub label: CompactString,
    /// Primary summary value.
    pub value: CompactString,
    /// Optional secondary metadata string.
    pub detail: Option<CompactString>,
}

/// `FunStat` profile & reputation analytics modal/drawer snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunStatSnapshot {
    /// Inspected peer ID (`None` when closed or cleared).
    pub peer: Option<PeerId>,
    /// Whether an async `FunStat` query is in flight.
    pub loading: bool,
    /// Computed or server-returned reputation summary badge.
    pub reputation_label: CompactString,
    /// Quick KPI summary chips (e.g., balance, group count, activity).
    pub summary_chips: Arc<[CompactString]>,
    /// Optional raw JSON payload from paid `FunStat` endpoints.
    pub paid_endpoints_json: Option<String>,
    /// Structured analytics & history rows.
    pub history_items: Arc<[FunStatSummaryItem]>,
    /// Last recoverable `FunStat` fetch error, if any.
    pub error_summary: Option<CompactString>,
}

/// Target item hidden behind the `LuxuryGram` double-click/hotkey vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum HiddenEntry {
    /// Hidden dialog peer.
    HiddenChat(PeerId),
    /// Hidden signed-in account slot.
    HiddenAccount(AccountId),
}

/// Configurable global keyboard shortcut target actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum HotkeyAction {
    /// Toggle master Ghost Mode packet suppression.
    ToggleGhostMode,
    /// Toggle Windows/OS Streamer capture exclusion.
    ToggleStreamerMode,
    /// Reveal or conceal hidden chats & accounts.
    ToggleHiddenChats,
    /// Focus/open Command Palette (`Ctrl+K`).
    OpenCommandPalette,
    /// Toggle right Inspector drawer (`Ctrl+I`).
    ToggleInspector,
    /// Toggle Telemetry HUD (`Ctrl+Shift+P`).
    ToggleTelemetryHud,
    /// Play/pause active media player track.
    ToggleMediaPlayer,
}

/// Persisted shortcut chord bound to a [`HotkeyAction`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    /// Target command action.
    pub action: HotkeyAction,
    /// Normalized lowercase shortcut chord (e.g., `"ctrl+shift+g"`).
    pub chord: CompactString,
}

/// Server vs local-only read acknowledgment mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum MarkReadMode {
    /// Clear local unread badges without sending `messages.readHistory` to Telegram.
    #[default]
    LocalOnly,
    /// Transmit explicit server read receipt (when permitted / forced).
    SendServerRead,
}
