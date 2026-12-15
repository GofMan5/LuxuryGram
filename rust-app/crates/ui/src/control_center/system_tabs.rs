//! Control Center Network (`WebSocket` / `ProxyConfig` / `VMess` / `VLESS` / Speed Boost)
//! and Storage/Updates (`Settings Backup JSON` / `Downloads` / Account network power) tabs.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, ParentElement, SharedString, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::models::AccountNetworkPower;
use luxurygram_domain::settings::{
    GeneralToggles, LuxurySettings, ProxyConfig, ToggleState, WsTransportMode,
};
use luxurygram_domain::{CoreCommand, UiSnapshot, is_unsafe_external_url};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::{ControlCenterActions, ControlCenterInputs, SwitchValue};
use crate::callbacks::CommandCallback;
use crate::components::widgets::{
    ButtonVariant, SwitchLockHint, action_pill, glass_card, pill_badge, switch_control,
};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_network_tab(
    snapshot: &UiSnapshot,
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let ws_modes = [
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

    let mut ws_row = div().flex().items_center().gap(px(8.0));
    for (ix, (mode, label)) in ws_modes.into_iter().enumerate() {
        let emit = Rc::clone(&actions.on_command);
        ws_row = ws_row.child(action_pill(
            ("cc-ws-mode", ix),
            label,
            if settings.ws_transport_mode == mode {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, _, _| emit(CoreCommand::SetWsTransportMode(mode)),
        ));
    }

    let proxy_label = match &settings.proxy {
        ProxyConfig::Disabled => "Proxy: Direct".to_owned(),
        ProxyConfig::System => "Proxy: System".to_owned(),
        ProxyConfig::Socks5 { host, port, .. } => format!("SOCKS5 {host}:{port}"),
        ProxyConfig::Http { host, port, .. } => format!("HTTP {host}:{port}"),
        ProxyConfig::Mtproto { host, port, .. } => format!("MTProto {host}:{port}"),
        ProxyConfig::Vmess { host, port, .. } => format!("VMess {host}:{port}"),
        ProxyConfig::Vless { host, port, .. } => format!("VLESS {host}:{port}"),
        _ => "Proxy: Custom".to_owned(),
    };

    wrap_network_card(
        ws_row,
        proxy_label,
        inputs,
        settings,
        locale,
        theme,
        &actions.on_command,
        &actions.on_apply_proxy_uri,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "network card combines websocket mode, proxy URI input, and speed toggle cleanly"
)]
fn wrap_network_card(
    ws_row: Div,
    proxy_summary: String,
    inputs: &ControlCenterInputs<'_>,
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
    on_apply_proxy: &crate::callbacks::UiVoidCallback,
) -> Div {
    let next_settings = settings.clone();
    let emit_boost = Rc::clone(on_command);
    let emit_proxy = Rc::clone(on_command);
    let apply_uri = Rc::clone(on_apply_proxy);
    let next_proxy = if matches!(settings.proxy, ProxyConfig::Disabled) {
        ProxyConfig::System
    } else {
        ProxyConfig::Disabled
    };

    glass_card(theme)
        .p(px(14.0))
        .gap(px(12.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::WebSocketTransport)),
        )
        .child(ws_row)
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(11.5))
                .child(lookup(locale, LangKey::WebSocketDescription)),
        )
        .child(action_pill(
            "cc-cycle-proxy-btn",
            proxy_summary,
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| emit_proxy(CoreCommand::SetProxy(next_proxy.clone())),
        ))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(11.5))
                .child(
                    "Proxy URI (`vmess://`, `vless://`, `socks5://host:port`, `http://host:port`):",
                ),
        )
        .child(inputs.proxy_uri.clone())
        .child(action_pill(
            "cc-apply-proxy-uri",
            "Apply Proxy URI",
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| apply_uri(window, cx),
        ))
        .child(switch_control(
            "cc-speed-boost",
            lookup(locale, LangKey::NetworkSpeedBoost),
            Some(SharedString::from(lookup(
                locale,
                LangKey::NetworkSpeedBoostDescription,
            ))),
            ToggleState::from(SwitchValue::from(
                settings
                    .general
                    .contains(GeneralToggles::NETWORK_SPEED_BOOST),
            )),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let mut updated = next_settings.clone();
                updated.general.toggle(GeneralToggles::NETWORK_SPEED_BOOST);
                emit_boost(CoreCommand::UpdateSettings(updated));
            },
        ))
}

