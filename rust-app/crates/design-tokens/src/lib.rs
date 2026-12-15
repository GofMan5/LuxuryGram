//! Pure design tokens, layout geometry, color conversion helpers, and curated
//! theme palettes for `LuxuryGram`.
//!
//! Zero UI-framework (`gpui`) or I/O dependencies so both `domain`/`core`
//! snapshots and `ui` views can share exact dimensions and semantic palettes.

#![forbid(unsafe_code)]

// ---------------------------------------------------------------------------
// 1. Fork Scalar Design Tokens (generated parity from luxury*.style)
// ---------------------------------------------------------------------------

/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:17` - 2px
pub const ICON_PICKER_SELECTED_PADDING: f32 = 2.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:18` - 12px
pub const ICON_PICKER_SELECTED_ROUNDING: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:19` - 4px
pub const ICON_PICKER_IMAGE_PADDING: f32 = 4.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:20` - 64px
pub const ICON_PICKER_ICON_SIZE: f32 = 64.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:27` - 782px
pub const BOT_WEB_VIEW_PANEL_HEIGHT_INCREASED: f32 = 782.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:28` - 512px
pub const BOT_WEB_VIEW_PANEL_WIDTH_INCREASED: f32 = 512.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:30` - 5px
pub const STICKER_ROUNDING_SIZE: f32 = 5.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:33` - 350unitless
pub const LUXURY_TOOLTIP_DELAY: f32 = 350.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:35` - 4px
pub const MESSAGE_SHOT_PADDING: f32 = 4.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:73` - 12px
pub const UNREAD_PILL_PADDING: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:103` - 400px
pub const MAX_PLUGIN_DESCRIPTION_HEIGHT: f32 = 400.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:107` - 6px
pub const PLUGIN_CHIP_SKIP: f32 = 6.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:147` - 7px
pub const LUXURY_SERVICE_TIME_BADGE_HORIZONTAL_PADDING: f32 = 7.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:148` - 2px
pub const LUXURY_SERVICE_TIME_BADGE_VERTICAL_PADDING: f32 = 2.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:149` - 8px
pub const LUXURY_SERVICE_TIME_BADGE_GAP: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:150` - 3px
pub const LUXURY_SERVICE_TIME_BADGE_TRAILING_INSET: f32 = 3.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:151` - 9px
pub const LUXURY_SERVICE_TIME_BADGE_LAST_LINE_WIDTH_ADD: f32 = 9.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:156` - 12px
pub const LUXURY_WATCHER_CARD_RADIUS: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:157` - 10px
pub const LUXURY_WATCHER_CARD_SKIP: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:159` - 12px
pub const LUXURY_WATCHER_DETAIL_SKIP: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:160` - 4px
pub const LUXURY_WATCHER_META_SKIP: f32 = 4.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:161` - 10px
pub const LUXURY_WATCHER_DETAIL_PADDING: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:162` - 6px
pub const LUXURY_WATCHER_DETAIL_RADIUS: f32 = 6.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:163` - 100px
pub const LUXURY_WATCHER_PREVIEW_HEIGHT: f32 = 100.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:164` - 10px
pub const LUXURY_WATCHER_DOT_SIZE: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:165` - 16px
pub const LUXURY_WATCHER_PULSE_DIAMETER: f32 = 16.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:166` - 12px
pub const LUXURY_WATCHER_PILL_RADIUS: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:170` - 32px
pub const LUXURY_WATCHER_SORT_HEIGHT: f32 = 32.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:171` - 10px
pub const LUXURY_WATCHER_CONTROL_INSET: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:172` - 4px
pub const LUXURY_WATCHER_SORT_SKIP: f32 = 4.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:173` - 32px
pub const LUXURY_WATCHER_ICON_SIZE: f32 = 32.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:174` - 8px
pub const LUXURY_WATCHER_ICON_SKIP: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:175` - 14px
pub const LUXURY_WATCHER_CLOCK_SIZE: f32 = 14.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:176` - 38px
pub const LUXURY_WATCHER_TAB_HEIGHT: f32 = 38.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:177` - 3px
pub const LUXURY_WATCHER_TAB_SKIP: f32 = 3.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:178` - 8px
pub const LUXURY_WATCHER_HEADER_SKIP: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:179` - 520px
pub const LUXURY_WATCHER_WIDTH: f32 = 520.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:180` - 480px
pub const LUXURY_WATCHER_VIEW_HEIGHT: f32 = 480.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:181` - 28px
pub const LUXURY_WATCHER_EMPTY_GLYPH_SIZE: f32 = 28.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:244` - 296px
pub const LUXURY_PLAYER_BOX_WIDTH: f32 = 296.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:245` - 8px
pub const LUXURY_PLAYER_COVER_RADIUS: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:246` - 600px
pub const LUXURY_PLAYER_COVER_FETCH_SIZE: f32 = 600.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:253` - 12px
pub const LUXURY_PLAYER_CONTROLS_SKIP: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:277` - 300px
pub const LUXURY_STARTUP_WIDTH: f32 = 300.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:279` - 10px
pub const LUXURY_STARTUP_RADIUS: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:281` - 72px
pub const LUXURY_STARTUP_LOGO_SIZE: f32 = 72.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:282` - 14px
pub const LUXURY_STARTUP_TITLE_SKIP: f32 = 14.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:284` - 2px
pub const LUXURY_STARTUP_VERSION_SKIP: f32 = 2.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:286` - 20px
pub const LUXURY_STARTUP_STAGE_SKIP: f32 = 20.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:288` - 10px
pub const LUXURY_STARTUP_BAR_SKIP: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:289` - 4px
pub const LUXURY_STARTUP_BAR_HEIGHT: f32 = 4.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:292` - 620px
pub const LUXURY_FUN_STAT_BOX_WIDTH: f32 = 620.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:293` - 400px
pub const LUXURY_FUN_STAT_BOX_MIN_HEIGHT: f32 = 400.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:294` - 560px
pub const LUXURY_FUN_STAT_BOX_MAX_HEIGHT: f32 = 560.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:297` - 12px
pub const LUXURY_FUN_STAT_CARD_RADIUS: f32 = 12.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:298` - 1px
pub const LUXURY_FUN_STAT_CARD_BORDER_WIDTH: f32 = 1.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:299` - 5px
pub const LUXURY_FUN_STAT_CARD_ROW_SKIP: f32 = 5.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:300` - 8px
pub const LUXURY_FUN_STAT_CARD_SECTION_SKIP: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:302` - 8px
pub const LUXURY_FUN_STAT_BADGE_RADIUS: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:308` - 10px
pub const LUXURY_FUN_STAT_ROW_RADIUS: f32 = 10.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:311` - 30px
pub const LUXURY_FUN_STAT_PILL_HEIGHT: f32 = 30.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:312` - 8px
pub const LUXURY_FUN_STAT_PILL_RADIUS: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:313` - 34px
pub const LUXURY_FUN_STAT_ACTION_HEIGHT: f32 = 34.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:314` - 32px
pub const LUXURY_FUN_STAT_TAB_HEIGHT: f32 = 32.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:315` - 8px
pub const LUXURY_FUN_STAT_TILE_GAP: f32 = 8.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:317` - 9px
pub const LUXURY_FUN_STAT_TILE_RADIUS: f32 = 9.0;
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:318` - 8px
pub const LUXURY_FUN_STAT_ACTION_BAR_SKIP: f32 = 8.0;

// ---------------------------------------------------------------------------
// 2. Core Layout Scalars (dialogs.style, chat.style, window.style, GPUI shell)
// ---------------------------------------------------------------------------

/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:91` - 62px
pub const DIALOGS_ROW_HEIGHT: f32 = 62.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:98` - 46px
pub const DIALOGS_PHOTO_SIZE: f32 = 46.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:99` - 68px
pub const DIALOGS_NAME_LEFT: f32 = 68.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:100` - 10px
pub const DIALOGS_NAME_TOP: f32 = 10.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:101` - 68px
pub const DIALOGS_TEXT_LEFT: f32 = 68.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:102` - 34px
pub const DIALOGS_TEXT_TOP: f32 = 34.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:79` - 19px
pub const DIALOGS_UNREAD_HEIGHT: f32 = 19.0;
/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:80` - 5px
pub const DIALOGS_UNREAD_PADDING: f32 = 5.0;

/// Source: `Telegram/SourceFiles/ui/chat/chat.style:14` - 430px
pub const MSG_MAX_WIDTH: f32 = 430.0;
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:23` - 160px
pub const MSG_MIN_WIDTH: f32 = 160.0;
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:24` - 33px
pub const MSG_PHOTO_SIZE: f32 = 33.0;
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:25` - 40px
pub const MSG_PHOTO_SKIP: f32 = 40.0;
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:66` - 32px
pub const HISTORY_REPLY_PREVIEW: f32 = 32.0;
/// Source: `Telegram/SourceFiles/chat_helpers/chat_helpers.style:1366` - 224px
pub const HISTORY_COMPOSE_FIELD_MAX_HEIGHT: f32 = 224.0;
/// Source: `Telegram/SourceFiles/info/info.style:900` - 54px
pub const TOP_BAR_HEIGHT: f32 = 54.0;

/// Source: `Telegram/SourceFiles/window/window.style:237` - 72px
pub const WINDOW_FILTERS_WIDTH: f32 = 72.0;
/// Source: `Telegram/SourceFiles/window/window.style:13` - 380px
pub const WINDOW_MIN_WIDTH: f32 = 380.0;
/// Source: `Telegram/SourceFiles/window/window.style:14` - 480px
pub const WINDOW_MIN_HEIGHT: f32 = 480.0;
/// Source: `Telegram/SourceFiles/window/window.style:15` - 800px
pub const WINDOW_DEFAULT_WIDTH: f32 = 800.0;
/// Source: `Telegram/SourceFiles/window/window.style:16` - 600px
pub const WINDOW_DEFAULT_HEIGHT: f32 = 600.0;
/// Source: `Telegram/SourceFiles/window/window.style:42` - 260px
pub const COLUMN_MINIMAL_WIDTH_LEFT: f32 = 260.0;
/// Source: `Telegram/SourceFiles/window/window.style:43` - 540px
pub const COLUMN_MAXIMAL_WIDTH_LEFT: f32 = 540.0;
/// Source: `Telegram/SourceFiles/window/window.style:44` - 380px
pub const COLUMN_MINIMAL_WIDTH_MAIN: f32 = 380.0;
/// Source: `Telegram/SourceFiles/window/window.style:45` - 292px
pub const COLUMN_MINIMAL_WIDTH_THIRD: f32 = 292.0;
/// Source: `Telegram/SourceFiles/window/window.style:46` - 392px
pub const COLUMN_MAXIMAL_WIDTH_THIRD: f32 = 392.0;
/// Source: `Telegram/SourceFiles/window/window.style:48` - 880px
pub const ADAPTIVE_CHAT_WIDE_WIDTH: f32 = 880.0;

/// Custom frameless GPUI titlebar height in logical pixels.
pub const TITLEBAR_HEIGHT: f32 = 38.0;
/// Default chat stage header height in logical pixels.
pub const CHAT_HEADER_HEIGHT: f32 = 56.0;
/// Default message bubble corner radius (`LuxurySettings::messageBubbleRadius`).
pub const DEFAULT_BUBBLE_RADIUS: f32 = 16.0;
/// Default iOS-style squircle smoothing factor for avatars, cards, and bubbles.
pub const SQUIRCLE_CORNER_SMOOTHING: f32 = 0.6;
/// Maximum value for `LuxurySettings::avatarCorners` (represents full circle).
pub const MAX_AVATAR_CORNERS: i32 = 24;

// ---------------------------------------------------------------------------
// 3. Typed Composite Geometry Types & Constants
// ---------------------------------------------------------------------------

/// Edge padding/margin insets in logical pixels (`top`, `right`, `bottom`, `left`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    /// Top inset in logical pixels.
    pub top: f32,
    /// Right inset in logical pixels.
    pub right: f32,
    /// Bottom inset in logical pixels.
    pub bottom: f32,
    /// Left inset in logical pixels.
    pub left: f32,
}

impl Margins {
    /// Constructs explicit edge margins in CSS order (`top`, `right`, `bottom`, `left`).
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    /// Constructs symmetric horizontal/vertical margins.
    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    /// Constructs equal margins on all four sides.
    pub const fn uniform(all: f32) -> Self {
        Self::new(all, all, all, all)
    }

    /// Constructs margins matching Telegram `.style` `margins(left, top, right, bottom)` argument order.
    pub const fn from_tg_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
}

/// 2D size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size2D {
    /// Width in logical pixels.
    pub width: f32,
    /// Height in logical pixels.
    pub height: f32,
}

impl Size2D {
    /// Constructs a `Size2D`.
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// 2D offset point in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point2D {
    /// Horizontal offset in logical pixels.
    pub x: f32,
    /// Vertical offset in logical pixels.
    pub y: f32,
}

impl Point2D {
    /// Constructs a `Point2D`.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Source: `Telegram/SourceFiles/dialogs/dialogs.style:97` - margins(10px, 8px, 10px, 8px)
pub const DEFAULT_DIALOG_ROW_PADDING: Margins = Margins::from_tg_ltrb(10.0, 8.0, 10.0, 8.0);
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:26` - margins(11px, 8px, 11px, 8px)
pub const MSG_PADDING: Margins = Margins::from_tg_ltrb(11.0, 8.0, 11.0, 8.0);
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:53` - margins(16px, 6px, 56px, 2px)
pub const MSG_MARGIN: Margins = Margins::from_tg_ltrb(16.0, 6.0, 56.0, 2.0);
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:94` - size(2px, 36px)
pub const MSG_REPLY_BAR_SIZE: Size2D = Size2D::new(2.0, 36.0);
/// Source: `Telegram/SourceFiles/ui/chat/chat.style:96` - margins(12px, 3px, 12px, 4px)
pub const MSG_SERVICE_PADDING: Margins = Margins::from_tg_ltrb(12.0, 3.0, 12.0, 4.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:118` - margins(4px, 1px, 4px, 1px)
pub const LUXURY_BETA_BADGE_PADDING: Margins = Margins::from_tg_ltrb(4.0, 1.0, 4.0, 1.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:158` - margins(16px, 14px, 16px, 14px)
pub const LUXURY_WATCHER_CARD_PADDING: Margins = Margins::from_tg_ltrb(16.0, 14.0, 16.0, 14.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:167` - margins(8px, 4px, 8px, 4px)
pub const LUXURY_WATCHER_PILL_PADDING: Margins = Margins::from_tg_ltrb(8.0, 4.0, 8.0, 4.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:278` - margins(28px, 28px, 28px, 24px)
pub const LUXURY_STARTUP_PADDING: Margins = Margins::from_tg_ltrb(28.0, 28.0, 28.0, 24.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:296` - margins(14px, 12px, 14px, 12px)
pub const LUXURY_FUN_STAT_CARD_INNER_PADDING: Margins =
    Margins::from_tg_ltrb(14.0, 12.0, 14.0, 12.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:316` - margins(10px, 8px, 10px, 8px)
pub const LUXURY_FUN_STAT_TILE_PADDING: Margins = Margins::from_tg_ltrb(10.0, 8.0, 10.0, 8.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:225` - point(17px, 9px)
pub const LUXURY_WATCHER_MENU_TITLE_POSITION: Point2D = Point2D::new(17.0, 9.0);
/// Source: `Telegram/SourceFiles/luxury/ui/luxury_styles.style:233` - point(17px, 6px)
pub const LUXURY_WATCHER_MENU_NOTE_POSITION: Point2D = Point2D::new(17.0, 6.0);

// ---------------------------------------------------------------------------
// 4. Color Helpers & WCAG Contrast Utilities
// ---------------------------------------------------------------------------

/// Converts a Qt / `.tdesktop-theme` `0xAARRGGBB` color into GPUI `0xRRGGBBAA`.
pub const fn argb_to_rgba(argb: u32) -> u32 {
    ((argb & 0x00ff_ffff) << 8) | (argb >> 24)
}

/// Converts a GPUI `0xRRGGBBAA` color back into Qt / `.tdesktop-theme` `0xAARRGGBB`.
pub const fn rgba_to_argb(rgba: u32) -> u32 {
    ((rgba & 0xff) << 24) | (rgba >> 8)
}

/// Porter–Duff source-over composite of `fg_rgba` over `bg_rgba` (`0xRRGGBBAA`).
pub const fn blend_over(fg_rgba: u32, bg_rgba: u32) -> u32 {
    let fr = (fg_rgba >> 24) & 0xff;
    let fg = (fg_rgba >> 16) & 0xff;
    let fb = (fg_rgba >> 8) & 0xff;
    let fa = fg_rgba & 0xff;

    let br = (bg_rgba >> 24) & 0xff;
    let bg = (bg_rgba >> 16) & 0xff;
    let bb = (bg_rgba >> 8) & 0xff;
    let ba = bg_rgba & 0xff;

    let inv_a = 255 - fa;

    let r = (fr * fa + br * inv_a + 127) / 255;
    let g = (fg * fa + bg * inv_a + 127) / 255;
    let b = (fb * fa + bb * inv_a + 127) / 255;
    let a = fa + (ba * inv_a + 127) / 255;

    (r << 24) | (g << 16) | (b << 8) | a
}

/// Computes WCAG 2.1 relative luminance (`0.0..=1.0`) for an sRGB `0xRRGGBBAA` color.
pub fn relative_luminance_srgb(rgba: u32) -> f64 {
    let [r, g, b, _alpha] = rgba.to_be_bytes();
    let linearize = |channel: u8| -> f64 {
        let srgb = f64::from(channel) / 255.0;
        if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linearize(r) + 0.7152 * linearize(g) + 0.0722 * linearize(b)
}

/// Computes the WCAG 2.1 contrast ratio (`1.0..=21.0`) of `fg_rgba` composited over `bg_rgba`.
pub fn wcag_contrast_ratio(fg_rgba: u32, bg_rgba: u32) -> f64 {
    let effective_fg = blend_over(fg_rgba, bg_rgba);
    let fg_luminance = relative_luminance_srgb(effective_fg);
    let bg_luminance = relative_luminance_srgb(bg_rgba);
    let (lighter, darker) = if fg_luminance >= bg_luminance {
        (fg_luminance, bg_luminance)
    } else {
        (bg_luminance, fg_luminance)
    };
    (lighter + 0.05) / (darker + 0.05)
}

// ---------------------------------------------------------------------------
// 5. 8-Color Peer Identity Palette & Curated Theme Palettes
// ---------------------------------------------------------------------------

/// Group sender name color and two-stop avatar gradient (`0xRRGGBBAA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerIdentityColor {
    /// Sender name color inside message bubbles (`historyPeer*NameFg`).
    pub name_fg: u32,
    /// Top stop of fallback userpic gradient (`historyPeer*UserpicBg`).
    pub userpic_top: u32,
    /// Bottom stop of fallback userpic gradient (`historyPeer*UserpicBg2`).
    pub userpic_bottom: u32,
}

/// Eight `Telegram/LuxuryGram` peer identity slots (`colors.palette:293–329`).
pub const PEER_IDENTITY_PALETTE: [PeerIdentityColor; 8] = [
    // 1: Red
    PeerIdentityColor {
        name_fg: 0xc03d_33ff,
        userpic_top: 0xff84_5eff,
        userpic_bottom: 0xd452_46ff,
    },
    // 2: Green
    PeerIdentityColor {
        name_fg: 0x4fad_2dff,
        userpic_top: 0x9ad1_64ff,
        userpic_bottom: 0x46ba_43ff,
    },
    // 3: Amber / Yellow
    PeerIdentityColor {
        name_fg: 0xd093_06ff,
        userpic_top: 0xe5ca_77ff,
        userpic_bottom: 0xd9a8_3eff,
    },
    // 4: Blue
    PeerIdentityColor {
        name_fg: 0x168a_cdff,
        userpic_top: 0x5caf_faff,
        userpic_bottom: 0x408a_cfff,
    },
    // 5: Purple
    PeerIdentityColor {
        name_fg: 0x8544_d6ff,
        userpic_top: 0xb694_f9ff,
        userpic_bottom: 0x6c61_dfff,
    },
    // 6: Pink
    PeerIdentityColor {
        name_fg: 0xcd40_73ff,
        userpic_top: 0xff8a_acff,
        userpic_bottom: 0xd955_74ff,
    },
    // 7: Sea / Cyan
    PeerIdentityColor {
        name_fg: 0x2996_adff,
        userpic_top: 0x5bcb_e3ff,
        userpic_bottom: 0x359a_d4ff,
    },
    // 8: Orange
    PeerIdentityColor {
        name_fg: 0xce67_1bff,
        userpic_top: 0xfebb_5bff,
        userpic_bottom: 0xf681_36ff,
    },
];

/// Light vs. dark polarity for platform titlebar / Mica / contrast rules.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTone {
    /// Dark canvas with light foreground text.
    Dark,
    /// Light canvas with dark foreground text.
    Light,
}

/// Built-in curated themes specified in `GPUI_AND_THEME_SPEC.md`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreset {
    /// Obsidian Gold (Luxury Midnight — default signature theme).
    #[default]
    ObsidianGold,
    /// Classic Dark derived from `Telegram/Resources/night.tdesktop-theme`.
    ClassicDark,
    /// Tinted Blue modern twilight palette.
    TintedBlue,
    /// Daylight derived from `day-custom-base.tdesktop-theme`.
    Daylight,
}

impl ThemePreset {
    /// Ordered list of all curated built-in theme presets.
    pub const ALL: [Self; 4] = [
        Self::ObsidianGold,
        Self::ClassicDark,
        Self::TintedBlue,
        Self::Daylight,
    ];

    /// Stable machine identifier for persistence.
    pub const fn id(self) -> &'static str {
        match self {
            Self::ObsidianGold => "obsidian-gold",
            Self::ClassicDark => "classic-dark",
            Self::TintedBlue => "tinted-blue",
            Self::Daylight => "daylight",
        }
    }

    /// Human-readable preset title.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ObsidianGold => "Obsidian Gold",
            Self::ClassicDark => "Classic Dark",
            Self::TintedBlue => "Tinted Blue",
            Self::Daylight => "Daylight",
        }
    }

    /// Returns the `const` token palette for this preset.
    pub const fn palette(self) -> &'static ThemePaletteTokens {
        match self {
            Self::ObsidianGold => &OBSIDIAN_GOLD,
            Self::ClassicDark => &CLASSIC_DARK,
            Self::TintedBlue => &TINTED_BLUE,
            Self::Daylight => &DAYLIGHT,
        }
    }
}

