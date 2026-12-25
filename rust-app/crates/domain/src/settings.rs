//! `LuxuryGram` settings schema, Ghost Mode flags, proxy modes, and validation invariants.

use core::fmt;
use std::collections::BTreeMap;

use bitflags::bitflags;
use compact_str::CompactString;
use serde::{Deserialize, Serialize};

use crate::error::DomainError;
use crate::features::{DialogFilterBar, DialogSortMode, HotkeyBinding};
use crate::ids::{AccountId, PeerId};

/// Maximum per-account Ghost Mode overrides stored before falling back to global profile.
pub const MAX_GHOST_ACCOUNT_PROFILES: usize = 64;
/// Maximum allowed JSON settings payload size (`4 MiB` matching C++ `luxury_settings.cpp`).
pub const MAX_SETTINGS_BYTES: usize = 4 * 1024 * 1024;
/// Maximum custom mark length for deleted/edited indicators (`64` UTF-8 bytes/chars cap).
pub const MAX_CUSTOM_MARK_LEN: usize = 64;
/// Maximum multi-account cap for standard accounts (`kMaxAccounts = 100`).
pub const MAX_STANDARD_ACCOUNTS: usize = 100;
/// Maximum multi-account cap when Telegram Premium accounts raise the ceiling (`kPremiumMaxAccounts = 200`).
pub const MAX_PREMIUM_ACCOUNTS: usize = 200;

/// Closed two-variant choice replacing `bool` function arguments (`max-fn-params-bools = 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant switch replacing a raw boolean parameter"
)]
pub enum ToggleState {
    /// Feature or flag is turned off.
    Disabled,
    /// Feature or flag is turned on.
    Enabled,
}

impl ToggleState {
    /// Returns `true` when enabled.
    pub const fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

bitflags! {
    /// Five Ghost Mode packet suppression switches plus Shift-click lock bits.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct GhostFlags: u16 {
        /// Suppress emitting `readHistory` / `readMentions` / `readReactions` / view increments.
        const SUPPRESS_READ_MESSAGES = 1 << 0;
        /// Suppress emitting `stories.readStories`.
        const SUPPRESS_READ_STORIES = 1 << 1;
        /// Suppress emitting `account.updateStatus(offline: false)` online packets.
        const SUPPRESS_ONLINE_PACKETS = 1 << 2;
        /// Suppress emitting `messages.setTyping` and animated-emoji watching actions.
        const SUPPRESS_UPLOAD_PROGRESS = 1 << 3;
        /// Send an explicit offline status packet after any unavoidable online leak.
        const SEND_OFFLINE_AFTER_ONLINE = 1 << 4;
        /// Lock `SUPPRESS_READ_MESSAGES` against master Ghost Mode toggling.
        const LOCK_READ_MESSAGES = 1 << 8;
        /// Lock `SUPPRESS_READ_STORIES` against master Ghost Mode toggling.
        const LOCK_READ_STORIES = 1 << 9;
        /// Lock `SUPPRESS_ONLINE_PACKETS` against master Ghost Mode toggling.
        const LOCK_ONLINE_PACKETS = 1 << 10;
        /// Lock `SUPPRESS_UPLOAD_PROGRESS` against master Ghost Mode toggling.
        const LOCK_UPLOAD_PROGRESS = 1 << 11;
        /// Lock `SEND_OFFLINE_AFTER_ONLINE` against master Ghost Mode toggling.
        const LOCK_OFFLINE_AFTER_ONLINE = 1 << 12;
    }
}

impl GhostFlags {
    /// Mask of the five active packet-suppression bits (excluding lock bits).
    pub const PACKET_MASK: Self = Self::from_bits_truncate(0b0001_1111);

    /// Returns whether any Ghost packet suppression switch is currently active.
    pub const fn any_packet_suppressed(self) -> bool {
        self.intersects(Self::PACKET_MASK)
    }

    /// Applies master toggle while preserving individually Shift-locked bits.
    #[must_use]
    pub fn apply_master_toggle(self, target: ToggleState) -> Self {
        let pairs = [
            (Self::SUPPRESS_READ_MESSAGES, Self::LOCK_READ_MESSAGES),
            (Self::SUPPRESS_READ_STORIES, Self::LOCK_READ_STORIES),
            (Self::SUPPRESS_ONLINE_PACKETS, Self::LOCK_ONLINE_PACKETS),
            (Self::SUPPRESS_UPLOAD_PROGRESS, Self::LOCK_UPLOAD_PROGRESS),
            (
                Self::SEND_OFFLINE_AFTER_ONLINE,
                Self::LOCK_OFFLINE_AFTER_ONLINE,
            ),
        ];
        let mut next = self;
        for (flag, lock) in pairs {
            if !self.contains(lock) {
                next.set(flag, target.is_enabled());
            }
        }
        next
    }
}

