//! View-local state descriptors for Wave 5B modals, context menus, and `Issue #6` selection.

use std::collections::BTreeSet;

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::settings::ThemePreset;
use luxurygram_domain::{FullMsgId, MessageRowSnapshot, PeerId, ToggleState, TopicId};

/// Target entity and coordinate anchor for floating right-click context menus.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ContextMenuTarget {
    /// Right-click menu over a row in the dialog list.
    Dialog {
        /// Target peer ID.
        peer: PeerId,
        /// Target forum topic.
        topic: TopicId,
        /// Current pin state.
        is_pinned: ToggleState,
        /// Current mute state.
        is_muted: ToggleState,
        /// Current Watch Media state.
        is_watched: ToggleState,
        /// Current hidden-vault state.
        is_hidden: ToggleState,
    },
    /// Right-click menu over a timeline message bubble.
    Message {
        /// Full `(peer, msg)` identifier.
        msg_id: FullMsgId,
        /// Owning chat peer ID.
        peer: PeerId,
        /// Message text body for copy/translate/repeat.
        text: String,
        /// Whether message was sent by active account.
        is_outgoing: ToggleState,
        /// Whether current chat is Saved Messages (`to_peer == self`).
        is_saved_messages: ToggleState,
        /// Whether `SpyToggles::BYPASS_COPY_PROTECTION` or copyable text allows copy.
        can_copy: ToggleState,
    },
}

/// Active floating right-click menu positioning and submenu state.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenuState {
    /// Dialog or message target.
    pub target: ContextMenuTarget,
    /// Anchor horizontal offset in logical pixels.
    pub position_x: f32,
    /// Anchor vertical offset in logical pixels.
    pub position_y: f32,
    /// Whether the nested `Forward to Saved Messages` options submenu is expanded.
    pub show_saved_submenu: ToggleState,
}

/// Zoom presets inside [`render_media_viewer`](crate::modals::render_media_viewer).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MediaZoomLevel {
    /// Fit cleanly inside viewport bounds.
    #[default]
    Fit,
    /// `1.5x` magnification.
    Zoom150,
    /// `2.0x` magnification.
    Zoom200,
}

impl MediaZoomLevel {
    /// Cycles `Fit -> 1.5x -> 2.0x -> Fit`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Fit => Self::Zoom150,
            Self::Zoom150 => Self::Zoom200,
            Self::Zoom200 => Self::Fit,
        }
    }

    /// Logical scale multiplier.
    #[must_use]
    pub const fn scale_factor(self) -> f32 {
        match self {
            Self::Fit => 1.0,
            Self::Zoom150 => 1.5,
            Self::Zoom200 => 2.0,
        }
    }
}

/// Cached payload state for the lightbox Media Viewer modal.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MediaViewerState {
    /// Loaded message ID.
    pub msg_id: Option<FullMsgId>,
    /// Raw downloaded/preview image bytes.
    pub payload: Option<Bytes>,
    /// Reported MIME type.
    pub mime_type: Option<CompactString>,
    /// True once the engine reported no offline or remote payload is available for `msg_id`.
    pub unavailable: bool,
    /// Active zoom preset.
    pub zoom: MediaZoomLevel,
}

impl std::fmt::Debug for MediaViewerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaViewerState")
            .field("msg_id", &self.msg_id)
            .field("byte_len", &self.payload.as_ref().map(Bytes::len))
            .field("mime_type", &self.mime_type)
            .field("unavailable", &self.unavailable)
            .field("zoom", &self.zoom)
            .finish()
    }
}

/// Interactive options for the Message Shot PNG card modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageShotOptions {
    /// Card theme preset (`ThemeSelectorBox` parity).
    pub theme_preset: ThemePreset,
    /// Show chat wallpaper / gradient backing.
    pub show_background: ToggleState,
    /// Show timestamp & date badge.
    pub show_date: ToggleState,
    /// Show reactions strip.
    pub show_reactions: ToggleState,
    /// Show header decorations (status/verified tags).
    pub show_header_decorations: ToggleState,
    /// Show colorful reply border accent.
    pub show_colorful_replies: ToggleState,
    /// Reveal spoiler entities in exported shot.
    pub reveal_spoilers: ToggleState,
    /// Redact sender name & avatar (`Anonymous`).
    pub anonymous: ToggleState,
}

impl Default for MessageShotOptions {
    fn default() -> Self {
        Self {
            theme_preset: ThemePreset::ObsidianGold,
            show_background: ToggleState::Enabled,
            show_date: ToggleState::Enabled,
            show_reactions: ToggleState::Enabled,
            show_header_decorations: ToggleState::Enabled,
            show_colorful_replies: ToggleState::Enabled,
            reveal_spoilers: ToggleState::Disabled,
            anonymous: ToggleState::Disabled,
        }
    }
}

/// Active tab inside [`render_watcher_modal`](crate::modals::render_watcher_modal).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WatcherTab {
    /// Combined sessions and profile events.
    #[default]
    All,
    /// Online session intervals only.
    Sessions,
    /// Recorded profile/message change events only.
    Events,
}

/// Sort order inside [`render_watcher_modal`](crate::modals::render_watcher_modal).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WatcherSort {
    /// Most recent entries first.
    #[default]
    Newest,
    /// Oldest entries first.
    Oldest,
    /// Longest duration sessions first.
    Longest,
}