/// Complete semantic color tokens (`0xRRGGBBAA`) for a `LuxuryGram` theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePaletteTokens {
    /// Theme light/dark polarity.
    pub tone: ThemeTone,

    // --- Window & Titlebar Chrome ---
    /// Primary application background (`windowBg`).
    pub window_bg: u32,
    /// Inactive custom titlebar background (`titleBg`).
    pub title_bg: u32,
    /// Active custom titlebar background (`titleBgActive`).
    pub title_bg_active: u32,
    /// Title text when window is inactive (`titleFg`).
    pub title_fg: u32,
    /// Title text when window is active (`titleFgActive`).
    pub title_fg_active: u32,
    /// Caption button icon color (`titleButtonFg`).
    pub title_button_fg: u32,
    /// Caption minimize/maximize button hover background (`titleButtonBgOver`).
    pub title_button_bg_over: u32,
    /// Caption close button hover background (`titleButtonCloseBgOver`).
    pub title_button_close_bg_over: u32,

    // --- Folder Rail ---
    /// Left folder rail background (`sideBarBg`).
    pub rail_bg: u32,
    /// Active folder item background (`sideBarBgActive`).
    pub rail_active_bg: u32,
    /// Default folder icon color (`sideBarIconFg`).
    pub rail_icon_fg: u32,
    /// Active folder icon color (`sideBarIconFgActive`).
    pub rail_icon_fg_active: u32,

    // --- Elevated & Glass Surfaces ---
    /// Card / modal / popover elevated surface (`boxBg` / `menuBg`).
    pub surface_elevated: u32,
    /// Translucent frosted glass overlay for pinned bars, capsules, and `Ctrl+K` palette.
    pub surface_glass: u32,
    /// Subtle hairline border and divider color.
    pub border_hairline: u32,
    /// Hover surface background (`windowBgOver`).
    pub window_bg_over: u32,
    /// Ripple / pressed surface background (`windowBgRipple`).
    pub window_bg_ripple: u32,
    /// Drop shadow color with alpha (`shadowFg`).
    pub shadow_fg: u32,

    // --- Brand & Interactive Accents ---
    /// Primary interactive accent (`windowBgActive`).
    pub accent: u32,
    /// Accent hover fill (`activeButtonBgOver`).
    pub accent_hover: u32,
    /// Accent pressed ripple (`activeButtonBgRipple`).
    pub accent_ripple: u32,
    /// Active link / online text accent (`windowActiveTextFg`).
    pub active_text: u32,

    // --- Text Hierarchy ---
    /// Primary foreground text (`windowFg`).
    pub fg_primary: u32,
    /// Bold header/title text (`windowBoldFg`).
    pub fg_bold: u32,
    /// Muted metadata / secondary text (`windowSubTextFg`).
    pub fg_muted: u32,
    /// Text painted over solid `accent` fills (`windowFgActive`).
    pub fg_on_accent: u32,
    /// Unfocused placeholder text (`placeholderFg`).
    pub placeholder_fg: u32,
    /// Focused placeholder text (`placeholderFgActive`).
    pub placeholder_fg_active: u32,

    // --- Dialog List ---
    /// Chat list background (`dialogsBg`).
    pub dialogs_bg: u32,
    /// Chat list row hover background (`dialogsBgOver`).
    pub dialogs_hover: u32,
    /// Selected chat row background (`dialogsBgActive`).
    pub dialogs_active: u32,
    /// Chat title color (`dialogsNameFg`).
    pub dialogs_name_fg: u32,
    /// Active chat title color (`dialogsNameFgActive`).
    pub dialogs_name_fg_active: u32,
    /// Chat preview snippet color (`dialogsTextFg`).
    pub dialogs_text_fg: u32,
    /// Active chat preview snippet color (`dialogsTextFgActive`).
    pub dialogs_text_fg_active: u32,
    /// Chat timestamp color (`dialogsDateFg`).
    pub dialogs_date_fg: u32,
    /// Active chat timestamp color (`dialogsDateFgActive`).
    pub dialogs_date_fg_active: u32,
    /// Unmuted unread badge fill (`dialogsUnreadBg`).
    pub dialogs_unread_bg: u32,
    /// Muted unread badge fill (`dialogsUnreadBgMuted`).
    pub dialogs_unread_bg_muted: u32,
    /// Unread badge text (`dialogsUnreadFg`).
    pub dialogs_unread_fg: u32,
    /// Unread badge text on active chat (`dialogsUnreadFgActive`).
    pub dialogs_unread_fg_active: u32,
    /// Draft label color (`dialogsDraftFg`).
    pub dialogs_draft_fg: u32,
    /// Outgoing checkmark color (`dialogsSentIconFg`).
    pub dialogs_sent_icon_fg: u32,
    /// Online indicator dot (`dialogsOnlineBadgeFg`).
    pub dialogs_online_badge_fg: u32,

    // --- Chat Feed & Composer ---
    /// Incoming message bubble fill (`msgInBg`).
    pub msg_in_bg: u32,
    /// Outgoing message bubble fill (`msgOutBg`).
    pub msg_out_bg: u32,
    /// Selected incoming bubble / text highlight (`msgInBgSelected`).
    pub msg_in_selected: u32,
    /// Selected outgoing bubble / text highlight (`msgOutBgSelected`).
    pub msg_out_selected: u32,
    /// Incoming message body text (`historyTextInFg`).
    pub history_text_in_fg: u32,
    /// Outgoing message body text (`historyTextOutFg`).
    pub history_text_out_fg: u32,
    /// Incoming message timestamp (`msgInDateFg`).
    pub msg_in_date_fg: u32,
    /// Outgoing message timestamp (`msgOutDateFg`).
    pub msg_out_date_fg: u32,
    /// Incoming reply accent bar (`msgInReplyBarColor`).
    pub msg_in_reply_bar: u32,
    /// Outgoing reply accent bar (`msgOutReplyBarColor`).
    pub msg_out_reply_bar: u32,
    /// Composer background (`historyComposeAreaBg`).
    pub history_compose_area_bg: u32,
    /// Composer foreground text (`historyComposeAreaFg`).
    pub history_compose_area_fg: u32,
    /// Composer service label (`historyComposeAreaFgService`).
    pub history_compose_area_fg_service: u32,
    /// Date divider / service pill background (`msgServiceBg`).
    pub service_pill_bg: u32,
    /// Date divider / service pill text (`msgServiceFg`).
    pub service_pill_fg: u32,

    // --- Semantic & LuxuryGram Accents ---
    /// Positive confirmation / online status.
    pub success: u32,
    /// Destructive action / error state (`attentionButtonFg`).
    pub danger: u32,
    /// Warning / `FloodWait` / slow-mode accent.
    pub warning: u32,
    /// Ghost Mode indicator tint.
    pub ghost_tint: u32,
    /// Anti-Recall deleted message badge and dashed outline tint.
    pub deleted_tint: u32,
    /// Streamer Mode privacy lock badge tint.
    pub streamer_tint: u32,
}

