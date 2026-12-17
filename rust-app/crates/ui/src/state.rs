//! View-local UI workspace state owned by the GPUI presentation layer.
//!
//! Domain truth lives inside immutable [`UiSnapshot`] instances;
//! [`UiWorkspaceState`] tracks ephemeral UI state such as open drawers, active composer reply/edit
//! targets, memoized QR module matrices, toasts, and user-resized column widths.

use std::collections::BTreeSet;
use std::path::PathBuf;

use compact_str::CompactString;
use luxurygram_domain::{
    ForwardAttribution, FullMsgId, MsgId, PeerId, SendSoundOverride, ToggleState, UiSnapshot,
};
use luxurygram_l10n::Locale;

use crate::modal_state::{
    ContextMenuState, FunStatModalState, MediaViewerState, MessageShotOptions, WatcherModalState,
};
pub use crate::state_helpers::{LocalRenderTelemetry, QrMatrixCache, ToastBanner, ToastSeverity};

/// Active modal or overlay panel stacked above the 3-column shell.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub enum ActiveOverlay {
    /// No modal overlay visible.
    #[default]
    None,
    /// Global `Ctrl+K` fuzzy command palette.
    CommandPalette,
    /// `LuxuryGram Control Center` settings workspace.
    ControlCenter(ControlCenterTab),
    /// Live performance & resource HUD (`Ctrl+Shift+P`).
    TelemetryHud,
    /// Dedicated Forward Attribution modal (`Hide Author` / `Hide Captions`).
    ForwardPicker(Vec<FullMsgId>),
    /// Full-screen Media Viewer lightbox modal.
    MediaViewer(FullMsgId),
    /// Message Shot PNG generator & export modal.
    MessageShot(FullMsgId),
    /// Detailed metadata inspection modal for a message.
    MessageDetails(FullMsgId),
    /// Expanded `296px` Audio Player modal.
    ExpandedPlayer,
    /// `520x480` Watcher Sessions & Events modal.
    WatcherModal,
    /// `620px` `FunStat` analytics modal (`329f27d12a`).
    FunStatModal(PeerId),
    /// Account-scoped Downloads Manager modal.
    DownloadsModal,
    /// Hidden Chats & Hidden Accounts management vault.
    HiddenVault,
    /// Sleek `390px` Quick Settings modal (themes, scale, language, proxy, toggles).
    QuickSettings,
    /// Language selection modal with search and radio confirmation.
    LanguagePicker,
    /// Pre-auth & in-app Proxy & WebSocket transport setup modal.
    ProxySettings,
    /// Searchable country dial-code selector modal for onboarding phone entry.
    CountryPicker,
    /// Floating right-click Dialog or Message context menu.
    ContextMenu(ContextMenuState),
}

/// Curated navigation tabs inside the `LuxuryGram Control Center`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControlCenterTab {
    /// Master Ghost Mode, 5 packet switches, Shift-locks, silent/schedule policies.
    #[default]
    GhostMode,
    /// Anti-Recall saved deleted messages, edits history, Watcher, Streamer Mode, Receive-Only.
    AntiRecall,
    /// Regex message filters, Zalgo shield, Shadow Ban rules.
    Filters,
    /// Theme presets, `.tdesktop-theme` overrides, 12 app icons, Peer ID mode, Issue #4 typography.
    Appearance,
    /// `MTProto` WebSocket mode, Socks5/HTTP/MTProto/`VMess`/`VLESS` proxy, Speed Boost, power.
    Network,
    /// Local storage cache, settings JSON backup/restore, link scrubbing, updates.
    StorageAndUpdates,
    /// `FunStat` analytics settings & key management.
    FunStat,
    /// Global hotkey chord editor & Hidden Vault quick links.
    Hotkeys,
    /// Product `LuxuryGram Desktop` version & branding header.
    About,
}

impl ControlCenterTab {
    /// Ordered list of every Control Center sidebar tab.
    pub const ALL: [Self; 9] = [
        Self::GhostMode,
        Self::AntiRecall,
        Self::Filters,
        Self::Appearance,
        Self::Network,
        Self::StorageAndUpdates,
        Self::FunStat,
        Self::Hotkeys,
        Self::About,
    ];
}

/// Navigation sections inside the unified two-pane Settings hub (`QuickSettings`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed five-section unified settings modal navigation"
)]
pub enum QuickSettingsSection {
    /// Language, UI scale, desktop tray, Mica Alt backdrop, animations, and folder tab layout.
    #[default]
    General,
    /// Curated theme presets, custom accent swatches, and advanced appearance link.
    Appearance,
    /// `MTProto` WebSocket transport cards and Proxy configuration trigger.
    Network,
    /// Master Ghost Mode, Anti-Recall, Streamer Mode, and `LuxuryGram` tools.
    Privacy,
    /// Encrypted `tdata/` local storage summary, backup shortcut, and version details.
    About,
}

