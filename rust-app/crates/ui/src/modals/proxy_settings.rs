//! `390px` Proxy & Connection Type setup modal accessible pre-auth and from Quick Settings.

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, Entity, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{ProxyConfig, ToggleState, WsTransportMode};
use luxurygram_domain::{ConnectionPhase, CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::animated_modal_backdrop;
use super::quick_settings_popups::{QuickPopupActions, popup_header, radio_circle};
use crate::callbacks::{CommandCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{
    ButtonVariant, SwitchLockHint, action_pill, glass_card, pill_badge, switch_control,
};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

/// Renders the `390px` Proxy & Connection Type setup modal accessible pre-auth and in-app.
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
    let toggle_ipv6 = Rc::clone(&actions.on_toggle_ipv6);
    let (title, ipv6_label, close_label, apply_label) = match locale {
        Locale::Ru => (
            "Настройки прокси",
            "Подключаться через IPv6",
            "Закрыть",
            "Применить URI",
        ),
        _ => (
            "Proxy Settings",
            "Try connecting through IPv6",
            "Close",
            "Apply URI",
        ),
    };

    let card = glass_card(theme)
        .w(px(390.0))
        .bg(theme.sidebar_bg)
        .overflow_hidden()
        .child(popup_header("proxy-modal-close", title, theme, close_x))
        .child(
            div()
                .flex()
                .flex_col()
                .p(px(14.0))
                .gap(px(10.0))
                .child(render_connection_status_bar(
                    snapshot,
                    locale,
                    theme,
                    &actions.on_command,
                ))
                .child(render_proxy_mode_radios(
                    &settings.proxy,
                    locale,
                    theme,
                    &actions.on_command,
                ))
                .child(render_proxy_uri_editor(
                    proxy_uri_input,
                    inline_notice,
                    apply_label,
                    theme,
                    &actions.on_apply_proxy_uri,
                ))
                .child(render_ws_transport_strip(
                    settings.ws_transport_mode,
                    locale,
                    theme,
                    &actions.on_command,
                ))
                .child(switch_control(
                    "proxy-modal-ipv6",
                    ipv6_label,
                    None,
                    ipv6_enabled,
                    SwitchLockHint::Unlocked,
                    theme,
                    move |_, window, cx| toggle_ipv6(window, cx),
                )),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .px(px(14.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .child(action_pill(
                    "proxy-modal-done",
                    close_label,
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| back_done(ActiveOverlay::QuickSettings, window, cx),
                )),
        );

    animated_modal_backdrop("proxy-modal-backdrop", card, theme, &actions.on_close)
}

fn render_proxy_uri_editor(
    proxy_uri_input: &Entity<LuxuryTextInput>,
    inline_notice: Option<&CompactString>,
    apply_label: &'static str,
    theme: &LuxuryTheme,
    on_apply_uri: &UiVoidCallback,
) -> Div {
    let apply_uri = Rc::clone(on_apply_uri);
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(11.5))
                .child("SOCKS5 / HTTP / VMess / VLESS URI:"),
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
        .child(action_pill(
            "proxy-modal-apply-uri",
            apply_label,
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| apply_uri(window, cx),
        ))
}

fn render_connection_status_bar(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let (status_text, badge_color) = match &snapshot.connection {
        ConnectionPhase::Connected {
            via_websocket,
            dc_id,
            rtt_ms,
        } => {
            let mode = if *via_websocket { "WebSocket" } else { "TCP" };
            (
                SharedString::from(format!("{mode} · DC{} · {rtt_ms}ms", dc_id.get())),
                theme.success,
            )
        }
        ConnectionPhase::Connecting => (
            SharedString::from(lookup(locale, LangKey::TitlebarConnecting)),
            theme.warning,
        ),
        ConnectionPhase::Waiting { retry_in_secs } => (
            SharedString::from(format!("Retry in {retry_in_secs}s")),
            theme.danger,
        ),
        _ => (SharedString::from("Offline"), theme.text_muted),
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
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(theme.surface_card)
        .child(pill_badge(
            status_text,
            with_alpha(badge_color, 0.16),
            badge_color,
        ))
        .child(action_pill(
            "proxy-modal-test-btn",
            test_label,
            ButtonVariant::Ghost,
            theme,
            move |_, _, _| ping_emit(CoreCommand::SetWsTransportMode(current_ws)),
        ))
}

fn render_proxy_mode_radios(
    proxy: &ProxyConfig,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let (off_lbl, sys_lbl, custom_lbl) = match locale {
        Locale::Ru => ("Отключить прокси", "Системный прокси", "Свой прокси"),
        _ => ("Disable proxy", "Use system proxy", "Use custom proxy"),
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

    let mut col = div().flex().flex_col().gap(px(4.0));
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
                .justify_between()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, _| {
                    if let Some(next) = &cmd_proxy {
                        emit(CoreCommand::SetProxy(next.clone()));
                    }
                })
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.0))
                        .child(label),
                )
                .child(radio_circle(state, theme)),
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
    let mut row = div().flex().items_center().gap(px(6.0));
    for (ix, (mode, label)) in modes.into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        row = row.child(action_pill(
            ("proxy-ws-mode", ix),
            label,
            if active == mode {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, _, _| emit(CoreCommand::SetWsTransportMode(mode)),
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::WebSocketTransport)),
        )
        .child(row)
}