/// Obsidian Gold (Luxury Midnight — default signature `LuxuryGram` theme).
pub const OBSIDIAN_GOLD: ThemePaletteTokens = ThemePaletteTokens {
    tone: ThemeTone::Dark,
    window_bg: 0x0b0d_12ff,
    title_bg: 0x1013_1aff,
    title_bg_active: 0x1013_1aff,
    title_fg: 0x8e95_a5ff,
    title_fg_active: 0xf3f0_e6ff,
    title_button_fg: 0x9498_a6ff,
    title_button_bg_over: 0x1c21_2dff,
    title_button_close_bg_over: 0xe811_23ff,
    rail_bg: 0x080a_0eff,
    rail_active_bg: 0x1c19_12ff,
    rail_icon_fg: 0x8e95_a5ff,
    rail_icon_fg_active: 0xd4af_37ff,
    surface_elevated: 0x161a_23ff,
    surface_glass: 0x161a_23c8,
    border_hairline: 0xd4af_372e,
    window_bg_over: 0x181c_26ff,
    window_bg_ripple: 0x2227_36ff,
    shadow_fg: 0x0000_0066,
    accent: 0xd4af_37ff,
    accent_hover: 0xe5c1_58ff,
    accent_ripple: 0xb894_28ff,
    active_text: 0xf0cf_6eff,
    fg_primary: 0xf3f0_e6ff,
    fg_bold: 0xffff_ffff,
    fg_muted: 0x8e95_a5ff,
    fg_on_accent: 0x0b0d_12ff,
    placeholder_fg: 0x7278_88ff,
    placeholder_fg_active: 0x9aa0_b0ff,
    dialogs_bg: 0x0e11_18ff,
    dialogs_hover: 0x181c_26ff,
    dialogs_active: 0xd4af_3722,
    dialogs_name_fg: 0xf3f0_e6ff,
    dialogs_name_fg_active: 0xffff_ffff,
    dialogs_text_fg: 0x8e95_a5ff,
    dialogs_text_fg_active: 0xe6e0_d2ff,
    dialogs_date_fg: 0x7b82_94ff,
    dialogs_date_fg_active: 0xf0cf_6eff,
    dialogs_unread_bg: 0xd4af_37ff,
    dialogs_unread_bg_muted: 0x3a40_50ff,
    dialogs_unread_fg: 0x0b0d_12ff,
    dialogs_unread_fg_active: 0x0b0d_12ff,
    dialogs_draft_fg: 0xf871_71ff,
    dialogs_sent_icon_fg: 0x4ade_80ff,
    dialogs_online_badge_fg: 0x4ade_80ff,
    msg_in_bg: 0x1519_22ff,
    msg_out_bg: 0x221d_14ff,
    msg_in_selected: 0xd4af_3738,
    msg_out_selected: 0xd4af_3747,
    history_text_in_fg: 0xf3f0_e6ff,
    history_text_out_fg: 0xf7f2_e4ff,
    msg_in_date_fg: 0x8a91_a3ff,
    msg_out_date_fg: 0xcab4_7aff,
    msg_in_reply_bar: 0xd4af_37ff,
    msg_out_reply_bar: 0xf0cf_6eff,
    history_compose_area_bg: 0x1215_1dff,
    history_compose_area_fg: 0xf3f0_e6ff,
    history_compose_area_fg_service: 0x8e95_a5ff,
    service_pill_bg: 0x161a_23c8,
    service_pill_fg: 0xf3f0_e6ff,
    success: 0x4ade_80ff,
    danger: 0xf871_71ff,
    warning: 0xfbbf_24ff,
    ghost_tint: 0xa78b_faff,
    deleted_tint: 0xfb71_85ff,
    streamer_tint: 0xfbbf_24ff,
};