impl QuickSettingsSection {
    /// Ordered list of every unified Settings navigation section.
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Appearance,
        Self::Network,
        Self::Privacy,
        Self::About,
    ];
}

/// Visibility state of the collapsible right inspector drawer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant drawer visibility state"
)]
pub enum InspectorVisibility {
    /// Drawer hidden so the timeline stretches across available width.
    #[default]
    Collapsed,
    /// Drawer visible alongside the chat timeline.
    Expanded,
}

/// Selected sub-view inside the right inspector drawer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InspectorTab {
    /// Peer avatar, username, formatted Peer ID pill, bio, and quick controls.
    #[default]
    Profile,
    /// Anti-Recall deleted message timeline for the active chat.
    DeletedHistory,
    /// Captured message edit revision timeline.
    EditsHistory,
    /// Server-verified online presence intervals and Watcher event log.
    Watcher,
}

/// Onboarding flow mode selector (`QR`, `Phone`, or `Bot Token`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OnboardingMode {
    /// Instant Telegram mobile QR token scan flow.
    #[default]
    QrCode,
    /// Phone number + OTP code + 2FA SRP password flow.
    PhoneNumber,
    /// Direct `@BotFather` bot token sign-in (`auth.importBotAuthorization`).
    BotToken,
}

/// Optional contextual drawer anchored right above the composer bar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ComposerDrawer {
    /// All drawers closed.
    #[default]
    Closed,
    /// Markdown / Telegram entity formatting bar.
    Formatting,
    /// Curated quick emoji & reaction picker strip.
    EmojiStickers,
}

/// A locally staged file attachment awaiting outgoing upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedAttachment {
    /// Unique client attachment badge ID.
    pub client_id: u64,
    /// Optional local file system path picked via GPUI `prompt_for_paths`.
    pub file_path: Option<PathBuf>,
    /// Display filename.
    pub file_name: CompactString,
    /// Human-readable size tag.
    pub size_label: CompactString,
}

/// Ephemeral composer draft metadata surrounding the text editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerDraftState {
    /// Reply target `(msg_id, snippet)` shown in the banner above the composer.
    pub reply_to: Option<(MsgId, CompactString)>,
    /// Active outgoing message edit target.
    pub editing: Option<FullMsgId>,
    /// Explicitly cycled sound override (`Default` / `Silent` / `WithSound`).
    pub sound_override: SendSoundOverride,
    /// Staged files waiting to accompany the next message.
    pub attachments: Vec<StagedAttachment>,
    /// Open auxiliary drawer.
    pub drawer: ComposerDrawer,
    /// Multi-selected message IDs for bulk copy / forward / delete.
    pub selected_messages: BTreeSet<FullMsgId>,
    /// Message IDs whose spoiler entities were revealed locally.
    pub revealed_spoilers: BTreeSet<FullMsgId>,
    /// Persistent `Issue #6` range-extension mode active after invoking `Select Between`.
    pub selection_range_active: ToggleState,
    /// Attribution policy selected inside the Forward modal.
    pub forward_attribution: ForwardAttribution,
}

impl Default for ComposerDraftState {
    fn default() -> Self {
        Self {
            reply_to: None,
            editing: None,
            sound_override: SendSoundOverride::default(),
            attachments: Vec::new(),
            drawer: ComposerDrawer::default(),
            selected_messages: BTreeSet::new(),
            revealed_spoilers: BTreeSet::new(),
            selection_range_active: ToggleState::Disabled,
            forward_attribution: ForwardAttribution::default(),
        }
    }
}

/// Lock-free single-frame accumulator tracking message row indices rendered by GPUI `list()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameRenderedRows {
    /// Raw row callback count when contiguous range endpoints are absent.
    pub count: usize,
    /// Lowest row index built during the current frame.
    pub min_ix: Option<usize>,
    /// Highest row index built during the current frame.
    pub max_ix: Option<usize>,
}

impl FrameRenderedRows {
    /// Records one rendered row index during `list()` item layout.
    pub fn record_row(&mut self, row_ix: usize) {
        self.count = self.count.saturating_add(1);
        self.min_ix = Some(self.min_ix.map_or(row_ix, |lo| lo.min(row_ix)));
        self.max_ix = Some(self.max_ix.map_or(row_ix, |hi| hi.max(row_ix)));
    }

    /// Computes the number of rows rendered across the observed `[min_ix..=max_ix]` span.
    #[must_use]
    pub const fn rendered_count(self) -> usize {
        match (self.min_ix, self.max_ix) {
            (Some(lo), Some(hi)) => hi.saturating_sub(lo).saturating_add(1),
            _ => self.count,
        }
    }
}

