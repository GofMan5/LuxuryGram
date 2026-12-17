//! Curated GPUI themes, `.tdesktop-theme` palette overrides, and accessibility motion tokens.

use compact_str::CompactString;
use gpui::{App, Global, Rgba, rgba};
use luxurygram_design_tokens::{
    DEFAULT_BUBBLE_RADIUS, MAX_AVATAR_CORNERS, PEER_IDENTITY_PALETTE, ThemePaletteTokens,
    ThemePreset as DesignThemePreset, ThemeTone, argb_to_rgba, wcag_contrast_ratio,
};
use luxurygram_domain::settings::{GeneralToggles, LuxurySettings, ThemePreset};

use crate::error::UiError;

/// Closed animation policy matching OS/setting reduced-motion preferences.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant accessibility motion policy"
)]
pub enum MotionSetting {
    /// Smooth transitions and spring hovers enabled.
    #[default]
    Normal,
    /// Instantaneous opacity/focus transitions for reduced motion.
    Reduced,
}

/// Resolved GPUI color and metric theme stored as a GPUI [`Global`].
#[derive(Debug, Clone, PartialEq)]
pub struct LuxuryTheme {
    /// Active curated preset.
    pub preset: ThemePreset,
    /// Active mutable palette tokens derived from `luxurygram-design-tokens`.
    pub tokens: ThemePaletteTokens,
    /// Motion setting synced with `GeneralToggles::INTERFACE_ANIMATIONS`.
    pub motion: MotionSetting,
    /// Avatar squircle radius (`0..=23`, clamped to [`MAX_AVATAR_CORNERS`]).
    pub avatar_corners: f32,
    /// Popup/context menu border radius (`2..=18`).
    pub menu_radius: f32,
    /// Message bubble border radius (`0..=20`).
    pub bubble_radius: f32,
    /// Bubble max width multiplier (`1.0..=4.0`).
    pub wide_multiplier: f32,
    /// Preferred monospace font family for code blocks & Peer ID badges.
    pub mono_font: CompactString,
    /// Active UI scale percentage (`50..=300`, default `100`).
    pub ui_scale_percent: u16,
    /// Number of active custom `.tdesktop-theme` overrides applied on top of `preset`.
    pub override_count: usize,
    /// Frameless window titlebar strip background (`titleBg`, `#1F2936` in `ClassicDark`).
    pub title_bg: Rgba,
    /// Primary window surface color (alpha-tuned when Mica Alt backdrop is active).
    pub window_bg: Rgba,
    /// Slim folder rail backdrop.
    pub rail_bg: Rgba,
    /// Dialog list column backdrop.
    pub sidebar_bg: Rgba,
    /// Elevated glass card fill.
    pub surface_card: Rgba,
    /// Active/hovered elevated surface fill.
    pub surface_elevated: Rgba,
    /// Search pill and input field fill (`#242F3D` in `ClassicDark`).
    pub input_bg: Rgba,
    /// Dialog/menu row hover surface (`#202B36` in `ClassicDark`).
    pub row_hover: Rgba,
    /// Translucent overlay/popover backdrop.
    pub surface_glass: Rgba,
    /// Primary accent color (`#5288C1` in `ClassicDark`, gold in `ObsidianGold`).
    pub accent: Rgba,
    /// Accent hover state color.
    pub accent_hover: Rgba,
    /// Active inline link / interactive value text (`#6AB3F3` in `ClassicDark`).
    pub active_text: Rgba,
    /// Subtle translucent accent wash for pills and active indicators.
    pub accent_subtle: Rgba,
    /// High-contrast primary copy color.
    pub text_primary: Rgba,
    /// Secondary subtitle / timestamp color.
    pub text_secondary: Rgba,
    /// Muted hint / disabled copy color.
    pub text_muted: Rgba,
    /// Incoming message bubble surface.
    pub bubble_in: Rgba,
    /// Outgoing message bubble surface.
    pub bubble_out: Rgba,
    /// Hairline border stroke for cards, drawers, and bubbles.
    pub border_subtle: Rgba,
    /// Destructive / error / Anti-Recall deleted warning tone.
    pub danger: Rgba,
    /// Online / connected / verified tone.
    pub success: Rgba,
    /// Caution / slow-link / `FloodWait` warning tone.
    pub warning: Rgba,
    /// Accent emblem / reply highlight (`#6AB3F3` in `ClassicDark`, gold in `ObsidianGold`).
    pub gold_badge: Rgba,
    /// Folder rail unmuted unread badge fill (`#E05252` in `ClassicDark`).
    pub unread_unmuted_bg: Rgba,
    /// Muted unread badge fill (`#3E546A` in `ClassicDark`).
    pub unread_muted_bg: Rgba,
    /// Outgoing read checkmark tint (`#5DC452` in `ClassicDark`).
    pub read_tick: Rgba,
    /// QR dark module fill.
    pub qr_dark: Rgba,
    /// QR light quiet-zone fill.
    pub qr_light: Rgba,
}