/// Classic Dark derived directly from `Telegram/Resources/night.tdesktop-theme`.
pub const CLASSIC_DARK: ThemePaletteTokens = ThemePaletteTokens {
    tone: ThemeTone::Dark,
    window_bg: 0x1721_2bff,
    title_bg: 0x1f29_36ff,
    title_bg_active: 0x242f_3dff,
    title_fg: 0x7084_99ff,
    title_fg_active: 0xf5f5_f5ff,
    title_button_fg: 0x7f91_a4ff,
    title_button_bg_over: 0x2c38_47ff,
    title_button_close_bg_over: 0xe811_23ff,
    rail_bg: 0x293a_4cff,
    rail_active_bg: 0x1721_2bff,
    rail_icon_fg: 0x8393_a3ff,
    rail_icon_fg_active: 0x5eb5_f7ff,
    surface_elevated: 0x1f29_36ff,
    surface_glass: 0x1f29_36d9,
    border_hairline: 0xffff_ff14,
    window_bg_over: 0x232e_3cff,
    window_bg_ripple: 0x2430_3dff,
    shadow_fg: 0x0408_0e56,
    accent: 0x5288_c1ff,
    accent_hover: 0x3476_abff,
    accent_ripple: 0x3b7c_b1ff,
    active_text: 0x6ab3_f3ff,
    fg_primary: 0xf5f5_f5ff,
    fg_bold: 0xe9e8_e8ff,
    fg_muted: 0x7084_99ff,
    fg_on_accent: 0xffff_ffff,
    placeholder_fg: 0x7084_99ff,
    placeholder_fg_active: 0x8696_a8ff,
    dialogs_bg: 0x1721_2bff,
    dialogs_hover: 0x202b_36ff,
    dialogs_active: 0x2b52_78ff,
    dialogs_name_fg: 0xf5f5_f5ff,
    dialogs_name_fg_active: 0xffff_ffff,
    dialogs_text_fg: 0x7f91_a4ff,
    dialogs_text_fg_active: 0xffff_ffff,
    dialogs_date_fg: 0x8696_a8ff,
    dialogs_date_fg_active: 0xffff_ffff,
    dialogs_unread_bg: 0x4082_bcff,
    dialogs_unread_bg_muted: 0x3e54_6aff,
    dialogs_unread_fg: 0xffff_ffff,
    dialogs_unread_fg_active: 0x2b52_78ff,
    dialogs_draft_fg: 0xec39_42ff,
    dialogs_sent_icon_fg: 0x5dc4_52ff,
    dialogs_online_badge_fg: 0x4dc9_20ff,
    msg_in_bg: 0x1825_33ff,
    msg_out_bg: 0x2b52_78ff,
    msg_in_selected: 0x2e70_a5ff,
    msg_out_selected: 0x2e70_a5ff,
    history_text_in_fg: 0xf5f5_f5ff,
    history_text_out_fg: 0xe4ec_f2ff,
    msg_in_date_fg: 0x6d7f_8fff,
    msg_out_date_fg: 0x7da8_d3ff,
    msg_in_reply_bar: 0x6ab3_f3ff,
    msg_out_reply_bar: 0x9abf_e7ff,
    history_compose_area_bg: 0x1721_2bff,
    history_compose_area_fg: 0xf5f5_f5ff,
    history_compose_area_fg_service: 0x7084_99ff,
    service_pill_bg: 0x1f29_36c8,
    service_pill_fg: 0xf5f5_f5ff,
    success: 0x5dc4_52ff,
    danger: 0xec39_42ff,
    warning: 0xeba5_2dff,
    ghost_tint: 0x8544_d6ff,
    deleted_tint: 0xec39_42ff,
    streamer_tint: 0xeba5_2dff,
};

