//! Embedded `LuxuryGram` PNG/SVG icon descriptors and inline image decoding helpers.
//!
//! All `"icons/..."` logical paths resolve through [`LuxuryAssetSource`](gpui::AssetSource) in
//! `crates/app` and degrade gracefully with styled fallback badges when run under headless
//! `gpui::TestApp`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gpui::{
    AnyElement, FontWeight, Image, ImageFormat, ImageSource, IntoElement as _, ObjectFit,
    ParentElement as _, Rgba, SharedString, Styled as _, StyledImage as _, div, img, px, svg,
};
use luxurygram_domain::models::FolderIcon;
use luxurygram_domain::settings::AppIconKind;

use crate::icon_tint::build_raster_icon_source;
#[cfg(test)]
pub(crate) use crate::icon_tint::{is_tintable_ui_png, tint_rgba_to_bgra_image};
use crate::theme::LuxuryTheme;

/// Synced LuxuryGram-branded PNG and SVG asset paths under `assets/icons/ui/luxury/`.
pub mod luxury_icons {
    /// Burnt / TTL self-destruct badge (`burnt.png`).
    pub const BURNT: &str = "icons/ui/luxury/burnt.png";
    /// Channel badge (`channel.png`).
    pub const CHANNEL: &str = "icons/ui/luxury/channel.png";
    /// Mutual contacts indicator (`contacts_mutual.png`).
    pub const CONTACTS_MUTUAL: &str = "icons/ui/luxury/contacts_mutual.png";
    /// Anti-Recall edited badge (`edited.png`).
    pub const EDITED: &str = "icons/ui/luxury/edited.png";
    /// Edits history timeline icon (`edits_history.png`).
    pub const EDITS_HISTORY: &str = "icons/ui/luxury/edits_history.png";
    /// Master Ghost Mode icon (`ghost.png`).
    pub const GHOST: &str = "icons/ui/luxury/ghost.png";
    /// Global Ghost Mode profile icon (`ghost_mode_global.png`).
    pub const GHOST_GLOBAL: &str = "icons/ui/luxury/ghost_mode_global.png";
    /// Tray Ghost icon (`ghost_tray.png`).
    pub const GHOST_TRAY: &str = "icons/ui/luxury/ghost_tray.png";
    /// Local read mark icon (`lread.png`).
    pub const LOCAL_READ: &str = "icons/ui/luxury/lread.png";
    /// Missing album artwork placeholder SVG (`nocover.svg`).
    pub const NO_COVER_SVG: &str = "icons/ui/luxury/nocover.svg";
    /// Repeat message icon (`repeat.png`).
    pub const REPEAT: &str = "icons/ui/luxury/repeat.png";
    /// Server read mark icon (`sread.png`).
    pub const SERVER_READ: &str = "icons/ui/luxury/sread.png";
    /// Streamer Mode capture shield icon (`streamer.png`).
    pub const STREAMER: &str = "icons/ui/luxury/streamer.png";
    /// Scroll to beginning of chat icon (`to_beginning.png`).
    pub const TO_BEGINNING: &str = "icons/ui/luxury/to_beginning.png";
    /// Top bar admins filter icon (`top_bar_admins.png`).
    pub const TOP_BAR_ADMINS: &str = "icons/ui/luxury/top_bar_admins.png";
    /// Top bar recent actions icon (`top_bar_recent_actions.png`).
    pub const TOP_BAR_RECENT_ACTIONS: &str = "icons/ui/luxury/top_bar_recent_actions.png";
    /// Anti-Recall deleted bin badge (`trash_bin.png`).
    pub const TRASH_BIN: &str = "icons/ui/luxury/trash_bin.png";
    /// Composer attachment button icon (`message_field/attach.png`).
    pub const MSG_ATTACH: &str = "icons/ui/luxury/message_field/attach.png";
    /// Composer bot commands button icon (`message_field/commands.png`).
    pub const MSG_COMMANDS: &str = "icons/ui/luxury/message_field/commands.png";
    /// Composer emoji drawer icon (`message_field/emoji.png`).
    pub const MSG_EMOJI: &str = "icons/ui/luxury/message_field/emoji.png";
    /// Composer TTL timer icon (`message_field/ttl.png`).
    pub const MSG_TTL: &str = "icons/ui/luxury/message_field/ttl.png";
    /// Composer voice/round icon (`message_field/voice.png`).
    pub const MSG_VOICE: &str = "icons/ui/luxury/message_field/voice.png";
}