impl Global for LuxuryTheme {}

impl Default for LuxuryTheme {
    fn default() -> Self {
        Self::from_preset(ThemePreset::ClassicDark)
    }
}

impl LuxuryTheme {
    /// Builds a resolved [`LuxuryTheme`] from a domain [`ThemePreset`].
    #[must_use]
    pub fn from_preset(preset: ThemePreset) -> Self {
        let tokens = palette_for_domain_preset(preset);
        Self::from_tokens(preset, tokens, MotionSetting::Normal)
    }

    /// Synchronizes all palette, metric, and motion tokens from [`LuxurySettings`].
    pub fn sync_from_settings(&mut self, settings: &LuxurySettings) {
        if self.preset != settings.theme_preset {
            self.preset = settings.theme_preset;
            self.tokens = *palette_for_domain_preset(settings.theme_preset);
            self.override_count = 0;
            self.recompute_colors();
        }
        self.motion = motion_from_settings(settings);
        let max_corners = u8::try_from(MAX_AVATAR_CORNERS).unwrap_or(24);
        self.avatar_corners = f32::from(settings.avatar_corners.min(max_corners));
        self.menu_radius = f32::from(settings.menu_radius.clamp(2, 18));
        self.bubble_radius = f32::from(settings.message_bubble_radius.min(20));
        self.wide_multiplier = settings.wide_multiplier.clamp(1.0, 4.0);
        self.mono_font.clone_from(&settings.mono_font);
        self.ui_scale_percent = settings.ui_scale_percent.clamp(50, 300);

        if settings.general.contains(GeneralToggles::MICA_BACKDROP)
            && self.tokens.tone == ThemeTone::Dark
        {
            let alpha = if self.preset == ThemePreset::ClassicDark {
                0.96
            } else {
                0.90
            };
            self.window_bg = with_alpha(rgba(self.tokens.window_bg), alpha);
            self.rail_bg = with_alpha(rgba(self.tokens.rail_bg), 0.96);
        } else {
            self.window_bg = rgba(self.tokens.window_bg);
            self.rail_bg = rgba(self.tokens.rail_bg);
        }
    }

    /// Reads the active [`LuxuryTheme`] global if initialized, else falls back to Classic Dark.
    #[must_use]
    pub fn of(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }

    /// Parses and applies `.tdesktop-theme` `key: #AARRGGBB;` / `key: #RRGGBB;` lines.
    ///
    /// Returns the number of recognized palette tokens overridden.
    ///
    /// # Errors
    ///
    /// Returns [`UiError::InvalidThemeSyntax`] if a non-comment line is malformed or has an
    /// invalid hex color literal.
    pub fn apply_tdesktop_theme(&mut self, source: &str) -> Result<usize, UiError> {
        let mut applied = 0usize;
        for (idx, raw_line) in source.lines().enumerate() {
            let line_no = idx.saturating_add(1);
            let stripped = raw_line.split("//").next().unwrap_or("").trim();
            if stripped.is_empty() {
                continue;
            }
            let body = stripped
                .strip_suffix(';')
                .ok_or(UiError::InvalidThemeSyntax {
                    line: line_no,
                    reason: "expected trailing `;` on property line",
                })?;
            let (raw_key, raw_val) = body.split_once(':').ok_or(UiError::InvalidThemeSyntax {
                line: line_no,
                reason: "expected `key: value;` syntax",
            })?;
            let key = raw_key.trim();
            let val = raw_val.trim();
            if val.starts_with('#') {
                let parsed_rgba = parse_tdesktop_hex(val, line_no)?;
                if self.apply_token_override(key, parsed_rgba) {
                    applied = applied.saturating_add(1);
                }
            }
        }
        self.override_count = applied;
        if applied > 0 {
            self.recompute_colors();
        }
        Ok(applied)
    }