/// Policy controlling when outgoing messages default to `silent = true`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum GhostSendWithoutSound {
    /// Always send with notification sound unless manually muted.
    #[default]
    Never,
    /// Send silently whenever Ghost Mode is active for the account.
    InGhostMode,
    /// Always send silently regardless of Ghost Mode.
    Always,
}

/// Policy controlling read-after-send vs scheduled-message send when Ghost Mode suppresses reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum GhostReadBehavior {
    /// Keep chat unread on server even after sending.
    #[default]
    KeepUnread,
    /// Mark chat read after an explicit user send action.
    MarkReadAfterAction,
    /// Route eligible outgoing messages via scheduled `+12s`+ delay to avoid typing/online traces.
    UseScheduledMessages,
}

/// Complete Ghost Mode configuration for one profile (global `0` or an `AccountId`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostProfile {
    /// Active suppression switches and Shift-locks.
    pub flags: GhostFlags,
    /// Silent-send policy.
    pub send_without_sound: GhostSendWithoutSound,
    /// Read/schedule interaction policy.
    pub read_behavior: GhostReadBehavior,
    /// Prompt or temporarily enable Ghost Mode before opening stories.
    pub suggest_before_story: bool,
}

/// Saved snapshot before story-view temporary Ghost override so exact flags/locks restore on close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostStoryRestoreSnapshot {
    /// Account that opened the story.
    pub account: AccountId,
    /// Exact flags and lock mask prior to entering the story viewer.
    pub prior_flags: GhostFlags,
}

/// Global plus per-account Ghost Mode store (capped at [`MAX_GHOST_ACCOUNT_PROFILES`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostConfig {
    /// Master fallback profile used when no per-account override exists.
    pub global: GhostProfile,
    /// Per-account Ghost Mode profiles (max 64 entries).
    pub per_account: BTreeMap<AccountId, GhostProfile>,
    /// Forced CLI `-ghost` mode overriding persisted profiles immediately on startup.
    pub cli_forced: bool,
}

impl GhostConfig {
    /// Resolves the effective Ghost profile for `account`.
    pub fn effective_for(&self, account: AccountId) -> GhostProfile {
        let mut profile = self
            .per_account
            .get(&account)
            .copied()
            .unwrap_or(self.global);
        if self.cli_forced {
            profile.flags.insert(GhostFlags::PACKET_MASK);
        }
        profile
    }

    /// Sets or updates a per-account override while enforcing [`MAX_GHOST_ACCOUNT_PROFILES`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::AccountLimitExceeded`] when inserting a 65th override.
    pub fn set_account_profile(
        &mut self,
        account: AccountId,
        profile: GhostProfile,
    ) -> Result<(), DomainError> {
        if !self.per_account.contains_key(&account)
            && self.per_account.len() >= MAX_GHOST_ACCOUNT_PROFILES
        {
            return Err(DomainError::AccountLimitExceeded {
                max: MAX_GHOST_ACCOUNT_PROFILES,
            });
        }
        self.per_account.insert(account, profile);
        Ok(())
    }
}

bitflags! {
    /// Composer button and hover popup visibility toggles (`show*InMessageField`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct ComposerVisibility: u16 {
        /// Attachment clip button.
        const ATTACH = 1 << 0;
        /// Bot slash-command button.
        const COMMANDS = 1 << 1;
        /// Auto-delete / TTL timer button.
        const TTL = 1 << 2;
        /// Emoji / sticker / GIF button.
        const EMOJI = 1 << 3;
        /// Voice / video note record button.
        const VOICE_OR_ROUND = 1 << 4;
        /// Stars gift button.
        const GIFT = 1 << 5;
        /// AI compose tone button.
        const AI_EDITOR = 1 << 6;
        /// Show attach popup on hover.
        const ATTACH_HOVER_POPUP = 1 << 7;
        /// Show emoji popup on hover.
        const EMOJI_HOVER_POPUP = 1 << 8;
    }
}

