//! Spacious two-pane desktop Settings hub (`~800x560px`): left icon rail (`General`,
//! `Appearance`, `Network`, `Privacy`, `About`) paired with grouped rounded-`12px` content cards.

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::settings::LuxurySettings;
use luxurygram_domain::{LUXURY_PRODUCT_VERSION, ToggleState, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::quick_settings_sections::{render_appearance_section, render_general_section};
use super::quick_settings_sections_extra::{
    render_about_section, render_network_section, render_privacy_section,
};
use super::{animated_modal_backdrop, modal_close_icon_button, sleek_sidebar_nav_row};
use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::icons::{UiIconRef, app_icon_emblem, common_icons};
use crate::state::{ActiveOverlay, QuickSettingsSection};
use crate::theme::{LuxuryTheme, with_alpha};

/// Interactive callbacks and section selection state wired into [`render_quick_settings_modal`].
#[derive(Clone)]
pub struct QuickSettingsActions {
    /// Active left-rail navigation section inside the Settings window.
    pub active_section: QuickSettingsSection,
    /// Switches the active [`QuickSettingsSection`] tab in `UiWorkspaceState`.
    pub on_select_section: UiValueCallback<QuickSettingsSection>,
    /// Dispatches domain setting/theme/command updates.
    pub on_command: CommandCallback,
    /// Opens `LanguagePicker`, `ProxySettings`, or `ControlCenter`.
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Applies or clears an accent swatch override (`None` = preset default).
    pub on_select_accent: UiValueCallback<Option<u32>>,
    /// Dismisses the Settings modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for QuickSettingsActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickSettingsActions")
            .field("active_section", &self.active_section)
            .finish_non_exhaustive()
    }
}

/// Renders the two-pane glass Settings hub (`800x560px` scaled, `220px` left rail + scrollable cards).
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

    let right_panel = div()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .px(px(22.0))
                .py(px(16.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(theme.scaled(20.0)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(sec_title),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .text_size(px(theme.scaled(12.0)))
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
                .p(px(18.0))
                .child(body),
        );

    let window_card = div()
        .flex()
        .flex_row()
        .w(px(theme.scaled(820.0).clamp(680.0, 980.0)))
        .h(px(theme.scaled(600.0).clamp(500.0, 700.0)))
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .rounded(px(14.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .overflow_hidden()
        .child(rail)
        .child(right_panel);

    animated_modal_backdrop(
        "quick-settings-backdrop",
        window_card,
        theme,
        &actions.on_close,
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
        .justify_between()
        .gap(px(8.0))
        .px(px(8.0))
        .pb(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .min_w_0()
                .child(app_icon_emblem(settings.app_icon, 28.0, theme))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(theme.scaled(15.5)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(lookup(locale, LangKey::MenuSettings)),
                ),
        )
        .child(
            div()
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .bg(with_alpha(theme.accent, 0.14))
                .text_color(theme.accent)
                .text_size(px(theme.scaled(11.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("v{LUXURY_PRODUCT_VERSION}")),
        );

    let mut rail = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(4.0))
        .w(px(220.0))
        .h_full()
        .p(px(12.0))
        .bg(theme.rail_bg)
        .border_r_1()
        .border_color(theme.border_subtle)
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
            UiIconRef::new(common_icons::STEALTH, "🌐", 18.0),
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
                Locale::Ru => "Данные и О программе",
                _ => "Storage & About",
            },
            UiIconRef::new(common_icons::SECTION_INFO, "ℹ", 18.0),
        ),
    }
}

fn section_heading(sec: QuickSettingsSection, locale: Locale) -> (&'static str, &'static str) {
    match (sec, locale) {
        (QuickSettingsSection::General, Locale::Ru) => {
            ("Основные", "Язык, масштаб и поведение окна")
        }
        (QuickSettingsSection::General, _) => ("General", "Language, scale, and window behavior"),
        (QuickSettingsSection::Appearance, Locale::Ru) => {
            ("Внешний вид", "Цветовая тема, акцент и палитра")
        }
        (QuickSettingsSection::Appearance, _) => {
            ("Appearance", "Color theme, accent color, and styling")
        }
        (QuickSettingsSection::Network, Locale::Ru) => {
            ("Подключение", "Транспорт MTProto и прокси-сервер")
        }
        (QuickSettingsSection::Network, _) => ("Connection", "MTProto transport and proxy server"),
        (QuickSettingsSection::Privacy, Locale::Ru) => {
            ("Приватность", "Ghost Mode, Anti-Recall и инструменты")
        }
        (QuickSettingsSection::Privacy, _) => {
            ("Privacy", "Ghost Mode, Anti-Recall, and LuxuryGram tools")
        }
        (QuickSettingsSection::About, Locale::Ru) => (
            "Данные и О программе",
            "Шифрованное хранилище tdata и версия",
        ),
        (QuickSettingsSection::About, _) => (
            "Storage & About",
            "Encrypted tdata storage and client version",
        ),
    }
}