    /// Clears custom `.tdesktop-theme` overrides and restores the active preset palette.
    pub fn reset_overrides(&mut self) {
        self.tokens = *palette_for_domain_preset(self.preset);
        self.override_count = 0;
        self.recompute_colors();
    }

    /// Applies or clears a custom 24-bit RGB accent swatch override on top of the active preset.
    pub fn apply_accent_override(&mut self, accent_rgb: Option<u32>) {
        if let Some(rgb24) = accent_rgb {
            let color = rgba((rgb24 << 8) | 0xFF);
            self.accent = color;
            self.accent_hover = color;
            self.active_text = color;
            self.accent_subtle = with_alpha(color, 0.24);
            self.gold_badge = color;
        } else {
            // Restore only accent tokens from the active palette so Mica backdrop alpha
            // applied by `sync_from_settings` on `window_bg` and `rail_bg` stays intact.
            self.accent = rgba(self.tokens.accent);
            self.accent_hover = rgba(self.tokens.accent_hover);
            self.active_text = rgba(self.tokens.active_text);
            self.accent_subtle = rgba(self.tokens.dialogs_active);
            self.gold_badge = rgba(self.tokens.active_text);
        }
    }

    /// Scales a baseline logical pixel dimension by [`Self::ui_scale_percent`].
    #[must_use]
    pub fn scaled(&self, base: f32) -> f32 {
        scaled_px(base, self.ui_scale_percent)
    }

    /// Scales a baseline logical pixel dimension and returns GPUI [`gpui::Pixels`].
    #[must_use]
    pub fn scaled_px(&self, base: f32) -> gpui::Pixels {
        gpui::px(self.scaled(base))
    }

    /// Computes WCAG 2.x contrast ratio between primary text and window background.
    #[must_use]
    pub fn primary_text_contrast(&self) -> f64 {
        wcag_contrast_ratio(self.tokens.fg_primary, self.tokens.window_bg)
    }

    /// Returns whether this theme currently uses a dark backdrop.
    #[must_use]
    pub const fn is_dark(&self) -> bool {
        matches!(self.tokens.tone, ThemeTone::Dark)
    }

    fn from_tokens(
        preset: ThemePreset,
        tokens: &ThemePaletteTokens,
        motion: MotionSetting,
    ) -> Self {
        let mut theme = Self {
            preset,
            tokens: *tokens,
            motion,
            avatar_corners: 23.0,
            menu_radius: 10.0,
            bubble_radius: DEFAULT_BUBBLE_RADIUS,
            wide_multiplier: 1.0,
            mono_font: CompactString::const_new("Cascadia Mono"),
            ui_scale_percent: 100,
            override_count: 0,
            title_bg: rgba(tokens.title_bg),
            window_bg: rgba(tokens.window_bg),
            rail_bg: rgba(tokens.rail_bg),
            sidebar_bg: rgba(tokens.dialogs_bg),
            surface_card: rgba(tokens.surface_elevated),
            surface_elevated: rgba(tokens.window_bg_over),
            input_bg: rgba(tokens.surface_elevated),
            row_hover: rgba(tokens.dialogs_hover),
            surface_glass: rgba(tokens.surface_glass),
            accent: rgba(tokens.accent),
            accent_hover: rgba(tokens.accent_hover),
            active_text: rgba(tokens.active_text),
            accent_subtle: rgba(tokens.dialogs_active),
            text_primary: rgba(tokens.fg_primary),
            text_secondary: rgba(tokens.fg_muted),
            text_muted: rgba(tokens.placeholder_fg),
            bubble_in: rgba(tokens.msg_in_bg),
            bubble_out: rgba(tokens.msg_out_bg),
            border_subtle: rgba(tokens.border_hairline),
            danger: rgba(tokens.danger),
            success: rgba(tokens.success),
            warning: rgba(tokens.warning),
            gold_badge: rgba(tokens.active_text),
            unread_unmuted_bg: rgba(0xE052_52FF),
            unread_muted_bg: rgba(tokens.dialogs_unread_bg_muted),
            read_tick: rgba(tokens.dialogs_sent_icon_fg),
            qr_dark: rgba(0x1111_16FF),
            qr_light: rgba(0xFFFF_FFFF),
        };
        theme.recompute_colors();
        theme
    }