impl Default for ComposerVisibility {
    fn default() -> Self {
        Self::ATTACH
            | Self::COMMANDS
            | Self::TTL
            | Self::EMOJI
            | Self::VOICE_OR_ROUND
            | Self::ATTACH_HOVER_POPUP
            | Self::EMOJI_HOVER_POPUP
    }
}

bitflags! {
    /// Core message status and classification bits packed into `SoA` `TimelineColumns`.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct MsgFlags: u32 {
        /// Sent by the active account.
        const OUTGOING = 1 << 0;
        /// Deleted on server and preserved locally by Anti-Recall.
        const DELETED = 1 << 1;
        /// Has captured prior edit revisions.
        const EDITED = 1 << 2;
        /// Sent silently (`silent = true`).
        const SILENT = 1 << 3;
        /// Carries photo, video, audio, document, voice, round, or sticker media.
        const HAS_MEDIA = 1 << 4;
        /// Self-destructing / view-once media whose local TTL preservation fired.
        const VIEW_ONCE = 1 << 5;
        /// Hidden by an active regex filter or shadow-ban rule.
        const FILTERED = 1 << 6;
        /// Pinned in the chat.
        const PINNED = 1 << 7;
        /// Marked read on server.
        const READ = 1 << 8;
        /// Service notification / action message rather than user content.
        const SERVICE = 1 << 9;
        /// Scheduled message pending server delivery.
        const SCHEDULED = 1 << 10;
    }
}

bitflags! {
    /// Anti-Recall, Watcher, and Spy persistence switches.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct SpyToggles: u16 {
        /// Retain deleted messages locally.
        const SAVE_DELETED_MESSAGES = 1 << 0;
        /// Keep saving deleted messages while local passcode lock is active.
        const SAVE_DELETED_EVEN_WHEN_LOCKED = 1 << 1;
        /// Retain deleted messages in bot chats (`saveForBots`).
        const SAVE_FOR_BOTS = 1 << 2;
        /// Retain pre-edit message text revisions (`saveMessagesHistory`).
        const SAVE_EDIT_HISTORY = 1 << 3;
        /// Render locally retained deleted messages semi-transparently.
        const SEMI_TRANSPARENT_DELETED = 1 << 4;
        /// Record server-only presence & profile watch events.
        const TRACK_ONLINE_HISTORY = 1 << 5;
        /// Enable per-chat Watch Media prefetch pipeline.
        const WATCH_MEDIA_ENABLED = 1 << 6;
        /// Exclude windows from OS screen capture (`WDA_EXCLUDEFROMCAPTURE`).
        const STREAMER_MODE = 1 << 7;
        /// Strict receive-only mode blocking all outgoing `MTProto` write RPCs.
        const RECEIVE_ONLY_MODE = 1 << 8;
        /// Refuse initiating or accepting Telegram secret chats (`disableSecretChats`).
        const DISABLE_SECRET_CHATS = 1 << 9;
        /// Bypass client-side `noforwards` copy/save restrictions locally.
        const BYPASS_COPY_PROTECTION = 1 << 10;
    }
}

impl Default for SpyToggles {
    fn default() -> Self {
        Self::SAVE_DELETED_MESSAGES
            | Self::SAVE_EDIT_HISTORY
            | Self::SEMI_TRANSPARENT_DELETED
            | Self::TRACK_ONLINE_HISTORY
            | Self::WATCH_MEDIA_ENABLED
    }
}

