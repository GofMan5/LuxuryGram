//! Additional Control Center tabs: `FunStat`, `Hotkeys`, and `About`.

use std::rc::Rc;

use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, px};
use luxurygram_domain::features::{HotkeyAction, HotkeyBinding};
use luxurygram_domain::{CoreCommand, PeerId, UiSnapshot};

use super::ControlCenterActions;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::icons::app_icon_emblem;
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_funstat_tab(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let target_peer = snapshot
        .active_chat
        .or_else(|| snapshot.dialogs.first().map(|d| d.peer))
        .or_else(|| PeerId::try_new(1).ok());
    let funstat = &snapshot.funstat;
    let on_open = Rc::clone(&actions.on_open_overlay);
    let on_fetch = Rc::clone(&actions.on_command);

    let mut card = glass_card(theme)
        .p(px(14.0))
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("FunStat Analytics (329f27d12a)"),
                )
                .child(pill_badge(
                    if funstat.loading { "Loading" } else { "Ready" },
                    with_alpha(theme.gold_badge, 0.2),
                    theme.gold_badge,
                )),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(if funstat.reputation_label.is_empty() {
                    "Inspect message activity, group memberships, stickers, and username history."
                        .to_owned()
                } else {
                    format!("Reputation: {}", funstat.reputation_label)
                }),
        );

    if let Some(peer) = target_peer {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(action_pill(
                    "cc-funstat-fetch",
                    "Refresh Active Peer",
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| on_fetch(CoreCommand::FetchFunStat { peer }),
                ))
                .child(action_pill(
                    "cc-funstat-modal",
                    "Open FunStat Modal (620px)",
                    ButtonVariant::Primary,
                    theme,
                    move |_, window, cx| on_open(ActiveOverlay::FunStatModal(peer), window, cx),
                )),
        );
    }

    if !funstat.summary_chips.is_empty() {
        let mut chips = div().flex().items_center().gap(px(6.0)).flex_wrap();
        for chip in funstat.summary_chips.iter() {
            chips = chips.child(pill_badge(
                chip.to_string(),
                theme.surface_elevated,
                theme.text_primary,
            ));
        }
        card = card.child(chips);
    }

    card
}

pub(super) fn render_hotkeys_tab(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let list_card = render_hotkeys_list_card(settings, theme, actions);
    let open_vault = Rc::clone(&actions.on_open_overlay);
    let vault_card = glass_card(theme).p(px(14.0)).gap(px(8.0)).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_color(theme.text_primary)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!(
                        "Hidden Vault ({} chats · {} accounts)",
                        settings.hidden_chats.len(),
                        settings.hidden_accounts.len()
                    )),
            )
            .child(action_pill(
                "cc-open-hidden-vault",
                "Manage Hidden Vault",
                ButtonVariant::Primary,
                theme,
                move |_, window, cx| open_vault(ActiveOverlay::HiddenVault, window, cx),
            )),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(list_card)
        .child(vault_card)
}

fn render_hotkeys_list_card(
    settings: &luxurygram_domain::settings::LuxurySettings,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let defaults = [
        (HotkeyAction::ToggleGhostMode, "Toggle Ghost Mode", "ctrl+g"),
        (
            HotkeyAction::ToggleStreamerMode,
            "Toggle Streamer Mode",
            "ctrl+shift+s",
        ),
        (
            HotkeyAction::ToggleHiddenChats,
            "Reveal Hidden Chats & Vault",
            "ctrl+h",
        ),
        (
            HotkeyAction::OpenCommandPalette,
            "Open Command Palette",
            "ctrl+k",
        ),
        (
            HotkeyAction::ToggleInspector,
            "Toggle Inspector Drawer",
            "ctrl+i",
        ),
        (
            HotkeyAction::ToggleTelemetryHud,
            "Toggle Telemetry HUD",
            "ctrl+shift+p",
        ),
        (
            HotkeyAction::ToggleMediaPlayer,
            "Play / Pause Audio Player",
            "space",
        ),
    ];

    let mut list_card = glass_card(theme).p(px(14.0)).gap(px(8.0)).child(
        div()
            .text_color(theme.text_primary)
            .text_size(px(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child("Global Shortcuts"),
    );

    for (ix, (action, title, default_chord)) in defaults.into_iter().enumerate() {
        let bound = settings
            .hotkeys
            .iter()
            .find(|b| b.action == action)
            .map_or(default_chord, |b| b.chord.as_str());
        let next_settings = settings.clone();
        let emit = Rc::clone(&actions.on_command);

        list_card = list_card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .p(px(8.0))
                .rounded(px(theme.menu_radius))
                .bg(theme.surface_elevated)
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.5))
                        .child(title),
                )
                .child(action_pill(
                    ("cc-hotkey-bind", ix),
                    SharedString::from(bound.to_owned()),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| {
                        let mut updated = next_settings.clone();
                        updated.hotkeys.retain(|b| b.action != action);
                        updated.hotkeys.push(HotkeyBinding {
                            action,
                            chord: compact_str::CompactString::from(default_chord),
                        });
                        emit(CoreCommand::UpdateSettings(updated));
                    },
                )),
        );
    }
    list_card
}

pub(super) fn render_about_tab(snapshot: &UiSnapshot, theme: &LuxuryTheme) -> Div {
    let settings = &snapshot.control_center.settings;
    glass_card(theme)
        .p(px(18.0))
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(app_icon_emblem(settings.app_icon, 52.0, theme))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(17.0))
                                .font_weight(FontWeight::BOLD)
                                .child("LuxuryGram Desktop"),
                        )
                        .child(
                            div()
                                .text_color(theme.gold_badge)
                                .text_size(px(12.5))
                                .child(format!(
                                    "v{} · Pure-Rust GPUI Client",
                                    luxurygram_domain::LUXURY_PRODUCT_VERSION
                                )),
                        ),
                ),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(
                    "Built for speed and privacy with 100% safe Rust, Anti-Recall history, \
                     Ghost Mode packet control, FunStat analytics, and Streamer capture shield.",
                ),
        )
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(11.0))
                .child("Source lineage: LuxuryGram · AyuGram · telegramdesktop/tdesktop (GPLv3)."),
        )
}
