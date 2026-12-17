//! Full-pane modern two-column desktop Settings hub (`236px` navigation rail + layered rounded-`14px` cards).

use core::fmt;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Bounds, Div, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, Pixels, StatefulInteractiveElement as _, Styled, div,
    ease_out_quint, px,
};
use luxurygram_domain::settings::LuxurySettings;
use luxurygram_domain::{LUXURY_PRODUCT_VERSION, ToggleState, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::quick_settings_sections::{
    render_appearance_section, render_general_section, settings_card_border,
};
use super::quick_settings_sections_extra::{
    render_about_section, render_network_section, render_privacy_section,
};
use super::{modal_close_icon_button, sleek_sidebar_nav_row};
use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::icons::{UiIconRef, app_icon_emblem, common_icons};
use crate::state::{ActiveOverlay, QuickSettingsSection};
use crate::theme::{LuxuryTheme, MotionSetting, with_alpha};

/// Pointer-drag scale callback receiving live percentage and slider track bounds.
pub type ScaleDragCallback = Rc<dyn Fn(u16, Bounds<Pixels>, &mut gpui::Window, &mut gpui::App)>;

/// Interactive callbacks and section selection state wired into [`render_quick_settings_modal`].
#[derive(Clone)]
pub struct QuickSettingsActions {
    /// Active left-rail navigation section inside the Settings window.
    pub active_section: QuickSettingsSection,
    /// Effective live UI scale percentage (`50..=300`, updated synchronously while dragging).
    pub active_scale_percent: u16,
    /// Switches the active [`QuickSettingsSection`] tab in `UiWorkspaceState`.
    pub on_select_section: UiValueCallback<QuickSettingsSection>,
    /// Dispatches domain setting/theme/command updates.
    pub on_command: CommandCallback,
    /// Begins smooth slider drag & applies immediate `0ms` frame scale preview.
    pub on_start_scale_drag: ScaleDragCallback,
    /// Commits a chosen UI scale percentage (`0ms` UI update + core persistence dispatch).
    pub on_commit_scale: UiValueCallback<u16>,
    /// Opens `LanguagePicker`, `ProxySettings`, or `ControlCenter`.
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Applies or clears an accent swatch override (`None` = preset default).
    pub on_select_accent: UiValueCallback<Option<u32>>,
    /// Checks for product updates and surfaces version status feedback.
    pub on_check_updates: UiVoidCallback,
    /// Dismisses the Settings view.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for QuickSettingsActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickSettingsActions")
            .field("active_section", &self.active_section)
            .finish_non_exhaustive()
    }
}

/// Renders the full-pane two-column modern Settings hub below the window titlebar.
#[must_use]
pub fn render_quick_settings_modal(
    snapshot: &UiSnapshot,
    active_accent_rgb: Option<u32>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> impl IntoElement {
    let settings = &snapshot.control_center.settings;
    let close_btn = Rc::clone(&actions.on_close);
    let active = actions.active_section;
    let (sec_title, sec_subtitle) = section_heading(active, locale);

    let rail = render_left_rail(settings, active, locale, theme, &actions.on_select_section);
    let body = match active {
        QuickSettingsSection::General => render_general_section(settings, locale, theme, actions),
        QuickSettingsSection::Appearance => {
            render_appearance_section(settings, active_accent_rgb, locale, theme, actions)
        }
        QuickSettingsSection::Network => render_network_section(settings, locale, theme, actions),
        QuickSettingsSection::Privacy => render_privacy_section(snapshot, locale, theme, actions),
        QuickSettingsSection::About => render_about_section(settings, locale, theme, actions),
    };

    let right_bg = if matches!(
        theme.tokens.tone,
        luxurygram_design_tokens::ThemeTone::Light
    ) {
        theme.window_bg
    } else {
        theme.sidebar_bg
    };

    let right_panel = render_right_panel(sec_title, sec_subtitle, body, right_bg, theme, close_btn);

    let full_sheet = div()
        .id("quick-settings-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .flex_row()
        .overflow_hidden()
        .bg(right_bg)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(rail)
        .child(right_panel);

    if theme.motion == MotionSetting::Normal {
        full_sheet
            .with_animation(
                ("quick-settings-sheet", 1_u64),
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                gpui::Styled::opacity,
            )
            .into_any_element()
    } else {
        full_sheet.into_any_element()
    }
}

fn render_right_panel(
    sec_title: &'static str,
    sec_subtitle: &'static str,
    body: Div,
    right_bg: gpui::Rgba,
    theme: &LuxuryTheme,
    close_btn: UiVoidCallback,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .bg(right_bg)
        .child(
            div()
                .flex()
                .flex_none()
                .items_start()
                .justify_between()
                .gap(px(16.0))
                .px(px(28.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(theme.scaled(22.0)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(sec_title),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .text_size(px(theme.scaled(13.0)))
                                .child(sec_subtitle),
                        ),
                )
                .child(modal_close_icon_button("qs-close-btn", theme, close_btn)),
        )
        .child(
            div()
                .id("qs-scroll-body")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .px(px(28.0))
                .pt(px(6.0))
                .pb(px(28.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(1080.0))
                        .child(body),
                ),
        )
}

fn render_left_rail(
    settings: &LuxurySettings,
    active: QuickSettingsSection,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select: &UiValueCallback<QuickSettingsSection>,
) -> Div {
    let brand = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(6.0))
        .pt(px(4.0))
        .pb(px(18.0))
        .child(
            div()
                .flex_none()
                .size(px(30.0))
                .rounded_full()
                .overflow_hidden()
                .child(app_icon_emblem(settings.app_icon, 30.0, theme)),
        )
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(16.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::MenuSettings)),
        )
        .child(
            div()
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .bg(with_alpha(theme.text_primary, 0.06))
                .border_1()
                .border_color(with_alpha(theme.text_primary, 0.08))
                .text_color(theme.text_secondary)
                .text_size(px(theme.scaled(11.0)))
                .font_weight(FontWeight::MEDIUM)
                .child(format!("v{LUXURY_PRODUCT_VERSION}")),
        );

    let mut rail = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(4.0))
        .w(px(theme.scaled(236.0).clamp(210.0, 290.0)))
        .h_full()
        .px(px(14.0))
        .py(px(18.0))
        .bg(theme.rail_bg)
        .border_r_1()
        .border_color(settings_card_border(theme))
        .child(brand);

    for (ix, sec) in QuickSettingsSection::ALL.into_iter().enumerate() {
        let (label, icon) = section_nav_spec(sec, locale);
        let state = if sec == active {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        let pick = Rc::clone(on_select);
        rail = rail.child(sleek_sidebar_nav_row(
            ("qs-nav", ix),
            icon,
            label,
            state,
            theme,
            move |window, cx| pick(sec, window, cx),
        ));
    }
    rail
}