bitflags! {
    /// General `LuxuryGram` `QoL`, security, and `feat/*` switches.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct GeneralToggles: u32 {
        /// Strip tracking parameters (`utm_*`, `fbclid`, `si`, etc.) on copy/paste (`feat/links-cache-playback`).
        const STRIP_TRACKING_LINKS = 1 << 0;
        /// Remember playback position for all videos & audio (`feat/links-cache-playback`).
        const REMEMBER_ALL_PLAYBACK_POSITIONS = 1 << 1;
        /// Double DC download/upload concurrency and buffer sizes (`feat/network-speed-poweroff`).
        const NETWORK_SPEED_BOOST = 1 << 2;
        /// Suppress proxy-injected and sponsored chat clutter (`feat/mention-id-proxy-ads` + `disableAds`).
        const DISABLE_ADS_AND_PROXY_SPONSORS = 1 << 3;
        /// Suppress Telegram Stories strip & news feed (`disableStories`).
        const DISABLE_STORIES = 1 << 4;
        /// Disable custom per-chat wallpapers (`disableCustomBackgrounds`).
        const DISABLE_CUSTOM_BACKGROUNDS = 1 << 5;
        /// Hide Premium emoji/status badges (`hidePremiumStatuses`).
        const HIDE_PREMIUM_STATUSES = 1 << 6;
        /// Skip open-link confirmation prompt for safe `http:`/`https:` links only (`disableOpenLinkWarning`).
        const DISABLE_OPEN_LINK_WARNING = 1 << 7;
        /// Remove notification sound/popup delay (`disableNotificationsDelay`).
        const DISABLE_NOTIFICATIONS_DELAY = 1 << 8;
        /// Enable local Premium client features such as `tg://emoji?id=` local preview.
        const LOCAL_PREMIUM = 1 << 9;
        /// Enable quick admin shortcuts in chat header (`quickAdminShortcuts`).
        const QUICK_ADMIN_SHORTCUTS = 1 << 10;
        /// Disable greeting sticker suggestions (`disableGreetingSticker`).
        const DISABLE_GREETING_STICKER = 1 << 11;
        /// Rewrite embed links (`fixupx`, `kktiktok`, `vxreddit`, `kkclip`, `phixiv`).
        const IMPROVE_LINK_PREVIEWS = 1 << 12;
        /// Hide "All Chats" folder tab (`hideAllChatsFolder`).
        const HIDE_ALL_CHATS_FOLDER = 1 << 13;
        /// Hide unread counters on folder tabs and chat rows (`hideNotificationCounters`).
        const HIDE_NOTIFICATION_COUNTERS = 1 << 14;
        /// Hide OS taskbar/tray unread badge (`hideNotificationBadge`).
        const HIDE_NOTIFICATION_BADGE = 1 << 15;
        /// Remove selection cap (`disableChatSelectionLimit`).
        const DISABLE_CHAT_SELECTION_LIMIT = 1 << 16;
        /// Use compact icon-only multi-selection bar (`compactSelectionToolbar`).
        const COMPACT_SELECTION_TOOLBAR = 1 << 17;
        /// Enable `WebApp` local loopback DPI-bypass proxy (`webAppProxyBypass`).
        const WEBAPP_PROXY_BYPASS = 1 << 18;
        /// Enable Zalgo / abusive combining-mark filter (`filterZalgo`).
        const FILTER_ZALGO = 1 << 19;
        /// Hide messages from blocked users in groups (`hideFromBlocked`).
        const HIDE_FROM_BLOCKED = 1 << 20;
        /// Show seconds in message timestamps (`showMessageSeconds`).
        const SHOW_MESSAGE_SECONDS = 1 << 21;
        /// Show seconds in last-seen strings (`showLastSeenSeconds`).
        const SHOW_LAST_SEEN_SECONDS = 1 << 22;
        /// Collapse similar channels strip (`collapseSimilarChannels`).
        const COLLAPSE_SIMILAR_CHANNELS = 1 << 23;
        /// Hide similar channels completely including search (`hideSimilarChannels`).
        const HIDE_SIMILAR_CHANNELS = 1 << 24;
        /// Replace bottom text marks with icons (`replaceBottomInfoWithIcons`).
        const REPLACE_BOTTOM_INFO_WITH_ICONS = 1 << 25;
        /// Extract adaptive accent palette from album/profile artwork (`adaptiveCoverColor`).
        const ADAPTIVE_COVER_COLOR = 1 << 26;
        /// Enable UI animations (`interfaceAnimations`).
        const INTERFACE_ANIMATIONS = 1 << 27;
        /// Enable Windows 11 Mica Alt backdrop (`micaBackdrop`).
        const MICA_BACKDROP = 1 << 28;
        /// Shrink folder tabs proportionally so every folder fits cleanly without horizontal overflow.
        const FIT_ALL_FOLDER_TABS = 1 << 29;
        /// Periodically export settings backup into Saved Messages.
        const AUTO_BACKUP_SETTINGS_TO_SAVED = 1 << 30;
    }
}

impl Default for GeneralToggles {
    fn default() -> Self {
        Self::STRIP_TRACKING_LINKS
            | Self::REMEMBER_ALL_PLAYBACK_POSITIONS
            | Self::DISABLE_ADS_AND_PROXY_SPONSORS
            | Self::FILTER_ZALGO
            | Self::ADAPTIVE_COVER_COLOR
            | Self::INTERFACE_ANIMATIONS
            | Self::MICA_BACKDROP
    }
}