/// Tinted Blue modern twilight palette.
pub const TINTED_BLUE: ThemePaletteTokens = ThemePaletteTokens {
    tone: ThemeTone::Dark,
    window_bg: 0x0f17_2aff,
    title_bg: 0x1620_33ff,
    title_bg_active: 0x1620_33ff,
    title_fg: 0x94a3_b8ff,
    title_fg_active: 0xf1f5_f9ff,
    title_button_fg: 0x94a3_b8ff,
    title_button_bg_over: 0x1e29_3bff,
    title_button_close_bg_over: 0xe811_23ff,
    rail_bg: 0x0b12_20ff,
    rail_active_bg: 0x1e29_3bff,
    rail_icon_fg: 0x94a3_b8ff,
    rail_icon_fg_active: 0x38bd_f8ff,
    surface_elevated: 0x1e29_3bff,
    surface_glass: 0x1e29_3bd4,
    border_hairline: 0x38bd_f824,
    window_bg_over: 0x1b25_38ff,
    window_bg_ripple: 0x2634_4dff,
    shadow_fg: 0x0206_175c,
    accent: 0x38bd_f8ff,
    accent_hover: 0x0ea5_e9ff,
    accent_ripple: 0x0284_c7ff,
    active_text: 0x7dd3_fcff,
    fg_primary: 0xf1f5_f9ff,
    fg_bold: 0xffff_ffff,
    fg_muted: 0x94a3_b8ff,
    fg_on_accent: 0x0b12_20ff,
    placeholder_fg: 0x6474_8bff,
    placeholder_fg_active: 0x94a3_b8ff,
    dialogs_bg: 0x1118_27ff,
    dialogs_hover: 0x1b25_38ff,
    dialogs_active: 0x1d4e_d83d,
    dialogs_name_fg: 0xf1f5_f9ff,
    dialogs_name_fg_active: 0xffff_ffff,
    dialogs_text_fg: 0x94a3_b8ff,
    dialogs_text_fg_active: 0xe2e8_f0ff,
    dialogs_date_fg: 0x7c8b_a1ff,
    dialogs_date_fg_active: 0x7dd3_fcff,
    dialogs_unread_bg: 0x38bd_f8ff,
    dialogs_unread_bg_muted: 0x3341_55ff,
    dialogs_unread_fg: 0x0b12_20ff,
    dialogs_unread_fg_active: 0x0b12_20ff,
    dialogs_draft_fg: 0xfb71_85ff,
    dialogs_sent_icon_fg: 0x34d3_99ff,
    dialogs_online_badge_fg: 0x34d3_99ff,
    msg_in_bg: 0x1923_38ff,
    msg_out_bg: 0x1e3a_5fff,
    msg_in_selected: 0x2563_eb55,
    msg_out_selected: 0x2563_eb66,
    history_text_in_fg: 0xf1f5_f9ff,
    history_text_out_fg: 0xf8fa_fcff,
    msg_in_date_fg: 0x94a3_b8ff,
    msg_out_date_fg: 0x93c5_fdff,
    msg_in_reply_bar: 0x38bd_f8ff,
    msg_out_reply_bar: 0x7dd3_fcff,
    history_compose_area_bg: 0x131c_2eff,
    history_compose_area_fg: 0xf1f5_f9ff,
    history_compose_area_fg_service: 0x94a3_b8ff,
    service_pill_bg: 0x1e29_3bd4,
    service_pill_fg: 0xf1f5_f9ff,
    success: 0x34d3_99ff,
    danger: 0xfb71_85ff,
    warning: 0xfbbf_24ff,
    ghost_tint: 0x818c_f8ff,
    deleted_tint: 0xf43f_5eff,
    streamer_tint: 0xfbbf_24ff,
};

