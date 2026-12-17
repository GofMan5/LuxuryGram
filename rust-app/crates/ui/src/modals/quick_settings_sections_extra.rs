//! Modern rounded-`14px` `Network`, `Privacy`, and `Data & About` sections for the Settings hub.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_domain::settings::{LuxurySettings, ProxyConfig, SpyToggles, WsTransportMode};
use luxurygram_domain::{CoreCommand, LUXURY_PRODUCT_VERSION, ToggleState, UiSnapshot};
use luxurygram_l10n::Locale;

use super::quick_settings::QuickSettingsActions;
use super::quick_settings_scale::modern_switch_row;
use super::quick_settings_sections::{elevated_settings_card, settings_action_row, settings_card};
use crate::callbacks::{CommandCallback, UiValueCallback};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::state::{ActiveOverlay, ControlCenterTab};
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_network_section(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let (ws_title, proxy_title, proxy_action, auto_sub, always_sub, tcp_sub) = match locale {
        Locale::Ru => (
            "Транспорт MTProto",
            "Прокси-сервер",
            "Настроить прокси / VMess / VLESS…",
            "TCP + резервный WebSocket",
            "Принудительно через wss://",
            "Классический прямой TCP",
        ),
        _ => (
            "MTProto Transport",
            "Proxy Server",
            "Configure Proxy / VMess / VLESS…",
            "TCP with wss:// fallback",
            "Force wss:// tunnel",
            "Classic direct TCP",
        ),
    };

    let mut ws_row = div().flex().items_stretch().gap(px(8.0)).w_full().min_w_0();
    for (id, mode, title, sub) in [
        (
            "qs-ws-auto",
            WsTransportMode::Auto,
            "Auto TCP + wss://",
            auto_sub,
        ),
        (
            "qs-ws-always",
            WsTransportMode::Always,
            "Always wss://",
            always_sub,
        ),
        ("qs-ws-off", WsTransportMode::Off, "TCP Only", tcp_sub),
    ] {
        ws_row = ws_row.child(render_transport_card(
            id,
            mode,
            title,
            sub,
            if settings.ws_transport_mode == mode {
                ToggleState::Enabled
            } else {
                ToggleState::Disabled
            },
            theme,
            &actions.on_command,
        ));
    }

    let open_proxy = Rc::clone(&actions.on_open_overlay);
    let summary = connection_summary(settings, locale);
    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(settings_card(ws_title, theme).child(ws_row))
        .child(settings_card(proxy_title, theme).child(settings_action_row(
            "qs-row-connection",
            proxy_action,
            summary,
            theme,
            move |window, cx| open_proxy(ActiveOverlay::ProxySettings, window, cx),
        )))
}