/// Display format for Peer ID pills in profile & chat header (`ShowPeerId`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ShowPeerIdMode {
    /// Hide numeric peer IDs.
    #[default]
    Hidden,
    /// Show raw Telegram API peer ID.
    TelegramApi,
    /// Show Bot API signed peer ID (`-100...` for channels/supergroups).
    BotApi,
}

/// Channel bottom action button configuration (`channelBottomButton`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ChannelBottomButton {
    /// Hide bottom button.
    Hidden,
    /// Mute/Unmute toggle.
    MuteUnmute,
    /// Show Discuss button when linked group exists, else Mute/Unmute.
    #[default]
    DiscussWithFallback,
}

/// Supported translation providers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum TranslatorProvider {
    /// Built-in Telegram translation RPC.
    #[default]
    Telegram,
    /// Google Translate HTML endpoint.
    Google,
    /// Yandex Translate JSON endpoint.
    Yandex,
    /// OS-native translation engine.
    Native,
}

/// Built-in curated GPUI theme presets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ThemePreset {
    /// Signature Luxury Midnight / Obsidian Gold dark theme.
    ObsidianGold,
    /// Telegram Desktop Classic Dark (`night.tdesktop-theme`).
    #[default]
    ClassicDark,
    /// Tinted Deep Blue / Twilight dark theme.
    TintedBlue,
    /// Crisp Daylight light theme.
    Daylight,
}

/// Twelve bundled `LuxuryGram` application icon variants (`Telegram/Resources/art/luxury/*`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AppIconKind {
    /// Signature `LuxuryGram` default icon.
    #[default]
    Default,
    /// Alternative `LuxuryGram` icon.
    Alt,
    /// Discord-inspired icon.
    Discord,
    /// Spotify-inspired icon.
    Spotify,
    /// Extera-inspired icon.
    Extera,
    /// Minimal Nothing-style dot icon.
    Nothing,
    /// Bard-inspired icon.
    Bard,
    /// YaPlus-inspired icon.
    YaPlus,
    /// Retro Windows 95 icon.
    Win95,
    /// Chibi variant 1.
    Chibi,
    /// Chibi variant 2.
    Chibi2,
    /// Extera variant 2.
    Extera2,
}

/// Visibility mode for configurable context menu items.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ContextMenuVisibility {
    /// Never show item.
    Hidden,
    /// Always show item.
    #[default]
    Visible,
    /// Show only when Ctrl or Shift modifier is held.
    VisibleWithModifier,
}

/// Built-in WebSocket `MTProto` transport mode (`mtproto_websocket_logic`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum WsTransportMode {
    /// Disable WebSocket transport; use direct TCP / proxy only.
    Off,
    /// Automatically race direct TCP and fall back to `wss://kws*` on stall/block.
    #[default]
    Auto,
    /// Prefer `wss://kws*` WebSocket `MTProto` transport whenever proxy is disabled.
    Always,
}

/// Optional username/password proxy credentials (redacted in `Debug`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyAuth {
    /// Proxy username.
    pub username: CompactString,
    /// Proxy password (redacted when formatted with `Debug`).
    pub password: CompactString,
}

impl fmt::Debug for ProxyAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyAuth")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// Supported `MTProto` and tunnel proxy modes.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ProxyConfig {
    /// Direct connection without proxy.
    #[default]
    Disabled,
    /// Follow operating-system proxy settings.
    System,
    /// SOCKS5 proxy (`socks5://`).
    Socks5 {
        /// Proxy hostname or IP.
        host: CompactString,
        /// TCP port.
        port: u16,
        /// Optional SOCKS5 credentials.
        auth: Option<ProxyAuth>,
    },
    /// HTTP CONNECT tunnel proxy.
    Http {
        /// Proxy hostname or IP.
        host: CompactString,
        /// TCP port.
        port: u16,
        /// Optional Basic auth credentials.
        auth: Option<ProxyAuth>,
    },
    /// Telegram `MTProto` obfuscated/fake-TLS proxy (`dd` / `ee` hex secret).
    Mtproto {
        /// Proxy hostname or IP.
        host: CompactString,
        /// TCP port.
        port: u16,
        /// Lowercase hex-encoded `MTProto` secret (redacted in logs).
        secret_hex: CompactString,
    },
    /// Telegram Web proxy (`webAddress` + `webBasePath`).
    Web {
        /// Gateway address.
        web_address: CompactString,
        /// TCP port.
        port: u16,
        /// HTTP base path.
        web_base_path: CompactString,
    },
    /// `VMess` tunnel endpoint bridged through a local loopback SOCKS5/HTTP forwarder.
    Vmess {
        /// Full `vmess://...` URI (redacted in `Debug` logs).
        uri: String,
        /// Parsed upstream server hostname or IP.
        host: CompactString,
        /// Parsed upstream TCP port.
        port: u16,
    },
    /// VLESS tunnel endpoint bridged through a local loopback SOCKS5/HTTP forwarder.
    Vless {
        /// Full `vless://...` URI (redacted in `Debug` logs).
        uri: String,
        /// Parsed upstream server hostname or IP.
        host: CompactString,
        /// Parsed upstream TCP port.
        port: u16,
    },
}