    fn recompute_colors(&mut self) {
        self.title_bg = rgba(self.tokens.title_bg);
        self.window_bg = rgba(self.tokens.window_bg);
        self.rail_bg = rgba(self.tokens.rail_bg);
        self.sidebar_bg = rgba(self.tokens.dialogs_bg);
        self.surface_card = rgba(self.tokens.surface_elevated);
        self.surface_elevated = rgba(self.tokens.window_bg_over);
        self.input_bg = rgba(self.tokens.surface_elevated);
        self.row_hover = rgba(self.tokens.dialogs_hover);
        self.surface_glass = rgba(self.tokens.surface_glass);
        self.accent = rgba(self.tokens.accent);
        self.accent_hover = rgba(self.tokens.accent_hover);
        self.active_text = rgba(self.tokens.active_text);
        self.accent_subtle = rgba(self.tokens.dialogs_active);
        self.text_primary = rgba(self.tokens.fg_primary);
        self.text_secondary = rgba(self.tokens.fg_muted);
        self.text_muted = rgba(self.tokens.placeholder_fg);
        self.bubble_in = rgba(self.tokens.msg_in_bg);
        self.bubble_out = rgba(self.tokens.msg_out_bg);
        self.border_subtle = rgba(self.tokens.border_hairline);
        self.danger = rgba(self.tokens.danger);
        self.success = rgba(self.tokens.success);
        self.warning = rgba(self.tokens.warning);
        self.gold_badge = rgba(self.tokens.active_text);
        self.unread_unmuted_bg = if self.tokens.tone == ThemeTone::Light {
            rgba(self.tokens.accent)
        } else {
            rgba(0xE052_52FF)
        };
        self.unread_muted_bg = rgba(self.tokens.dialogs_unread_bg_muted);
        self.read_tick = rgba(self.tokens.dialogs_sent_icon_fg);
    }

    fn apply_token_override(&mut self, key: &str, color_rgba: u32) -> bool {
        match key {
            "windowBg" => self.tokens.window_bg = color_rgba,
            "windowBgActive" | "windowBgRipple" | "activeButtonBg" => {
                self.tokens.accent = color_rgba;
            }
            "dialogsBgActive" => self.tokens.dialogs_active = color_rgba,
            "windowBgOver" | "dialogsBgOver" => self.tokens.window_bg_over = color_rgba,
            "dialogsBg" | "historyComposeAreaBg" => self.tokens.dialogs_bg = color_rgba,
            "windowFg" | "historyTextInFg" => self.tokens.fg_primary = color_rgba,
            "windowSubTextFg" => self.tokens.fg_muted = color_rgba,
            "windowActiveTextFg" => self.tokens.active_text = color_rgba,
            "msgInBg" => self.tokens.msg_in_bg = color_rgba,
            "msgOutBg" => self.tokens.msg_out_bg = color_rgba,
            "windowBoldFg" => self.tokens.fg_bold = color_rgba,
            "attentionButtonFg" => self.tokens.danger = color_rgba,
            _ => return false,
        }
        true
    }
}

/// Converts a `luxurygram_domain` [`ThemePreset`] into its `design_tokens` counterpart.
#[must_use]
pub const fn to_design_preset(preset: ThemePreset) -> DesignThemePreset {
    match preset {
        ThemePreset::ClassicDark => DesignThemePreset::ClassicDark,
        ThemePreset::TintedBlue => DesignThemePreset::TintedBlue,
        ThemePreset::Daylight => DesignThemePreset::Daylight,
        _ => DesignThemePreset::ObsidianGold,
    }
}