fn render_transport_card(
    id: &'static str,
    mode: WsTransportMode,
    title: &'static str,
    sub: &'static str,
    active_state: ToggleState,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> gpui::Stateful<Div> {
    let active = active_state.is_enabled();
    let emit = Rc::clone(on_command);
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(if active {
            theme.accent
        } else {
            theme.border_subtle
        })
        .bg(if active {
            with_alpha(theme.accent, 0.14)
        } else {
            theme.surface_elevated
        })
        .hover(move |s| if active { s } else { s.bg(hover_bg) })
        .on_click(move |_, _, _| emit(CoreCommand::SetWsTransportMode(mode)))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(if active {
                    theme.accent
                } else {
                    theme.text_primary
                })
                .text_size(px(theme.scaled(12.5)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_muted)
                .text_size(px(theme.scaled(11.5)))
                .child(sub),
        )
}

pub(super) fn render_privacy_section(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let tools_title = match locale {
        Locale::Ru => "Инструменты LuxuryGram",
        _ => "LuxuryGram Tools",
    };
    let privacy_card = render_privacy_switches_card(snapshot, locale, theme, &actions.on_command);
    let tools_card =
        render_privacy_tools_card(tools_title, locale, theme, &actions.on_open_overlay);
    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(privacy_card)
        .child(tools_card)
}

fn render_privacy_switches_card(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let acct = snapshot.active_account;
    let flags = acct
        .map_or(settings.ghost.global, |id| settings.ghost.effective_for(id))
        .flags;
    let master_on = flags.any_packet_suppressed();

    let (card_privacy, ghost_label, ghost_sub, del_label, edit_label, stream_label) = match locale {
        Locale::Ru => (
            "Ghost Mode и Anti-Recall",
            "Мастер-режим Ghost Mode",
            "Скрывает чтение, онлайн и статус набора",
            "Сохранять удалённые сообщения",
            "Сохранять историю редактирований",
            "Streamer Mode (скрыть от OBS/записи)",
        ),
        _ => (
            "Ghost Mode & Anti-Recall",
            "Master Ghost Mode",
            "Suppresses read receipts, online, and typing",
            "Keep deleted messages (Anti-Recall)",
            "Save message edit history",
            "Streamer Mode (OBS / capture shield)",
        ),
    };

    let ghost_state = if master_on {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let del_state = if settings.spy.contains(SpyToggles::SAVE_DELETED_MESSAGES) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let edit_state = if settings.spy.contains(SpyToggles::SAVE_EDIT_HISTORY) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let stream_state = if settings.spy.contains(SpyToggles::STREAMER_MODE) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };

    let emit_ghost = Rc::clone(on_command);
    let emit_del = Rc::clone(on_command);
    let emit_edit = Rc::clone(on_command);
    let emit_stream = Rc::clone(on_command);
    let mut next_del = settings.clone();
    next_del.spy.toggle(SpyToggles::SAVE_DELETED_MESSAGES);
    let mut next_edit = settings.clone();
    next_edit.spy.toggle(SpyToggles::SAVE_EDIT_HISTORY);

    settings_card(card_privacy, theme)
        .child(modern_switch_row(
            "qs-priv-ghost",
            ghost_label,
            Some(SharedString::from(ghost_sub)),
            ghost_state,
            theme,
            move |_, _, _| {
                emit_ghost(CoreCommand::SetGhostMode {
                    account: acct,
                    flags: flags.apply_master_toggle(invert_toggle(ghost_state)),
                });
            },
        ))
        .child(modern_switch_row(
            "qs-priv-deleted",
            del_label,
            None,
            del_state,
            theme,
            move |_, _, _| emit_del(CoreCommand::UpdateSettings(next_del.clone())),
        ))
        .child(modern_switch_row(
            "qs-priv-edits",
            edit_label,
            None,
            edit_state,
            theme,
            move |_, _, _| emit_edit(CoreCommand::UpdateSettings(next_edit.clone())),
        ))
        .child(modern_switch_row(
            "qs-priv-streamer",
            stream_label,
            None,
            stream_state,
            theme,
            move |_, _, _| emit_stream(CoreCommand::SetStreamerMode(invert_toggle(stream_state))),
        ))
}

fn render_privacy_tools_card(
    title: &'static str,
    locale: Locale,
    theme: &LuxuryTheme,
    on_open_overlay: &UiValueCallback<ActiveOverlay>,
) -> Div {
    let mut card = settings_card(title, theme);
    let rows = match locale {
        Locale::Ru => [
            (
                "qs-tool-filters",
                "Regex-фильтры и Zalgo",
                ControlCenterTab::Filters,
            ),
            (
                "qs-tool-funstat",
                "FunStat аналитика",
                ControlCenterTab::FunStat,
            ),
            (
                "qs-tool-hotkeys",
                "Горячие клавиши и Скрытое хранилище",
                ControlCenterTab::Hotkeys,
            ),
        ],
        _ => [
            (
                "qs-tool-filters",
                "Regex Filters & Zalgo",
                ControlCenterTab::Filters,
            ),
            (
                "qs-tool-funstat",
                "FunStat Analytics",
                ControlCenterTab::FunStat,
            ),
            (
                "qs-tool-hotkeys",
                "Hotkeys & Hidden Vault",
                ControlCenterTab::Hotkeys,
            ),
        ],
    };
    for (id, label, tab) in rows {
        let open_cc = Rc::clone(on_open_overlay);
        card = card.child(settings_action_row(
            id,
            label,
            "→",
            theme,
            move |window, cx| {
                open_cc(ActiveOverlay::ControlCenter(tab), window, cx);
            },
        ));
    }
    card
}

pub(super) fn render_about_section(
    _settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(render_storage_card(locale, theme, &actions.on_open_overlay))
        .child(render_about_hero_card(
            locale,
            theme,
            &actions.on_check_updates,
        ))
}

fn render_storage_card(
    locale: Locale,
    theme: &LuxuryTheme,
    on_open_overlay: &UiValueCallback<ActiveOverlay>,
) -> Div {
    let (storage_title, storage_sub, backup_label) = match locale {
        Locale::Ru => (
            "Локальное хранилище (data4)",
            "Настройки: luxury_settings.json • settingss",
            "Экспорт / Импорт JSON и кэша  →",
        ),
        _ => (
            "Local Storage (data4)",
            "Settings: luxury_settings.json • settingss",
            "Export / Import JSON & Cache  →",
        ),
    };
    let open_storage = Rc::clone(on_open_overlay);
    let hover_link = with_alpha(theme.text_primary, 0.04);

    elevated_settings_card(theme).child(
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap(px(16.0))
            .w_full()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.0))
                    .flex_1()
                    .min_w(px(240.0))
                    .child(render_storage_cylinder_icon(theme.text_muted))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .min_w_0()
                            .child(
                                div()
                                    .text_color(theme.text_primary)
                                    .text_size(px(theme.scaled(14.5)))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(storage_title),
                            )
                            .child(
                                div()
                                    .text_color(theme.text_muted)
                                    .text_size(px(theme.scaled(12.5)))
                                    .child(storage_sub),
                            )
                            .child(
                                div()
                                    .id("qs-about-storage")
                                    .cursor_pointer()
                                    .pt(px(6.0))
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .ml(px(-6.0))
                                    .rounded(px(6.0))
                                    .hover(move |s| s.bg(hover_link))
                                    .text_color(theme.active_text)
                                    .text_size(px(theme.scaled(13.0)))
                                    .font_weight(FontWeight::MEDIUM)
                                    .on_click(move |_, window, cx| {
                                        open_storage(
                                            ActiveOverlay::ControlCenter(
                                                ControlCenterTab::StorageAndUpdates,
                                            ),
                                            window,
                                            cx,
                                        );
                                    })
                                    .child(backup_label),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(9.0))
                    .bg(with_alpha(theme.success, 0.14))
                    .border_1()
                    .border_color(with_alpha(theme.success, 0.28))
                    .text_color(theme.success)
                    .text_size(px(theme.scaled(12.0)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(render_ui_icon(
                        UiIconRef::new(common_icons::CHECK_SVG, "✓", 14.0),
                        theme.success,
                    ))
                    .child("tdata AES-256-IGE"),
            ),
    )
}