/// Daylight derived from `Telegram/Resources/day-custom-base.tdesktop-theme`.
pub const DAYLIGHT: ThemePaletteTokens = ThemePaletteTokens {
    tone: ThemeTone::Light,
    window_bg: 0xffff_ffff,
    title_bg: 0xf1f1_f1ff,
    title_bg_active: 0xf1f1_f1ff,
    title_fg: 0xacac_acff,
    title_fg_active: 0x3e3c_3eff,
    title_button_fg: 0xabab_abff,
    title_button_bg_over: 0xe5e5_e5ff,
    title_button_close_bg_over: 0xe811_23ff,
    rail_bg: 0xeaec_efff,
    rail_active_bg: 0xffff_ffff,
    rail_icon_fg: 0x6b72_80ff,
    rail_icon_fg_active: 0x168a_cdff,
    surface_elevated: 0xffff_ffff,
    surface_glass: 0xffff_ffd9,
    border_hairline: 0x0000_0014,
    window_bg_over: 0xf1f1_f1ff,
    window_bg_ripple: 0xe5e5_e5ff,
    shadow_fg: 0x0000_0018,
    accent: 0x40a7_e3ff,
    accent_hover: 0x39a5_dbff,
    accent_ripple: 0x2095_d0ff,
    active_text: 0x168a_cdff,
    fg_primary: 0x0000_00ff,
    fg_bold: 0x2222_22ff,
    fg_muted: 0x6b6b_6bff,
    fg_on_accent: 0xffff_ffff,
    placeholder_fg: 0x9999_99ff,
    placeholder_fg_active: 0xaaaa_aaff,
    dialogs_bg: 0xffff_ffff,
    dialogs_hover: 0xf1f1_f1ff,
    dialogs_active: 0x419f_d9ff,
    dialogs_name_fg: 0x2222_22ff,
    dialogs_name_fg_active: 0xffff_ffff,
    dialogs_text_fg: 0x6b6b_6bff,
    dialogs_text_fg_active: 0xffff_ffff,
    dialogs_date_fg: 0x6b6b_6bff,
    dialogs_date_fg_active: 0xffff_ffff,
    dialogs_unread_bg: 0x40a7_e3ff,
    dialogs_unread_bg_muted: 0xbbbb_bbff,
    dialogs_unread_fg: 0xffff_ffff,
    dialogs_unread_fg_active: 0x419f_d9ff,
    dialogs_draft_fg: 0xdd4b_39ff,
    dialogs_sent_icon_fg: 0x5dc4_52ff,
    dialogs_online_badge_fg: 0x4dc9_20ff,
    msg_in_bg: 0xffff_ffff,
    msg_out_bg: 0xeffd_deff,
    msg_in_selected: 0xc2dc_f2ff,
    msg_out_selected: 0xcbeb_b5ff,
    history_text_in_fg: 0x0000_00ff,
    history_text_out_fg: 0x0000_00ff,
    msg_in_date_fg: 0x6b77_85ff,
    msg_out_date_fg: 0x4a82_44ff,
    msg_in_reply_bar: 0x37a1_deff,
    msg_out_reply_bar: 0x5eb8_54ff,
    history_compose_area_bg: 0xfdfd_fdff,
    history_compose_area_fg: 0x0000_00ff,
    history_compose_area_fg_service: 0x6b6b_6bff,
    service_pill_bg: 0x517c_417f,
    service_pill_fg: 0xffff_ffff,
    success: 0x57b8_4cff,
    danger: 0xd14e_4eff,
    warning: 0xed9f_20ff,
    ghost_tint: 0x8544_d6ff,
    deleted_tint: 0xd14e_4eff,
    streamer_tint: 0xed9f_20ff,
};