/// View-local controls for the `520x480` Watcher modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatcherModalState {
    /// Selected filter tab.
    pub tab: WatcherTab,
    /// Selected sort pill.
    pub sort: WatcherSort,
    /// Whether the Clear History confirmation strip is open.
    pub confirming_clear: ToggleState,
    /// Whether clearing history should also purge locally kept Watcher media blobs.
    pub clear_kept_media: ToggleState,
}

impl Default for WatcherModalState {
    fn default() -> Self {
        Self {
            tab: WatcherTab::default(),
            sort: WatcherSort::default(),
            confirming_clear: ToggleState::Disabled,
            clear_kept_media: ToggleState::Disabled,
        }
    }
}

/// Category tab inside the `329f27d12a` redesigned `FunStat` modal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FunStatTab {
    /// Reputation summary, balance, and key KPIs.
    #[default]
    Overview,
    /// Display name change history.
    Names,
    /// `@username` change history.
    Usernames,
    /// Observed group memberships.
    Groups,
    /// Top message activity summary.
    Messages,
    /// Sent/received gifts history.
    Gifts,
    /// Sticker pack usage stats.
    Stickers,
    /// Common groups with self.
    CommonGroups,
    /// Channel/group overview metadata.
    Info,
    /// Group member segment counts.
    Members,
}

impl FunStatTab {
    /// User-facing `FunStat` tabs rendered in a 4-column grid (`kTabsPerRow = 4`).
    pub const USER_TABS: [Self; 8] = [
        Self::Overview,
        Self::Names,
        Self::Usernames,
        Self::Groups,
        Self::Messages,
        Self::Gifts,
        Self::Stickers,
        Self::CommonGroups,
    ];

    /// Group/channel `FunStat` tabs.
    pub const GROUP_TABS: [Self; 2] = [Self::Info, Self::Members];
}

/// Member segmentation chip inside the `FunStat` Members tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FunStatMemberFilter {
    /// All indexed members.
    #[default]
    All,
    /// Administrators.
    Admins,
    /// Telegram Premium subscribers.
    Premium,
    /// Active today.
    Today,
}

/// View-local state for the `620px` `FunStat` modal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FunStatModalState {
    /// Active `FunStat` tab.
    pub tab: FunStatTab,
    /// Active member filter pill.
    pub member_filter: FunStatMemberFilter,
    /// Inline row filter query.
    pub filter_query: CompactString,
}

/// Returns the `(min_index, max_index)` bounds of `selected` inside `messages`, if at least two match.
#[must_use]
pub fn selection_index_bounds(
    selected: &BTreeSet<FullMsgId>,
    messages: &[MessageRowSnapshot],
) -> Option<(usize, usize)> {
    if selected.len() < 2 {
        return None;
    }
    let mut min_ix = None;
    let mut max_ix = None;
    for (ix, row) in messages.iter().enumerate() {
        if selected.contains(&row.id) {
            min_ix = Some(min_ix.map_or(ix, |lo: usize| lo.min(ix)));
            max_ix = Some(max_ix.map_or(ix, |hi: usize| hi.max(ix)));
        }
    }
    min_ix.zip(max_ix)
}

/// Returns whether `Select Between` should remain available (`Issue #6`: `count > 1 && count < limit`).
#[must_use]
pub fn can_select_between(
    selected: &BTreeSet<FullMsgId>,
    messages: &[MessageRowSnapshot],
    selection_limit: usize,
) -> bool {
    selected.len() > 1
        && selected.len() < selection_limit
        && selection_index_bounds(selected, messages).is_some()
}

/// Selects every message in `messages` between the earliest and latest selected entries up to `limit`,
/// activating persistent range-extension mode (`Issue #6`).
pub fn select_range_between(
    selected: &mut BTreeSet<FullMsgId>,
    range_active: &mut ToggleState,
    messages: &[MessageRowSnapshot],
    selection_limit: usize,
) -> Option<(FullMsgId, FullMsgId)> {
    let (lo, hi) = selection_index_bounds(selected, messages)?;
    let end = hi.min(messages.len().saturating_sub(1));
    for row in &messages[lo..=end] {
        if selected.len() >= selection_limit {
            break;
        }
        let _ = selected.insert(row.id);
    }
    *range_active = ToggleState::Enabled;
    Some((messages[lo].id, messages[end].id))
}

/// Toggles `target` in `selected`, automatically extending contiguous ranges when `range_active`
/// is enabled and `target` falls above or below the current `[min..=max]` selection (`Issue #6`).
pub fn toggle_with_range_extension(
    selected: &mut BTreeSet<FullMsgId>,
    range_active: &mut ToggleState,
    target: FullMsgId,
    messages: &[MessageRowSnapshot],
    selection_limit: usize,
) {
    if selected.remove(&target) {
        if selected.len() < 2 {
            *range_active = ToggleState::Disabled;
        }
        return;
    }

    if range_active.is_enabled()
        && let Some(target_ix) = messages.iter().position(|row| row.id == target)
        && let Some((lo, hi)) = selection_index_bounds(selected, messages)
    {
        let (span_start, span_end) = if target_ix < lo {
            (target_ix, lo)
        } else if target_ix > hi {
            (hi, target_ix)
        } else {
            (target_ix, target_ix)
        };
        for row in &messages[span_start..=span_end] {
            if selected.len() >= selection_limit {
                break;
            }
            let _ = selected.insert(row.id);
        }
        return;
    }

    if selected.len() < selection_limit {
        let _ = selected.insert(target);
    }
}