/// Synced common UI icons under `assets/icons/ui/common/`.
pub mod common_icons {
    /// Archive / Hidden Vault icon (`archive.png`).
    pub const ARCHIVE: &str = "icons/ui/common/archive.png";
    /// Back navigation arrow (`back.png`).
    pub const BACK: &str = "icons/ui/common/back.png";
    /// Voice/video call button (`call.png`).
    pub const CALL: &str = "icons/ui/common/call.png";
    /// Chat bubble icon (`chat.png`).
    pub const CHAT: &str = "icons/ui/common/chat.png";
    /// Chats list icon (`chats.png`).
    pub const CHATS: &str = "icons/ui/common/chats.png";
    /// Monochrome checkmark SVG (`check.svg`).
    pub const CHECK_SVG: &str = "icons/ui/common/check.svg";
    /// Outgoing single check (`check_sent.png`).
    pub const CHECK_SENT: &str = "icons/ui/common/check_sent.png";
    /// Outgoing double checks (`checks.png`).
    pub const CHECKS: &str = "icons/ui/common/checks.png";
    /// Monochrome close SVG (`close.svg`).
    pub const CLOSE_SVG: &str = "icons/ui/common/close.svg";
    /// Copy action icon (`copy.png`).
    pub const COPY: &str = "icons/ui/common/copy.png";
    /// Delete action icon (`delete.png`).
    pub const DELETE: &str = "icons/ui/common/delete.png";
    /// Scroll down arrow (`down_arrow.png`).
    pub const DOWN_ARROW: &str = "icons/ui/common/down_arrow.png";
    /// Downloads action icon (`download.png`).
    pub const DOWNLOAD: &str = "icons/ui/common/download.png";
    /// Eye / Watch / Reveal icon (`eye.png`).
    pub const EYE: &str = "icons/ui/common/eye.png";
    /// Eye-off monochrome SVG (`eye_off.svg`).
    pub const EYE_OFF_SVG: &str = "icons/ui/common/eye_off.svg";
    /// Eyedropper / Appearance palette SVG (`icons/ui/folders/folders_palette.svg`).
    pub const FOLDERS_PALETTE_SVG: &str = "icons/ui/folders/folders_palette.svg";
    /// Forward action icon (`forward.png`).
    pub const FORWARD: &str = "icons/ui/common/forward.png";
    /// Monochrome QR center paper-plane icon (`intro_qr_plane.png`).
    pub const INTRO_QR_PLANE: &str = "icons/ui/common/intro_qr_plane.png";
    /// Lock / Hide icon (`lock.png`).
    pub const LOCK: &str = "icons/ui/common/lock.png";
    /// Media / Message Shot icon (`media.png`).
    pub const MEDIA: &str = "icons/ui/common/media.png";
    /// Monochrome menu SVG (`menu.svg`).
    pub const MENU_SVG: &str = "icons/ui/common/menu.svg";
    /// Monochrome mute SVG (`mute.svg`).
    pub const MUTE_SVG: &str = "icons/ui/common/mute.svg";
    /// Pause icon (`pause.png`).
    pub const PAUSE: &str = "icons/ui/common/pause.png";
    /// Pin icon (`pin.png`).
    pub const PIN: &str = "icons/ui/common/pin.png";
    /// Play icon (`play.png`).
    pub const PLAY: &str = "icons/ui/common/play.png";
    /// Profile inspector icon (`profile.png`).
    pub const PROFILE: &str = "icons/ui/common/profile.png";
    /// Reply icon (`reply.png`).
    pub const REPLY: &str = "icons/ui/common/reply.png";
    /// Search icon (`search.png`).
    pub const SEARCH: &str = "icons/ui/common/search.png";
    /// Drawer section icon: Chat (`section_chat.svg`).
    pub const SECTION_CHAT: &str = "icons/ui/common/section_chat.svg";
    /// Drawer section icon: Folders (`section_folders.svg`).
    pub const SECTION_FOLDERS: &str = "icons/ui/common/section_folders.svg";
    /// Drawer section icon: Info (`section_info.svg`).
    pub const SECTION_INFO: &str = "icons/ui/common/section_info.svg";
    /// Drawer section icon: Language (`section_language.svg`).
    pub const SECTION_LANGUAGE: &str = "icons/ui/common/section_language.svg";
    /// Drawer section icon: Notifications (`section_notifications.svg`).
    pub const SECTION_NOTIFICATIONS: &str = "icons/ui/common/section_notifications.svg";
    /// Drawer section icon: Privacy (`section_privacy.svg`).
    pub const SECTION_PRIVACY: &str = "icons/ui/common/section_privacy.svg";
    /// Drawer section icon: Settings (`section_settings.svg`).
    pub const SECTION_SETTINGS: &str = "icons/ui/common/section_settings.svg";
    /// Drawer section icon: Stickers (`section_stickers.svg`).
    pub const SECTION_STICKERS: &str = "icons/ui/common/section_stickers.svg";
    /// Select Between / Selection icon (`select.png`).
    pub const SELECT: &str = "icons/ui/common/select.png";
    /// Send icon (`send.png`).
    pub const SEND: &str = "icons/ui/common/send.png";
    /// Settings gear icon (`settings.png`).
    pub const SETTINGS: &str = "icons/ui/common/settings.png";
    /// Stealth / Anonymous badge icon (`stealth.png`).
    pub const STEALTH: &str = "icons/ui/common/stealth.png";
    /// Top-bar search icon (`top_bar_search.png`).
    pub const TOP_BAR_SEARCH: &str = "icons/ui/common/top_bar_search.png";
    /// Translate action icon (`translate.png`).
    pub const TRANSLATE: &str = "icons/ui/common/translate.png";
    /// Monochrome unmute SVG (`unmute.svg`).
    pub const UNMUTE_SVG: &str = "icons/ui/common/unmute.svg";
    /// Unpin icon (`unpin.png`).
    pub const UNPIN: &str = "icons/ui/common/unpin.png";
}