#[cfg(test)]
mod tests {
    use super::{
        CLASSIC_DARK, DAYLIGHT, DIALOGS_PHOTO_SIZE, DIALOGS_ROW_HEIGHT, ICON_PICKER_ICON_SIZE,
        LUXURY_FUN_STAT_BOX_WIDTH, LUXURY_TOOLTIP_DELAY, MSG_MAX_WIDTH, OBSIDIAN_GOLD,
        PEER_IDENTITY_PALETTE, TINTED_BLUE, ThemePaletteTokens, ThemePreset, ThemeTone,
        WINDOW_FILTERS_WIDTH, argb_to_rgba, blend_over, rgba_to_argb, wcag_contrast_ratio,
    };

    #[test]
    fn fork_and_core_tokens_match_style_sources() {
        assert_eq!(ICON_PICKER_ICON_SIZE, 64.0, "iconPickerIconSize = 64px");
        assert_eq!(LUXURY_TOOLTIP_DELAY, 350.0, "luxuryTooltipDelay = 350");
        assert_eq!(
            LUXURY_FUN_STAT_BOX_WIDTH, 620.0,
            "luxuryFunStatBoxWidth = 620px"
        );
        assert_eq!(DIALOGS_ROW_HEIGHT, 62.0, "dialogsRowHeight = 62px");
        assert_eq!(DIALOGS_PHOTO_SIZE, 46.0, "defaultDialogRow.photoSize");
        assert_eq!(MSG_MAX_WIDTH, 430.0, "msgMaxWidth = 430px");
        assert_eq!(WINDOW_FILTERS_WIDTH, 72.0, "windowFiltersWidth = 72px");
    }