impl fmt::Debug for ProxyConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => write!(f, "Disabled"),
            Self::System => write!(f, "System"),
            Self::Socks5 { host, port, auth } => f
                .debug_struct("Socks5")
                .field("host", host)
                .field("port", port)
                .field("auth", auth)
                .finish(),
            Self::Http { host, port, auth } => f
                .debug_struct("Http")
                .field("host", host)
                .field("port", port)
                .field("auth", auth)
                .finish(),
            Self::Mtproto { host, port, .. } => f
                .debug_struct("Mtproto")
                .field("host", host)
                .field("port", port)
                .field("secret_hex", &"<redacted>")
                .finish(),
            Self::Web {
                web_address,
                port,
                web_base_path,
            } => f
                .debug_struct("Web")
                .field("web_address", web_address)
                .field("port", port)
                .field("web_base_path", web_base_path)
                .finish(),
            Self::Vmess { host, port, .. } => f
                .debug_struct("Vmess")
                .field("host", host)
                .field("port", port)
                .field("uri", &"<redacted>")
                .finish(),
            Self::Vless { host, port, .. } => f
                .debug_struct("Vless")
                .field("host", host)
                .field("port", port)
                .field("uri", &"<redacted>")
                .finish(),
        }
    }
}

impl ProxyConfig {
    /// Validates structural invariants such as non-empty host and valid port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidProxy`] if a host is empty, port is `0`, or `MTProto` secret
    /// is empty / non-hex.
    pub fn validate(&self) -> Result<(), DomainError> {
        match self {
            Self::Disabled | Self::System => Ok(()),
            Self::Socks5 { host, port, .. } | Self::Http { host, port, .. } => {
                if host.trim().is_empty() || *port == 0 {
                    return Err(DomainError::InvalidProxy {
                        reason: "proxy host must be non-empty and port non-zero",
                    });
                }
                Ok(())
            }
            Self::Mtproto {
                host,
                port,
                secret_hex,
            } => {
                if host.trim().is_empty() || *port == 0 {
                    return Err(DomainError::InvalidProxy {
                        reason: "mtproto host must be non-empty and port non-zero",
                    });
                }
                if secret_hex.len() < 32 || !secret_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(DomainError::InvalidProxy {
                        reason: "mtproto secret must be at least 32 hex chars",
                    });
                }
                Ok(())
            }
            Self::Web {
                web_address, port, ..
            } => {
                if web_address.trim().is_empty() || *port == 0 {
                    return Err(DomainError::InvalidProxy {
                        reason: "web proxy address must be non-empty and port non-zero",
                    });
                }
                Ok(())
            }
            Self::Vmess { uri, host, port } => {
                let trimmed = uri.trim();
                if !trimmed.starts_with("vmess://") || host.trim().is_empty() || *port == 0 {
                    return Err(DomainError::InvalidProxy {
                        reason: "vmess proxy requires `vmess://` URI, non-empty host, and non-zero port",
                    });
                }
                Ok(())
            }
            Self::Vless { uri, host, port } => {
                let trimmed = uri.trim();
                if !trimmed.starts_with("vless://") || host.trim().is_empty() || *port == 0 {
                    return Err(DomainError::InvalidProxy {
                        reason: "vless proxy requires `vless://` URI, non-empty host, and non-zero port",
                    });
                }
                Ok(())
            }
        }
    }

    /// Returns whether an explicit non-system proxy is configured.
    pub const fn is_explicit_proxy(&self) -> bool {
        !matches!(self, Self::Disabled | Self::System)
    }
}