/// Resolves the static [`ThemePaletteTokens`] for `preset` (used by theme preview cards).
#[must_use]
pub const fn preset_preview_tokens(preset: ThemePreset) -> &'static ThemePaletteTokens {
    palette_for_domain_preset(preset)
}

const CLASSIC_DARK_TDESKTOP: ThemePaletteTokens = ThemePaletteTokens {
    window_bg: 0x0E16_21FF,
    rail_bg: 0x0E16_21FF,
    dialogs_bg: 0x1721_2BFF,
    surface_elevated: 0x242F_3DFF,
    surface_glass: 0x1721_2BF5,
    border_hairline: 0xFFFF_FF12,
    window_bg_over: 0x202B_36FF,
    dialogs_hover: 0x202B_36FF,
    dialogs_active: 0x2B52_78FF,
    dialogs_unread_bg: 0x5288_C1FF,
    dialogs_unread_bg_muted: 0x3E54_6AFF,
    placeholder_fg: 0x6C78_83FF,
    fg_muted: 0x7F91_A4FF,
    accent: 0x5288_C1FF,
    accent_hover: 0x6AB3_F3FF,
    active_text: 0x6AB3_F3FF,
    history_compose_area_bg: 0x1721_2BFF,
    ..luxurygram_design_tokens::CLASSIC_DARK
};

/// Looks up curated palette tokens for a domain [`ThemePreset`].
#[must_use]
pub const fn palette_for_domain_preset(preset: ThemePreset) -> &'static ThemePaletteTokens {
    match preset {
        ThemePreset::ClassicDark => &CLASSIC_DARK_TDESKTOP,
        _ => to_design_preset(preset).palette(),
    }
}

/// Deterministic peer avatar tint from [`PEER_IDENTITY_PALETTE`].
#[must_use]
pub fn peer_identity_color(peer_id: i64) -> Rgba {
    let idx_u64 = peer_id.unsigned_abs() % u64::try_from(PEER_IDENTITY_PALETTE.len()).unwrap_or(8);
    let idx = usize::try_from(idx_u64).unwrap_or(0);
    rgba(PEER_IDENTITY_PALETTE[idx].userpic_bottom)
}

/// Returns a copy of `color` with modified alpha channel (`0.0..=1.0`).
#[must_use]
pub fn with_alpha(mut color: Rgba, alpha: f32) -> Rgba {
    color.alpha = alpha.clamp(0.0, 1.0);
    color
}

/// Computes `base * scale_percent / 100.0` scaled metric without raw `as` casts.
#[must_use]
pub fn scaled_px(base: f32, ui_scale_percent: u16) -> f32 {
    let clamped = f32::from(ui_scale_percent.clamp(50, 300));
    base * (clamped / 100.0)
}

const fn motion_from_settings(settings: &LuxurySettings) -> MotionSetting {
    if settings
        .general
        .contains(GeneralToggles::INTERFACE_ANIMATIONS)
    {
        MotionSetting::Normal
    } else {
        MotionSetting::Reduced
    }
}

fn parse_tdesktop_hex(hex_with_hash: &str, line: usize) -> Result<u32, UiError> {
    let hex = hex_with_hash
        .strip_prefix('#')
        .ok_or(UiError::InvalidThemeSyntax {
            line,
            reason: "expected `#` prefix on hex color",
        })?;
    match hex.len() {
        6 => {
            let rgb = u32::from_str_radix(hex, 16).map_err(|_| UiError::InvalidThemeSyntax {
                line,
                reason: "invalid 6-digit hex color",
            })?;
            Ok((rgb << 8) | 0xFF)
        }
        8 => {
            let raw = u32::from_str_radix(hex, 16).map_err(|_| UiError::InvalidThemeSyntax {
                line,
                reason: "invalid 8-digit hex color",
            })?;
            Ok(argb_to_rgba(raw))
        }
        _ => Err(UiError::InvalidThemeSyntax {
            line,
            reason: "expected #RRGGBB or #AARRGGBB color literal",
        }),
    }
}