fn section_nav_spec(sec: QuickSettingsSection, locale: Locale) -> (&'static str, UiIconRef) {
    match sec {
        QuickSettingsSection::General => (
            match locale {
                Locale::Ru => "Основные",
                _ => "General",
            },
            UiIconRef::new(common_icons::SECTION_SETTINGS, "⚙", 18.0),
        ),
        QuickSettingsSection::Appearance => (
            match locale {
                Locale::Ru => "Внешний вид",
                _ => "Appearance",
            },
            UiIconRef::new(common_icons::FOLDERS_PALETTE_SVG, "🎨", 18.0),
        ),
        QuickSettingsSection::Network => (
            match locale {
                Locale::Ru => "Подключение",
                _ => "Connection",
            },
            UiIconRef::new(common_icons::SECTION_LANGUAGE, "🌐", 18.0),
        ),
        QuickSettingsSection::Privacy => (
            match locale {
                Locale::Ru => "Приватность",
                _ => "Privacy",
            },
            UiIconRef::new(common_icons::SECTION_PRIVACY, "🛡", 18.0),
        ),
        QuickSettingsSection::About => (
            match locale {
                Locale::Ru => "Данные и о программе",
                _ => "Data & About",
            },
            UiIconRef::new(common_icons::SECTION_INFO, "ℹ", 18.0),
        ),
    }
}

fn section_heading(sec: QuickSettingsSection, locale: Locale) -> (&'static str, &'static str) {
    match (sec, locale) {
        (QuickSettingsSection::General, Locale::Ru) => {
            ("Основные", "Здесь находятся основные настройки Telegram")
        }
        (QuickSettingsSection::General, _) => (
            "General",
            "Core language, interface scale, and desktop behavior",
        ),
        (QuickSettingsSection::Appearance, Locale::Ru) => {
            ("Внешний вид", "Цветовая тема, акцентный цвет и палитра")
        }
        (QuickSettingsSection::Appearance, _) => (
            "Appearance",
            "Color theme, accent palette, and visual styling",
        ),
        (QuickSettingsSection::Network, Locale::Ru) => (
            "Подключение",
            "Транспорт MTProto и настройка прокси-сервера",
        ),
        (QuickSettingsSection::Network, _) => {
            ("Connection", "MTProto transport and proxy server settings")
        }
        (QuickSettingsSection::Privacy, Locale::Ru) => (
            "Приватность",
            "Ghost Mode, Anti-Recall и инструменты LuxuryGram",
        ),
        (QuickSettingsSection::Privacy, _) => {
            ("Privacy", "Ghost Mode, Anti-Recall, and LuxuryGram tools")
        }
        (QuickSettingsSection::About, Locale::Ru) => (
            "Данные и О программе",
            "Информация о хранилище, версии и другие данные",
        ),
        (QuickSettingsSection::About, _) => (
            "Data & About",
            "Encrypted tdata storage, client version, and updates",
        ),
    }
}
