//! `364px` 1:1 Telegram Desktop Quick Settings modal: Language, Connection type (`↑↓`),
//! app version & checkboxes, interface scale slider, 4 mini chat theme cards, 9 accent dots,
//! and flat `LuxuryGram Preferences` footer row.

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::UiSnapshot;
use luxurygram_domain::settings::{LuxurySettings, ProxyConfig, WsTransportMode};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::quick_settings_scale::render_scale_slider_section;
use super::quick_settings_theme::{
    render_accent_swatches, render_quick_toggle_rows, render_theme_cards_section,
};
use super::{animated_modal_backdrop, modal_close_icon_button, tdesktop_section_divider};
use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::state::{ActiveOverlay, ControlCenterTab};
use crate::theme::LuxuryTheme;

/// Interactive callbacks wired from [`render_quick_settings_modal`].
#[derive(Clone)]
pub struct QuickSettingsActions {
    /// Dispatches domain setting/theme/command updates.
    pub on_command: CommandCallback,
    /// Opens `LanguagePicker`, `ProxySettings`, or `ControlCenter`.
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Applies or clears an accent swatch override (`None` = preset default).
    pub on_select_accent: UiValueCallback<Option<u32>>,
    /// Dismisses the Quick Settings modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for QuickSettingsActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickSettingsActions")
            .finish_non_exhaustive()
    }
}

/// Renders the animated `364px` 1:1 Telegram Desktop Settings dialog.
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
    let open_cc = Rc::clone(&actions.on_open_overlay);
    let hover_bg = theme.row_hover;

    let title = lookup(locale, LangKey::MenuSettings);
    let (version_sub, prefs_label) = match locale {
        Locale::Ru => ("Версия 1.0.26 x64", "Настройки LuxuryGram"),
        _ => ("Version 1.0.26 x64", "LuxuryGram Preferences"),
    };

    let card = div()
        .flex()
        .flex_col()
        .w(px(theme.scaled(364.0).clamp(340.0, 480.0)))
        .max_h(px(640.0))
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .rounded(px(10.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .px(px(22.0))
                .pt(px(16.0))
                .pb(px(14.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(theme.scaled(16.5)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(modal_close_icon_button("qs-close-btn", theme, close_btn)),
        )
        .child(tdesktop_section_divider(theme))
        .child(
            div()
                .id("qs-scroll-body")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .child(render_nav_rows(settings, locale, theme, actions))
                .child(tdesktop_section_divider(theme))
                .child(render_app_section(
                    settings,
                    version_sub,
                    locale,
                    theme,
                    &actions.on_command,
                ))
                .child(tdesktop_section_divider(theme))
                .child(render_appearance_section(
                    settings,
                    active_accent_rgb,
                    locale,
                    theme,
                    actions,
                )),
        )
        .child(tdesktop_section_divider(theme))
        .child(
            div().flex_none().py(px(4.0)).child(
                div()
                    .id("qs-open-control-center")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .w_full()
                    .px(px(22.0))
                    .py(px(12.0))
                    .hover(move |s| s.bg(hover_bg))
                    .text_color(theme.text_primary)
                    .text_size(px(theme.scaled(13.5)))
                    .on_click(move |_, window, cx| {
                        open_cc(
                            ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode),
                            window,
                            cx,
                        );
                    })
                    .child(prefs_label),
            ),
        );

    animated_modal_backdrop("quick-settings-backdrop", card, theme, &actions.on_close)
}

fn render_nav_rows(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let lang_label = match locale {
        Locale::Ru => "Язык",
        _ => "Language",
    };
    let conn_label = match locale {
        Locale::Ru => "Тип подключения",
        _ => "Connection type",
    };
    let conn_val = connection_summary(settings, locale);
    let open_lang = Rc::clone(&actions.on_open_overlay);
    let open_proxy = Rc::clone(&actions.on_open_overlay);

    div()
        .flex()
        .flex_col()
        .py(px(6.0))
        .child(qs_nav_row(
            "qs-row-language",
            render_ui_icon(
                UiIconRef::new(common_icons::SECTION_LANGUAGE, "🌐", 18.0),
                theme.text_secondary,
            ),
            lang_label,
            locale.native_name(),
            theme,
            move |window, cx| open_lang(ActiveOverlay::LanguagePicker, window, cx),
        ))
        .child(qs_nav_row(
            "qs-row-connection",
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(18.0))
                .h(px(18.0))
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child("↑↓")
                .into_any_element(),
            conn_label,
            conn_val,
            theme,
            move |window, cx| open_proxy(ActiveOverlay::ProxySettings, window, cx),
        ))
}

fn render_app_section(
    settings: &LuxurySettings,
    version_sub: &'static str,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    div()
        .flex()
        .flex_col()
        .py(px(8.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .px(px(22.0))
                .py(px(6.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(theme.scaled(13.5)))
                        .font_weight(FontWeight::MEDIUM)
                        .child("LuxuryGram Desktop"),
                )
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(theme.scaled(12.0)))
                        .child(version_sub),
                ),
        )
        .child(render_quick_toggle_rows(
            settings, locale, theme, on_command,
        ))
}

fn render_appearance_section(
    settings: &LuxurySettings,
    active_accent_rgb: Option<u32>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    div()
        .flex()
        .flex_col()
        .py(px(10.0))
        .child(render_scale_slider_section(
            settings,
            locale,
            theme,
            &actions.on_command,
        ))
        .child(render_theme_cards_section(
            settings.theme_preset,
            locale,
            theme,
            &actions.on_command,
        ))
        .child(render_accent_swatches(
            active_accent_rgb,
            locale,
            theme,
            &actions.on_select_accent,
        ))
}

fn qs_nav_row(
    id: &'static str,
    icon_el: gpui::AnyElement,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .px(px(22.0))
        .py(px(10.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(icon_el)
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(theme.scaled(13.5)))
                        .child(label.into()),
                ),
        )
        .child(
            div()
                .text_color(theme.active_text)
                .text_size(px(theme.scaled(13.5)))
                .child(value.into()),
        )
}

fn connection_summary(settings: &LuxurySettings, locale: Locale) -> SharedString {
    match &settings.proxy {
        ProxyConfig::Disabled => match settings.ws_transport_mode {
            WsTransportMode::Always => SharedString::from("WebSocket"),
            WsTransportMode::Auto => SharedString::from("TCP / WS"),
            _ => SharedString::from("TCP"),
        },
        ProxyConfig::System => SharedString::from(match locale {
            Locale::Ru => "Системный прокси",
            _ => "System proxy",
        }),
        ProxyConfig::Socks5 { host, port, .. } => {
            SharedString::from(format!("SOCKS5 {host}:{port}"))
        }
        ProxyConfig::Http { host, port, .. } => SharedString::from(format!("HTTP {host}:{port}")),
        ProxyConfig::Mtproto { host, port, .. } => {
            SharedString::from(format!("MTProto {host}:{port}"))
        }
        ProxyConfig::Vmess { .. } => SharedString::from("VMess"),
        ProxyConfig::Vless { .. } => SharedString::from("VLESS"),
        _ => SharedString::from("Proxy"),
    }
}