const CUSTOM_FOLDER_SVGS: [&str; 24] = [
    "icons/ui/folders/folders_favorite.svg",
    "icons/ui/folders/folders_work.svg",
    "icons/ui/folders/folders_study.svg",
    "icons/ui/folders/folders_game.svg",
    "icons/ui/folders/folders_music.svg", // fallback mapped cleanly below
    "icons/ui/folders/folders_love.svg",
    "icons/ui/folders/folders_home.svg",
    "icons/ui/folders/folders_travel.svg",
    "icons/ui/folders/folders_trade.svg",
    "icons/ui/folders/folders_money.svg",
    "icons/ui/folders/folders_book.svg",
    "icons/ui/folders/folders_cat.svg",
    "icons/ui/folders/folders_crown.svg",
    "icons/ui/folders/folders_flower.svg",
    "icons/ui/folders/folders_light.svg",
    "icons/ui/folders/folders_like.svg",
    "icons/ui/folders/folders_mask.svg",
    "icons/ui/folders/folders_note.svg",
    "icons/ui/folders/folders_palette.svg",
    "icons/ui/folders/folders_party.svg",
    "icons/ui/folders/folders_setup.svg",
    "icons/ui/folders/folders_sport.svg",
    "icons/ui/folders/folders_unmuted.svg",
    "icons/ui/folders/folders_airplane.svg",
];

/// Descriptor pairing an embedded `AssetSource` icon path with an accessible fallback glyph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiIconRef {
    /// Logical asset URI under `"icons/..."`.
    pub path: &'static str,
    /// Compact fallback glyph rendered when `AssetSource` is absent (e.g., headless tests).
    pub fallback_glyph: &'static str,
    /// Logical square size in pixels.
    pub size_px: f32,
}

