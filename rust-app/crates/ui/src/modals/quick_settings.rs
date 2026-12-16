//! Sleek `390px` Telegram Desktop Quick Settings modal: Language, Connection type,
//! interface scale stepper, 4 visual mini chat theme preview cards, accent swatches, and quick toggles.

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_domain::settings::{LuxurySettings, ProxyConfig, WsTransportMode};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::animated_modal_backdrop;
use super::quick_settings_theme::{
    render_accent_swatches, render_quick_toggle_rows, render_theme_cards_section,
};
use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::widgets::{ButtonVariant, action_pill, glass_card};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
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

/// Renders the animated `390px` Quick Settings dialog accessible from onboarding and main menu.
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

    let title = lookup(locale, LangKey::MenuSettings);
    let cc_label = match locale {
        Locale::Ru => "Открыть LuxuryGram Control Center",
        _ => "Open Advanced LuxuryGram Control Center",
    };

    let card = glass_card(theme)
        .w(px(390.0))
        .max_h(px(640.0))
        .bg(theme.sidebar_bg)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(18.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(action_pill(
                    "qs-close-btn",
                    "×",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_btn(window, cx),
                )),
        )
        .child(
            div()
                .id("qs-scroll-body")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p(px(14.0))
                .gap(px(10.0))
                .child(render_nav_rows(settings, locale, theme, actions))
                .child(render_scale_stepper(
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
                .child(render_quick_toggle_rows(
                    settings,
                    locale,
                    theme,
                    &actions.on_command,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .px(px(14.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .child(action_pill(
                    "qs-open-control-center",
                    cc_label,
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| {
                        open_cc(
                            ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode),
                            window,
                            cx,
                        );
                    },
                )),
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
        .gap(px(4.0))
        .child(qs_nav_row(
            "qs-row-language",
            UiIconRef::new(common_icons::SECTION_LANGUAGE, "🌐", 16.0),
            lang_label,
            locale.native_name(),
            theme,
            move |window, cx| open_lang(ActiveOverlay::LanguagePicker, window, cx),
        ))
        .child(qs_nav_row(
            "qs-row-connection",
            UiIconRef::new(luxury_icons::SERVER_READ, "⇄", 16.0),
            conn_label,
            conn_val,
            theme,
            move |window, cx| open_proxy(ActiveOverlay::ProxySettings, window, cx),
        ))
}

fn render_scale_stepper(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let label = match locale {
        Locale::Ru => "Масштаб интерфейса",
        _ => "Default interface scale",
    };
    let mut pills = div().flex().items_center().gap(px(6.0));
    for scale in [100_u16, 110, 125, 150] {
        let emit = Rc::clone(on_command);
        let mut next = settings.clone();
        next.ui_scale_percent = scale;
        let variant = if settings.ui_scale_percent == scale {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };
        pills = pills.child(action_pill(
            ("qs-scale", usize::from(scale)),
            format!("{scale}%"),
            variant,
            theme,
            move |_, _, _| emit(CoreCommand::UpdateSettings(next.clone())),
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(6.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(pills)
}

fn qs_nav_row(
    id: &'static str,
    icon: UiIconRef,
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
        .gap(px(10.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(render_ui_icon(icon, theme.text_secondary))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label.into()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_color(theme.accent_hover)
                .text_size(px(12.5))
                .child(value.into())
                .child("›"),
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