fn render_about_hero_card(
    locale: Locale,
    theme: &LuxuryTheme,
    on_check_updates: &crate::callbacks::UiVoidCallback,
) -> Div {
    let (about_title, check_updates_label, about_desc) = match locale {
        Locale::Ru => (
            "О программе",
            "Проверить обновления",
            "Чистый Rust + GPUI клиент с tdata (AES-256-IGE) хранилищем, Ghost Mode и Anti-Recall.",
        ),
        _ => (
            "About",
            "Check for updates",
            "100% Safe Rust + GPUI client with tdata (AES-256-IGE) sessions, Ghost Mode, and Anti-Recall.",
        ),
    };
    let updates_btn = render_check_updates_btn(check_updates_label, theme, on_check_updates);

    elevated_settings_card(theme)
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .w_full()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(theme.scaled(14.5)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(about_title),
                )
                .child(updates_btn),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(18.0))
                .w_full()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded_full()
                        .bg(gpui::rgba(0x36A3_E6FF))
                        .child(render_ui_icon(
                            UiIconRef::new(common_icons::INTRO_QR_PLANE, "✈", 32.0),
                            gpui::rgba(0xFFFF_FFFF),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(theme.scaled(16.0)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("LuxuryGram Desktop v{LUXURY_PRODUCT_VERSION} x64")),
                        )
                        .child(
                            div()
                                .text_color(theme.text_secondary)
                                .text_size(px(theme.scaled(13.0)))
                                .child("Rust + GPUI"),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .text_size(px(theme.scaled(13.0)))
                                .child(about_desc),
                        ),
                ),
        )
}

fn render_check_updates_btn(
    label: &'static str,
    theme: &LuxuryTheme,
    on_check_updates: &crate::callbacks::UiVoidCallback,
) -> gpui::Stateful<Div> {
    let check_updates = Rc::clone(on_check_updates);
    let hover_upd = with_alpha(theme.text_primary, 0.08);
    div()
        .id("qs-check-updates-btn")
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .px(px(14.0))
        .py(px(7.0))
        .rounded(px(10.0))
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(with_alpha(theme.text_primary, 0.10))
        .hover(move |s| s.bg(hover_upd))
        .text_color(theme.text_primary)
        .text_size(px(theme.scaled(12.5)))
        .font_weight(FontWeight::MEDIUM)
        .on_click(move |_, window, cx| check_updates(window, cx))
        .child(render_ui_icon(
            UiIconRef::new(luxury_icons::REPEAT, "↻", 16.0),
            theme.text_secondary,
        ))
        .child(label)
}

fn render_storage_cylinder_icon(stroke: gpui::Rgba) -> Div {
    let mut stack = div()
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.5))
        .w(px(34.0))
        .h(px(34.0))
        .pt(px(2.0));
    for _ in 0..3 {
        stack = stack.child(
            div()
                .w(px(26.0))
                .h(px(7.5))
                .rounded_full()
                .border_2()
                .border_color(stroke),
        );
    }
    stack
}

const fn invert_toggle(state: ToggleState) -> ToggleState {
    match state {
        ToggleState::Enabled => ToggleState::Disabled,
        ToggleState::Disabled => ToggleState::Enabled,
    }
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