impl UiIconRef {
    /// Creates an icon descriptor with explicit asset path, fallback glyph, and pixel size.
    #[must_use]
    pub const fn new(path: &'static str, fallback_glyph: &'static str, size_px: f32) -> Self {
        Self {
            path,
            fallback_glyph,
            size_px,
        }
    }
}

/// Maps each [`AppIconKind`] variant to its real embedded PNG/SVG asset path under `"icons/"`.
#[must_use]
pub const fn app_icon_asset_path(kind: AppIconKind) -> &'static str {
    match kind {
        AppIconKind::Alt => "icons/alt/app.svg",
        AppIconKind::Discord => "icons/discord/app.svg",
        AppIconKind::Spotify => "icons/spotify/app.svg",
        AppIconKind::Extera => "icons/extera/app.svg",
        AppIconKind::Nothing => "icons/nothing/app.svg",
        AppIconKind::Bard => "icons/bard/app.svg",
        AppIconKind::YaPlus => "icons/yaplus/app.svg",
        AppIconKind::Win95 => "icons/win95/app.png",
        AppIconKind::Chibi => "icons/chibi/app.png",
        AppIconKind::Chibi2 => "icons/chibi2/app.png",
        AppIconKind::Extera2 => "icons/extera2/app.svg",
        _ => "icons/default/app.png",
    }
}

/// Maps a [`FolderIcon`] variant to its real monochrome SVG icon under `"icons/ui/folders/"`.
#[must_use]
pub fn folder_icon_asset_path(icon: FolderIcon) -> &'static str {
    match icon {
        FolderIcon::All => "icons/ui/folders/folders_all.svg",
        FolderIcon::Contacts => "icons/ui/folders/folders_private.svg",
        FolderIcon::Groups => "icons/ui/folders/folders_group.svg",
        FolderIcon::Channels => "icons/ui/folders/folders_channels.svg",
        FolderIcon::Bots => "icons/ui/folders/folders_bots.svg",
        FolderIcon::Unread => "icons/ui/folders/folders_unread.svg",
        FolderIcon::Custom(code) => {
            let ix = usize::try_from(code).unwrap_or(0) % CUSTOM_FOLDER_SVGS.len();
            let candidate = CUSTOM_FOLDER_SVGS[ix];
            if candidate.ends_with("folders_music.svg") {
                "icons/ui/folders/folders_custom.svg"
            } else {
                candidate
            }
        }
        _ => "icons/ui/folders/folders_custom.svg",
    }
}

/// Renders a PNG/multi-color SVG asset from `AssetSource` with a crisp styled fallback in tests.
#[must_use]
pub fn raster_icon(
    path: &'static str,
    size_px: f32,
    fallback_glyph: &'static str,
    fallback_color: Rgba,
) -> AnyElement {
    let glyph = SharedString::from(fallback_glyph);
    let source = build_raster_icon_source(path, fallback_color);
    img(source)
        .size(px(size_px))
        .object_fit(ObjectFit::Contain)
        .with_fallback(move || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(size_px))
                .text_color(fallback_color)
                .text_size(px((size_px * 0.78).max(11.0)))
                .font_weight(FontWeight::MEDIUM)
                .child(glyph.clone())
                .into_any_element()
        })
        .into_any_element()
}

/// Renders a monochrome SVG icon tinted by `color`, defaulting cleanly if asset bytes are absent.
#[must_use]
pub fn themed_svg_icon(path: &'static str, size_px: f32, color: Rgba) -> AnyElement {
    svg()
        .path(path)
        .size(px(size_px))
        .text_color(color)
        .into_any_element()
}

/// Renders a [`UiIconRef`] choosing monochrome SVG tinting for `.svg` or `raster_icon` for `.png`.
#[must_use]
pub fn render_ui_icon(icon: UiIconRef, color: Rgba) -> AnyElement {
    if std::path::Path::new(icon.path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(icon.size_px))
            .child(themed_svg_icon(icon.path, icon.size_px, color))
            .into_any_element()
    } else {
        raster_icon(icon.path, icon.size_px, icon.fallback_glyph, color)
    }
}