/// Complete persisted `LuxuryGram` application settings (`luxury_settings.json` equivalent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LuxurySettings {
    /// Active built-in GPUI theme preset.
    pub theme_preset: ThemePreset,
    /// Optional custom accent override (`0x00RRGGBB`), `None` to use preset accent.
    #[serde(default)]
    pub accent_override_rgb: Option<u32>,
    /// Active `LuxuryGram` app icon variant.
    pub app_icon: AppIconKind,
    /// Ghost Mode global & per-account configuration.
    pub ghost: GhostConfig,
    /// Anti-Recall, Watcher, and Streamer Mode switches.
    pub spy: SpyToggles,
    /// General `LuxuryGram` features including `feat/*` additions.
    pub general: GeneralToggles,
    /// Composer toolbar & hover popup visibility bits.
    pub composer_visibility: ComposerVisibility,
    /// Numeric peer ID rendering mode.
    pub show_peer_id: ShowPeerIdMode,
    /// Channel bottom bar mode.
    pub channel_bottom_button: ChannelBottomButton,
    /// Active translation provider.
    pub translator_provider: TranslatorProvider,
    /// Built-in WebSocket `MTProto` transport mode.
    pub ws_transport_mode: WsTransportMode,
    /// Active proxy selection.
    pub proxy: ProxyConfig,
    /// Accounts explicitly powered off via `feat/network-speed-poweroff`.
    pub powered_off_accounts: Vec<AccountId>,
    /// Dialog list ordering mode.
    pub dialog_sort_mode: DialogSortMode,
    /// Quick dialog list filter pill selection.
    pub dialog_filter_bar: DialogFilterBar,
    /// Chats concealed inside the hidden-chats vault.
    pub hidden_chats: Vec<PeerId>,
    /// Account slots concealed inside the hidden-accounts vault.
    pub hidden_accounts: Vec<AccountId>,
    /// Configured global shortcut bindings.
    pub hotkeys: Vec<HotkeyBinding>,
    /// Avatar corner radius (`0..=23`, where `23` is full circle).
    pub avatar_corners: u8,
    /// Context/popup menu corner radius (`2..=18`).
    pub menu_radius: u8,
    /// Message bubble corner radius (`0..=16`).
    pub message_bubble_radius: u8,
    /// Bubble max width multiplier (`1.00..=4.00`).
    pub wide_multiplier: f32,
    /// Dialog list column width (`260..=540`).
    pub dialog_column_width: u16,
    /// Monospace font family override for `code`/`pre`/Peer ID pills.
    pub mono_font: CompactString,
    /// Custom marker appended/shown on deleted messages (default `"🧹"`).
    pub deleted_mark: CompactString,
    /// Custom marker shown on edited messages (default `"edited"`).
    pub edited_mark: CompactString,
    /// Active UI language code (`"en"` or `"ru"`).
    pub locale_code: CompactString,
    /// UI scale percentage (`50..=300`, default `100`).
    pub ui_scale_percent: u16,
}

impl Default for LuxurySettings {
    fn default() -> Self {
        Self {
            theme_preset: ThemePreset::ClassicDark,
            accent_override_rgb: None,
            app_icon: AppIconKind::Default,
            ghost: GhostConfig::default(),
            spy: SpyToggles::default(),
            general: GeneralToggles::default(),
            composer_visibility: ComposerVisibility::default(),
            show_peer_id: ShowPeerIdMode::Hidden,
            channel_bottom_button: ChannelBottomButton::DiscussWithFallback,
            translator_provider: TranslatorProvider::Telegram,
            ws_transport_mode: WsTransportMode::Auto,
            proxy: ProxyConfig::Disabled,
            powered_off_accounts: Vec::new(),
            dialog_sort_mode: DialogSortMode::Default,
            dialog_filter_bar: DialogFilterBar::All,
            hidden_chats: Vec::new(),
            hidden_accounts: Vec::new(),
            hotkeys: Vec::new(),
            avatar_corners: 23,
            menu_radius: 10,
            message_bubble_radius: 16,
            wide_multiplier: 1.0,
            dialog_column_width: 340,
            mono_font: CompactString::const_new("Cascadia Mono"),
            deleted_mark: CompactString::const_new("🧹"),
            edited_mark: CompactString::const_new("edited"),
            locale_code: CompactString::const_new("en"),
            ui_scale_percent: 100,
        }
    }
}