    #[test]
    fn color_swizzle_and_alpha_compositing_work() {
        assert_eq!(
            argb_to_rgba(0x8011_2233),
            0x1122_3380,
            "ARGB alpha must move from highest byte to lowest byte"
        );
        assert_eq!(
            rgba_to_argb(0x1122_3380),
            0x8011_2233,
            "RGBA alpha must move back to highest byte"
        );
        assert_eq!(
            blend_over(0xffff_ffff, 0x0000_00ff),
            0xffff_ffff,
            "opaque foreground must cover background"
        );
        assert_eq!(
            blend_over(0xffff_ff00, 0x1234_56ff),
            0x1234_56ff,
            "zero-alpha foreground must leave background intact"
        );
    }

    #[test]
    fn all_theme_presets_have_complete_contrast_and_polarity() {
        assert_eq!(ThemePreset::ALL.len(), 4, "expected 4 curated presets");
        assert_eq!(
            PEER_IDENTITY_PALETTE.len(),
            8,
            "expected 8 peer identity colors"
        );
        for preset in ThemePreset::ALL {
            let p: &ThemePaletteTokens = preset.palette();
            assert!(!preset.id().is_empty(), "preset id must be non-empty");
            assert!(
                !preset.display_name().is_empty(),
                "preset display_name must be non-empty"
            );
            assert_eq!(
                p.window_bg & 0xff,
                0xff,
                "window_bg must be opaque for {}",
                preset.id()
            );

            let body_contrast = wcag_contrast_ratio(p.fg_primary, p.window_bg);
            assert!(
                body_contrast >= 7.0,
                "body text contrast too low ({body_contrast:.2}) for {}",
                preset.id()
            );

            let msg_in_contrast = wcag_contrast_ratio(p.history_text_in_fg, p.msg_in_bg);
            assert!(
                msg_in_contrast >= 7.0,
                "incoming bubble contrast too low ({msg_in_contrast:.2}) for {}",
                preset.id()
            );

            let msg_out_contrast = wcag_contrast_ratio(p.history_text_out_fg, p.msg_out_bg);
            assert!(
                msg_out_contrast >= 4.5,
                "outgoing bubble contrast too low ({msg_out_contrast:.2}) for {}",
                preset.id()
            );

            let dialog_contrast = wcag_contrast_ratio(p.dialogs_name_fg, p.dialogs_bg);
            assert!(
                dialog_contrast >= 7.0,
                "dialog title contrast too low ({dialog_contrast:.2}) for {}",
                preset.id()
            );

            let active_bg = blend_over(p.dialogs_active, p.dialogs_bg);
            let active_dialog_contrast = wcag_contrast_ratio(p.dialogs_name_fg_active, active_bg);
            let min_active_contrast = match p.tone {
                ThemeTone::Dark => 4.5,
                ThemeTone::Light => 2.9,
            };
            assert!(
                active_dialog_contrast >= min_active_contrast,
                "active dialog contrast too low ({active_dialog_contrast:.2}) for {}",
                preset.id()
            );
        }

        assert_eq!(OBSIDIAN_GOLD.tone, ThemeTone::Dark, "Obsidian Gold is dark");
        assert_eq!(CLASSIC_DARK.tone, ThemeTone::Dark, "Classic Dark is dark");
        assert_eq!(TINTED_BLUE.tone, ThemeTone::Dark, "Tinted Blue is dark");
        assert_eq!(DAYLIGHT.tone, ThemeTone::Light, "Daylight is light");
    }
}