/// Renders one of the 12 bundled [`AppIconKind`] logos via `AssetSource` with a gold monogram fallback.
#[must_use]
pub fn app_icon_emblem(kind: AppIconKind, size_px: f32, theme: &LuxuryTheme) -> AnyElement {
    let accent = theme.accent;
    img(app_icon_asset_path(kind))
        .size(px(size_px))
        .rounded(px((size_px * 0.25).max(4.0)))
        .object_fit(ObjectFit::Cover)
        .with_fallback(move || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(size_px))
                .rounded(px((size_px * 0.25).max(4.0)))
                .bg(accent)
                .text_color(gpui::rgb(0x0011_1116))
                .text_size(px((size_px * 0.56).max(10.0)))
                .font_weight(FontWeight::BOLD)
                .child("L")
                .into_any_element()
        })
        .into_any_element()
}

fn fnv1a_bytes_key(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash ^ (u64::try_from(bytes.len())
        .unwrap_or(u64::MAX)
        .rotate_left(17))
}

static INLINE_IMAGE_CACHE: OnceLock<Mutex<HashMap<u64, Arc<Image>>>> = OnceLock::new();

/// Decodes raw compressed image bytes (`PNG`, `JPEG`, `WebP`, `GIF`, `ICO`) into a cached GPU [`Image`].
#[must_use]
pub fn decode_inline_image(bytes: &[u8]) -> Option<Arc<Image>> {
    let key = fnv1a_bytes_key(bytes);
    let cache = INLINE_IMAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned()
    {
        return Some(hit);
    }

    let guessed = image::guess_format(bytes).ok()?;
    let gpui_fmt = match guessed {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        image::ImageFormat::Pnm => ImageFormat::Pnm,
        _ => return None,
    };
    let decoded = Arc::new(Image::from_bytes(gpui_fmt, bytes.to_vec()));
    let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.len() >= 512 {
        guard.clear();
    }
    let _ = guard.insert(key, Arc::clone(&decoded));
    Some(decoded)
}

/// Renders inline decoded image bytes inside a bounded rounded container with a clean fallback.
#[must_use]
pub fn inline_bytes_preview(
    bytes: Option<&[u8]>,
    width_px: f32,
    height_px: f32,
    radius_px: f32,
    fallback: impl Fn() -> AnyElement + 'static,
) -> AnyElement {
    if let Some(decoded) = bytes.and_then(decode_inline_image) {
        return img(ImageSource::Image(decoded))
            .w(px(width_px))
            .h(px(height_px))
            .rounded(px(radius_px))
            .object_fit(ObjectFit::Cover)
            .with_fallback(fallback)
            .into_any_element();
    }
    fallback()
}

/// Renders an inline media attachment (`Photo`, `Video`, `Sticker`) with natural aspect ratio
/// clamped cleanly within `(bound_width, bound_height)`.
#[must_use]
pub fn inline_media_image(
    bytes: Option<&[u8]>,
    bound_width: f32,
    bound_height: f32,
    radius_px: f32,
    width_hint: Option<u32>,
    height_hint: Option<u32>,
    fallback: impl Fn() -> AnyElement + 'static,
) -> AnyElement {
    let Some(decoded) = bytes.and_then(decode_inline_image) else {
        return fallback();
    };
    let mut element = img(ImageSource::Image(decoded))
        .rounded(px(radius_px))
        .object_fit(ObjectFit::Contain)
        .with_fallback(fallback);
    if let (Some(w), Some(h)) = (width_hint, height_hint)
        && w > 0
        && h > 0
    {
        let wf = f32::from(u16::try_from(w).unwrap_or(u16::MAX));
        let hf = f32::from(u16::try_from(h).unwrap_or(u16::MAX));
        let scale = (bound_width / wf).min(bound_height / hf).min(1.0);
        let fit_w = (wf * scale).max(64.0);
        let fit_h = (hf * scale).max(64.0);
        element = element.w(px(fit_w)).h(px(fit_h));
    } else {
        element = element
            .w(px(bound_width.min(300.0)))
            .max_h(px(bound_height));
    }
    element.into_any_element()
}