impl LuxurySettings {
    /// Validates numeric ranges, string caps, and proxy integrity.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError`] if any numeric bound, mark length, account cap, or proxy fails validation.
    pub fn validate(&self) -> Result<(), DomainError> {
        self.proxy.validate()?;
        if self.ghost.per_account.len() > MAX_GHOST_ACCOUNT_PROFILES {
            return Err(DomainError::AccountLimitExceeded {
                max: MAX_GHOST_ACCOUNT_PROFILES,
            });
        }
        if self.powered_off_accounts.len() > MAX_PREMIUM_ACCOUNTS {
            return Err(DomainError::AccountLimitExceeded {
                max: MAX_PREMIUM_ACCOUNTS,
            });
        }
        if self.avatar_corners > 23 {
            return Err(DomainError::OutOfRange {
                field: "avatar_corners",
                value: self.avatar_corners.to_string(),
                min: "0",
                max: "23",
            });
        }
        if !(2..=18).contains(&self.menu_radius) {
            return Err(DomainError::OutOfRange {
                field: "menu_radius",
                value: self.menu_radius.to_string(),
                min: "2",
                max: "18",
            });
        }
        if self.message_bubble_radius > 16 {
            return Err(DomainError::OutOfRange {
                field: "message_bubble_radius",
                value: self.message_bubble_radius.to_string(),
                min: "0",
                max: "16",
            });
        }
        if !self.wide_multiplier.is_finite()
            || self.wide_multiplier < 1.0
            || self.wide_multiplier > 4.0
        {
            return Err(DomainError::OutOfRange {
                field: "wide_multiplier",
                value: self.wide_multiplier.to_string(),
                min: "1.0",
                max: "4.0",
            });
        }
        if !(260..=540).contains(&self.dialog_column_width) {
            return Err(DomainError::OutOfRange {
                field: "dialog_column_width",
                value: self.dialog_column_width.to_string(),
                min: "260",
                max: "540",
            });
        }
        if !(50..=300).contains(&self.ui_scale_percent) {
            return Err(DomainError::OutOfRange {
                field: "ui_scale_percent",
                value: self.ui_scale_percent.to_string(),
                min: "50",
                max: "300",
            });
        }
        if let Some(rgb) = self.accent_override_rgb
            && rgb > 0x00FF_FFFF
        {
            return Err(DomainError::OutOfRange {
                field: "accent_override_rgb",
                value: format!("0x{rgb:08X}"),
                min: "0x000000",
                max: "0xFFFFFF",
            });
        }
        if self.deleted_mark.chars().count() > MAX_CUSTOM_MARK_LEN {
            return Err(DomainError::InvalidLength {
                field: "deleted_mark",
                actual: self.deleted_mark.chars().count(),
                min: 0,
                max: MAX_CUSTOM_MARK_LEN,
            });
        }
        if self.edited_mark.chars().count() > MAX_CUSTOM_MARK_LEN {
            return Err(DomainError::InvalidLength {
                field: "edited_mark",
                actual: self.edited_mark.chars().count(),
                min: 0,
                max: MAX_CUSTOM_MARK_LEN,
            });
        }
        self.validate_hotkeys_and_hidden()
    }

    fn validate_hotkeys_and_hidden(&self) -> Result<(), DomainError> {
        if self.hidden_accounts.len() > MAX_PREMIUM_ACCOUNTS {
            return Err(DomainError::AccountLimitExceeded {
                max: MAX_PREMIUM_ACCOUNTS,
            });
        }
        if self.hidden_chats.len() > 1024 {
            return Err(DomainError::InvalidLength {
                field: "hidden_chats",
                actual: self.hidden_chats.len(),
                min: 0,
                max: 1024,
            });
        }
        if self.hotkeys.len() > 64 {
            return Err(DomainError::InvalidLength {
                field: "hotkeys",
                actual: self.hotkeys.len(),
                min: 0,
                max: 64,
            });
        }
        for (idx, binding) in self.hotkeys.iter().enumerate() {
            let trimmed = binding.chord.trim();
            if trimmed.is_empty() || trimmed.len() > 64 {
                return Err(DomainError::InvalidLength {
                    field: "hotkey_chord",
                    actual: trimmed.len(),
                    min: 1,
                    max: 64,
                });
            }
            if self.hotkeys[..idx]
                .iter()
                .any(|prev| prev.chord.trim().eq_ignore_ascii_case(trimmed))
            {
                return Err(DomainError::OutOfRange {
                    field: "hotkey_chord",
                    value: binding.chord.to_string(),
                    min: "unique",
                    max: "unique",
                });
            }
        }
        Ok(())
    }
}
