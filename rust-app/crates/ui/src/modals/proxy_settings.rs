//! `370px` 1:1 Telegram Desktop Proxy & Connection Type setup modal accessible pre-auth and in-app.

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::settings::{ProxyConfig, ToggleState, WsTransportMode};
use luxurygram_domain::{ConnectionPhase, CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::quick_settings_popups::{QuickPopupActions, radio_circle};
use super::{animated_modal_backdrop, modal_close_icon_button};
use crate::callbacks::CommandCallback;
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{checkbox_control, flat_text_btn};
use crate::state::ActiveOverlay;
use crate::theme::LuxuryTheme;

/// Renders the `370px` 1:1 Telegram Desktop Proxy settings dialog accessible pre-auth and in-app.
#[must_use]
pub fn render_proxy_settings_modal(
    snapshot: &UiSnapshot,
    proxy_uri_input: &Entity<LuxuryTextInput>,
    ipv6_enabled: ToggleState,
    inline_notice: Option<&CompactString>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickPopupActions,
) -> impl IntoElement {
    let settings = &snapshot.control_center.settings;
    let close_x = Rc::clone(&actions.on_close);
    let back_done = Rc::clone(&actions.on_open_overlay);
    let apply_uri = Rc::clone(&actions.on_apply_proxy_uri);
    let toggle_ipv6 = Rc::clone(&actions.on_toggle_ipv6);
    let (title, ipv6_label, helper_text, close_label, apply_label) = match locale {
        Locale::Ru => (
            "Настройки прокси",
            "Подключаться через IPv6",
            "Прокси-серверы могут помочь подключиться к Telegram, если в вашем регионе соединение ограничено.",
            "Закрыть",
            "Применить",
        ),
        _ => (
            "Proxy settings",
            "Try connecting through IPv6",
            "Proxy servers may be helpful in accessing Telegram if there is no connection in a specific region.",
            "Close",
            "Apply",
        ),
    };

    let card = div()
        .flex()
        .flex_col()
        .w(px(theme.scaled(400.0).clamp(320.0, 600.0)))
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(super::quick_settings_sections::settings_card_border(theme))
        .rounded(theme.scaled_px(14.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .overflow_hidden()
        .child(render_proxy_header(title, theme, close_x))
        .child(render_connection_status_subline(
            snapshot,
            locale,
            theme,
            &actions.on_command,
        ))
        .child(div().py(px(2.0)).child(checkbox_control(
            "proxy-modal-ipv6",
            ipv6_label,
            ipv6_enabled,
            theme,
            move |_, window, cx| toggle_ipv6(window, cx),
        )))
        .child(render_proxy_mode_radios(
            &settings.proxy,
            locale,
            theme,
            &actions.on_command,
        ))
        .child(render_proxy_helper_band(helper_text, theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .px(px(22.0))
                .py(px(12.0))
                .child(render_ws_transport_strip(
                    settings.ws_transport_mode,
                    locale,
                    theme,
                    &actions.on_command,
                ))
                .child(render_proxy_uri_editor(
                    proxy_uri_input,
                    inline_notice,
                    theme,
                )),
        )
        .child(render_proxy_footer_bar(
            close_label,
            apply_label,
            theme,
            back_done,
            apply_uri,
        ));

    animated_modal_backdrop("proxy-modal-backdrop", card, theme, &actions.on_close)
}

fn render_proxy_header(
    title: &'static str,
    theme: &LuxuryTheme,
    close_x: crate::callbacks::UiVoidCallback,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(22.0))
        .pt(px(16.0))
        .pb(px(8.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(16.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(modal_close_icon_button("proxy-modal-close", theme, close_x))
}

fn render_proxy_helper_band(helper_text: &'static str, theme: &LuxuryTheme) -> Div {
    div()
        .w_full()
        .px(px(22.0))
        .py(px(10.0))
        .bg(theme.window_bg)
        .border_y_1()
        .border_color(theme.border_subtle)
        .text_color(theme.text_muted)
        .text_size(px(12.0))
        .child(helper_text)
}

fn render_proxy_footer_bar(
    close_label: &'static str,
    apply_label: &'static str,
    theme: &LuxuryTheme,
    back_done: crate::callbacks::UiValueCallback<ActiveOverlay>,
    apply_uri: crate::callbacks::UiVoidCallback,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(10.0))
        .child(flat_text_btn(
            "proxy-modal-done",
            close_label,
            theme.active_text,
            theme.row_hover,
            move |_, window, cx| back_done(ActiveOverlay::QuickSettings, window, cx),
        ))
        .child(flat_text_btn(
            "proxy-modal-apply-uri",
            apply_label,
            theme.active_text,
            theme.row_hover,
            move |_, window, cx| apply_uri(window, cx),
        ))
}

fn render_proxy_uri_editor(
    proxy_uri_input: &Entity<LuxuryTextInput>,
    inline_notice: Option<&CompactString>,
    theme: &LuxuryTheme,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.0))
                .child("SOCKS5 / HTTP / VMess / VLESS URI"),
        )
        .child(proxy_uri_input.clone())
        .when_some(inline_notice, |el, msg| {
            el.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_color(theme.danger)
                    .text_size(px(11.5))
                    .child(msg.to_string()),
            )
        })
}

fn render_connection_status_subline(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let status_text = match &snapshot.connection {
        ConnectionPhase::Connected {
            via_websocket,
            dc_id,
            rtt_ms,
        } => {
            let mode = if *via_websocket { "WebSocket" } else { "TCP" };
            SharedString::from(format!("{mode} · DC{} · {rtt_ms}ms", dc_id.get()))
        }
        ConnectionPhase::Connecting => {
            SharedString::from(lookup(locale, LangKey::TitlebarConnecting))
        }
        ConnectionPhase::Waiting { retry_in_secs } => {
            SharedString::from(format!("Retry in {retry_in_secs}s"))
        }
        _ => SharedString::from("TCP · Idle"),
    };
    let ping_emit = Rc::clone(on_command);
    let current_ws = snapshot.control_center.settings.ws_transport_mode;
    let test_label = match locale {
        Locale::Ru => "Проверить",
        _ => "Test",
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(22.0))
        .pb(px(6.0))
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.0))
                .child(status_text),
        )
        .child(
            flat_text_btn(
                "proxy-modal-test-btn",
                test_label,
                theme.active_text,
                theme.row_hover,
                move |_, _, _| ping_emit(CoreCommand::SetWsTransportMode(current_ws)),
            )
            .px(px(8.0))
            .py(px(3.0))
            .text_size(px(12.5)),
        )
}