/// Closed selector for toggling the account switcher drawer in the left rail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant popover toggle state"
)]
pub enum AccountDrawerState {
    /// Account switcher popover closed.
    #[default]
    Closed,
    /// Account switcher popover open.
    Open,
}

/// Mutable view-local workspace state held by [`LuxuryGramShell`](crate::LuxuryGramShell).
#[derive(Debug, Clone)]
pub struct UiWorkspaceState {
    /// Active UI locale parsed from settings (`"en"` or `"ru"`).
    pub locale: Locale,
    /// Current modal overlay.
    pub overlay: ActiveOverlay,
    /// Account switcher popover state in the left rail.
    pub account_drawer: AccountDrawerState,
    /// Full tdesktop-style slide-in hamburger drawer state (`modals/main_menu.rs`).
    pub main_menu_open: ToggleState,
    /// Expanded account accordion inside the hamburger drawer.
    pub main_menu_accounts_expanded: ToggleState,
    /// Right inspector drawer visibility.
    pub inspector_visibility: InspectorVisibility,
    /// Selected tab inside the right inspector drawer.
    pub inspector_tab: InspectorTab,
    /// Optional specific message ID whose edit revisions are highlighted in the inspector.
    pub inspected_message_id: Option<FullMsgId>,
    /// Whether locally hidden regex-filtered messages are temporarily revealed in the active chat.
    pub reveal_filtered: ToggleState,
    /// Resizable dialog column width in logical pixels (`260.0..=540.0`).
    pub dialog_column_width: f32,
    /// Onboarding flow mode (`QR` vs `Phone`).
    pub onboarding_mode: OnboardingMode,
    /// Composer reply/edit/attachment/selection state.
    pub composer: ComposerDraftState,
    /// Cached QR matrix for active `AuthState::QrTokenPending`.
    pub qr_cache: Option<QrMatrixCache>,
    /// Selected row index inside the `Ctrl+K` command palette.
    pub palette_cursor: usize,
    /// Next synthetic toast/attachment ID.
    next_ui_id: u64,
    /// Active transient toast banners (capped to last 4).
    pub toasts: Vec<ToastBanner>,
    /// Inline status/error message from theme parse or onboarding validation.
    pub inline_notice: Option<CompactString>,
    /// Frame render & viewport virtualization metrics.
    pub render_telemetry: LocalRenderTelemetry,
    /// Active Media Viewer lightbox payload and zoom level.
    pub media_viewer: MediaViewerState,
    /// Interactive Message Shot options.
    pub message_shot: MessageShotOptions,
    /// `520x480` Watcher modal state.
    pub watcher_modal: WatcherModalState,
    /// `620px` `FunStat` modal state.
    pub funstat_modal: FunStatModalState,
    /// Most recent JSON backup string exported via `CoreEvent::SettingsBackupReady`.
    pub exported_settings_json: Option<String>,
    /// Show/hide cleartext password reveal state on 2FA / lock screens.
    pub password_revealed: ToggleState,
    /// Try connecting through IPv6 toggle in the Proxy modal.
    pub ipv6_enabled: ToggleState,
    /// Optional RGB accent override picked from the Quick Settings swatch row.
    pub accent_override_rgb: Option<u32>,
    /// Optimistic UI scale preview (`50..=300`) updated synchronously during smooth drag/clicks.
    pub live_scale_override: Option<u16>,
    /// Latest committed UI scale awaiting core persistence confirmation.
    pub pending_scale_commit: Option<u16>,
    /// Staged language choice inside the `LanguagePicker` modal before pressing OK.
    pub pending_locale: Option<Locale>,
    /// Active left-rail section inside the unified two-pane Settings modal.
    pub quick_settings_section: QuickSettingsSection,
}

impl Default for UiWorkspaceState {
    fn default() -> Self {
        Self {
            locale: Locale::En,
            overlay: ActiveOverlay::None,
            account_drawer: AccountDrawerState::Closed,
            main_menu_open: ToggleState::Disabled,
            main_menu_accounts_expanded: ToggleState::Disabled,
            inspector_visibility: InspectorVisibility::Collapsed,
            inspector_tab: InspectorTab::Profile,
            inspected_message_id: None,
            reveal_filtered: ToggleState::Disabled,
            dialog_column_width: 310.0,
            onboarding_mode: OnboardingMode::QrCode,
            composer: ComposerDraftState::default(),
            qr_cache: None,
            palette_cursor: 0,
            next_ui_id: 1,
            toasts: Vec::new(),
            inline_notice: None,
            render_telemetry: LocalRenderTelemetry::default(),
            media_viewer: MediaViewerState::default(),
            message_shot: MessageShotOptions::default(),
            watcher_modal: WatcherModalState::default(),
            funstat_modal: FunStatModalState::default(),
            exported_settings_json: None,
            password_revealed: ToggleState::Disabled,
            ipv6_enabled: ToggleState::Disabled,
            accent_override_rgb: None,
            live_scale_override: None,
            pending_scale_commit: None,
            pending_locale: None,
            quick_settings_section: QuickSettingsSection::General,
        }
    }
}