pub(super) fn render_storage_updates_tab(
    snapshot: &UiSnapshot,
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let emit_strip = Rc::clone(&actions.on_command);
    let strip_settings = settings.clone();
    let emit_backup_auto = Rc::clone(&actions.on_command);
    let backup_settings = settings.clone();
    let safe_url_badge = if is_unsafe_external_url("https://github.com/GofMan5/LuxuryGram/releases")
    {
        "Blocked URL"
    } else {
        "Verified HTTPS Release Feed"
    };

    let mut card = glass_card(theme)
        .p(px(14.0))
        .gap(px(12.0))
        .child(switch_control(
            "cc-strip-tracking",
            lookup(locale, LangKey::StripLinkTracking),
            None,
            ToggleState::from(SwitchValue::from(
                settings
                    .general
                    .contains(GeneralToggles::STRIP_TRACKING_LINKS),
            )),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let mut updated = strip_settings.clone();
                updated.general.toggle(GeneralToggles::STRIP_TRACKING_LINKS);
                emit_strip(CoreCommand::UpdateSettings(updated));
            },
        ))
        .child(switch_control(
            "cc-auto-backup-saved",
            "Auto-Backup Settings to Saved Messages",
            None,
            ToggleState::from(SwitchValue::from(
                settings
                    .general
                    .contains(GeneralToggles::AUTO_BACKUP_SETTINGS_TO_SAVED),
            )),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let mut updated = backup_settings.clone();
                updated
                    .general
                    .toggle(GeneralToggles::AUTO_BACKUP_SETTINGS_TO_SAVED);
                emit_backup_auto(CoreCommand::UpdateSettings(updated));
            },
        ));
    card = append_backup_and_downloads_rows(card, snapshot, inputs, theme, actions);

    card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_color(theme.text_primary)
                    .text_size(px(13.0))
                    .child(lookup(locale, LangKey::LinksGitHubReleases)),
            )
            .child(pill_badge(
                safe_url_badge,
                with_alpha(theme.success, 0.16),
                theme.success,
            )),
    )
    .child(build_account_power_card(
        snapshot,
        theme,
        &actions.on_command,
    ))
}

fn append_backup_and_downloads_rows(
    card: Div,
    snapshot: &UiSnapshot,
    inputs: &ControlCenterInputs<'_>,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let emit_export = Rc::clone(&actions.on_command);
    let on_import = Rc::clone(&actions.on_import_settings);
    let on_downloads = Rc::clone(&actions.on_open_overlay);

    card.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .flex_wrap()
            .child(action_pill(
                "cc-open-downloads",
                format!("Downloads ({})", snapshot.downloads.items.len()),
                ButtonVariant::Secondary,
                theme,
                move |_, window, cx| on_downloads(ActiveOverlay::DownloadsModal, window, cx),
            ))
            .child(action_pill(
                "cc-export-backup-json",
                "Export Backup JSON",
                ButtonVariant::Primary,
                theme,
                move |_, _, _| emit_export(CoreCommand::ExportSettingsBackup { path: None }),
            )),
    )
    .when_some(inputs.exported_backup_json, |el, json| {
        let preview: String = json.chars().take(120).collect();
        el.child(pill_badge(
            SharedString::from(format!("Exported {} B: {preview}…", json.len())),
            theme.accent_subtle,
            theme.accent,
        ))
    })
    .child(inputs.settings_import.clone())
    .child(action_pill(
        "cc-import-backup-json",
        "Import Backup JSON",
        ButtonVariant::Secondary,
        theme,
        move |_, window, cx| on_import(window, cx),
    ))
}

fn build_account_power_card(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let mut acct_card = glass_card(theme).p(px(12.0)).gap(px(8.0));
    for (ix, acct) in snapshot.accounts.iter().enumerate() {
        let is_off = acct.network_power == AccountNetworkPower::PoweredOff;
        let emit_acct = Rc::clone(on_command);
        let account = acct.id;
        acct_card = acct_card.child(switch_control(
            ("cc-acct-power", ix),
            acct.display_name.to_string(),
            Some(SharedString::from(format!("DC{}", acct.home_dc.get()))),
            ToggleState::from(SwitchValue::from(!is_off)),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let state = if is_off {
                    ToggleState::Enabled
                } else {
                    ToggleState::Disabled
                };
                emit_acct(CoreCommand::SetAccountNetworkPower { account, state });
            },
        ));
    }
    acct_card
}