fn render_proxy_mode_radios(
    proxy: &ProxyConfig,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let (off_lbl, sys_lbl, custom_lbl) = match locale {
        Locale::Ru => (
            "Отключить прокси",
            "Системные настройки прокси",
            "Использовать свой прокси",
        ),
        _ => (
            "Disable proxy",
            "Use system proxy settings",
            "Use custom proxy",
        ),
    };
    let options = [
        (
            "proxy-mode-disabled",
            off_lbl,
            matches!(proxy, ProxyConfig::Disabled),
            Some(ProxyConfig::Disabled),
        ),
        (
            "proxy-mode-system",
            sys_lbl,
            matches!(proxy, ProxyConfig::System),
            Some(ProxyConfig::System),
        ),
        (
            "proxy-mode-custom",
            custom_lbl,
            proxy.is_explicit_proxy(),
            None,
        ),
    ];

    let mut col = div().flex().flex_col().pb(px(6.0));
    for (id, label, active, cmd_proxy) in options {
        let emit = Rc::clone(on_command);
        let hover_bg = theme.row_hover;
        let state = if active {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        col = col.child(
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(14.0))
                .w_full()
                .px(px(22.0))
                .py(px(8.0))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, _| {
                    if let Some(next) = &cmd_proxy {
                        emit(CoreCommand::SetProxy(next.clone()));
                    }
                })
                .child(radio_circle(state, theme))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.5))
                        .child(label),
                ),
        );
    }
    col
}

fn render_ws_transport_strip(
    active: WsTransportMode,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let modes = [
        (WsTransportMode::Off, lookup(locale, LangKey::WebSocketOff)),
        (
            WsTransportMode::Auto,
            lookup(locale, LangKey::WebSocketAuto),
        ),
        (
            WsTransportMode::Always,
            lookup(locale, LangKey::WebSocketAlways),
        ),
    ];
    let mut row = div().flex().items_center().gap(px(12.0));
    for (ix, (mode, label)) in modes.into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        let is_selected = active == mode;
        let fg = if is_selected {
            theme.active_text
        } else {
            theme.text_muted
        };
        let hover_bg = theme.row_hover;
        row = row.child(
            flat_text_btn(
                ("proxy-ws-mode", ix),
                label,
                fg,
                hover_bg,
                move |_, _, _| emit(CoreCommand::SetWsTransportMode(mode)),
            )
            .px(px(6.0))
            .py(px(4.0))
            .text_size(px(12.5)),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::WebSocketTransport)),
        )
        .child(row)
}