impl UiWorkspaceState {
    /// Returns the effective UI scale (`live_scale_override` during instant drag/click preview).
    #[must_use]
    pub fn effective_scale(&self, snapshot: &UiSnapshot) -> u16 {
        self.live_scale_override
            .unwrap_or(snapshot.control_center.settings.ui_scale_percent)
            .clamp(50, 300)
    }

    /// Synchronizes locale, accent override, dialog column width, and memoized QR matrix from `snapshot`.
    pub fn sync_from_snapshot(&mut self, snapshot: &UiSnapshot) {
        self.locale = Locale::from_code_or_default(&snapshot.control_center.settings.locale_code);
        self.accent_override_rgb = snapshot.control_center.settings.accent_override_rgb;
        if let Some(pending) = self.pending_scale_commit
            && snapshot.control_center.settings.ui_scale_percent == pending
        {
            self.pending_scale_commit = None;
            if self.live_scale_override == Some(pending) {
                self.live_scale_override = None;
            }
        }
        let width = f32::from(snapshot.control_center.settings.dialog_column_width);
        if (260.0..=540.0).contains(&width) && (self.dialog_column_width - width).abs() > 1.0 {
            self.dialog_column_width = width;
        }
        if let luxurygram_domain::AuthState::QrTokenPending { login_url, .. } = &snapshot.auth {
            let needs_rebuild = self
                .qr_cache
                .as_ref()
                .is_none_or(|cache| cache.source_url != *login_url);
            if needs_rebuild {
                match QrMatrixCache::build(login_url) {
                    Ok(matrix) => self.qr_cache = Some(matrix),
                    Err(err) => self.inline_notice = Some(CompactString::from(err.to_string())),
                }
            }
        } else {
            self.qr_cache = None;
        }
    }

    /// Pushes a bounded toast banner (retaining at most the 4 newest toasts).
    pub fn push_toast(&mut self, message: impl Into<CompactString>, severity: ToastSeverity) {
        let id = self.next_ui_id;
        self.next_ui_id = self.next_ui_id.saturating_add(1);
        if self.toasts.len() >= 4 {
            let _ = self.toasts.remove(0);
        }
        self.toasts.push(ToastBanner {
            id,
            message: message.into(),
            severity,
        });
    }

    /// Removes a toast banner by its monotonic `id`.
    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|toast| toast.id != id);
    }

    /// Toggles message selection membership for bulk forward/delete operations.
    pub fn toggle_message_selection(&mut self, id: FullMsgId) {
        if !self.composer.selected_messages.remove(&id) {
            let _ = self.composer.selected_messages.insert(id);
        } else if self.composer.selected_messages.len() < 2 {
            self.composer.selection_range_active = ToggleState::Disabled;
        }
    }

    /// Toggles local click-to-reveal spoiler state for a timeline message.
    pub fn toggle_spoiler(&mut self, id: FullMsgId) {
        if !self.composer.revealed_spoilers.remove(&id) {
            let _ = self.composer.revealed_spoilers.insert(id);
        }
    }

    /// Updates smoothed frame render timing telemetry.
    pub fn record_render_time_us(&mut self, elapsed_us: u64) {
        self.render_telemetry.last_render_us = elapsed_us;
        self.render_telemetry.total_frames = self.render_telemetry.total_frames.saturating_add(1);
        if self.render_telemetry.frame_ema_us == 0 {
            self.render_telemetry.frame_ema_us = elapsed_us;
        } else {
            self.render_telemetry.frame_ema_us =
                (self.render_telemetry.frame_ema_us * 7 + elapsed_us) / 8;
        }
    }

    /// Stages a synthetic attachment chip in the composer for upload dispatch.
    pub fn stage_attachment(
        &mut self,
        file_name: impl Into<CompactString>,
        size_label: impl Into<CompactString>,
    ) {
        self.stage_attachment_path(None, file_name, size_label);
    }

    /// Stages a local file attachment picked from the OS file dialog onto the draft.
    pub fn stage_attachment_path(
        &mut self,
        file_path: Option<PathBuf>,
        file_name: impl Into<CompactString>,
        size_label: impl Into<CompactString>,
    ) {
        let client_id = self.next_ui_id;
        self.next_ui_id = self.next_ui_id.saturating_add(1);
        self.composer.attachments.push(StagedAttachment {
            client_id,
            file_path,
            file_name: file_name.into(),
            size_label: size_label.into(),
        });
    }
}
