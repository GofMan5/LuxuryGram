//! Expandable account switcher accordion, navigation rows, and quick switches for
//! [`render_main_menu_drawer`](super::main_menu::render_main_menu_drawer).

use std::rc::Rc;

use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::features::DownloadStatus;
use luxurygram_domain::settings::{SpyToggles, ThemePreset, ToggleState};
use luxurygram_domain::{CoreCommand, PeerId, TopicId, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::main_menu::MainMenuActions;
use crate::components::widgets::{
    AvatarWatchRing, PeerStatusDot, SwitchLockHint, peer_avatar, pill_badge, switch_control,
};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::state::{ActiveOverlay, ControlCenterTab, InspectorTab};
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_accounts_accordion(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> Div {
    let hidden = &snapshot.control_center.settings.hidden_accounts;
    let mut col = div()
        .flex()
        .flex_col()
        .py(px(4.0))
        .bg(theme.rail_bg)
        .border_b_1()
        .border_color(theme.border_subtle);

    for (ix, acct) in snapshot.accounts.iter().enumerate() {
        if !snapshot.hidden_entries_revealed && hidden.contains(&acct.id) {
            continue;
        }
        let account_id = acct.id;
        let is_active = Some(account_id) == snapshot.active_account;
        let emit = Rc::clone(&actions.on_command);
        let close = Rc::clone(&actions.on_close);
        let hover_bg = theme.row_hover;

        col = col.child(
            div()
                .id(("drawer-acct-row", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(16.0))
                .py(px(7.0))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| {
                    emit(CoreCommand::SelectAccount {
                        account: account_id,
                    });
                    close(window, cx);
                })
                .child(peer_avatar(
                    acct.id.get(),
                    &acct.display_name,
                    None,
                    28.0,
                    PeerStatusDot::Offline,
                    AvatarWatchRing::Inactive,
                    theme,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text_primary)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(acct.display_name.to_string()),
                )
                .when(is_active, |el| {
                    el.child(render_ui_icon(
                        UiIconRef::new(common_icons::CHECK_SVG, "✓", 14.0),
                        theme.accent,
                    ))
                }),
        );
    }

    let add = Rc::clone(&actions.on_add_account);
    let close = Rc::clone(&actions.on_close);
    col.child(drawer_action_row(
        "drawer-add-account",
        UiIconRef::new(common_icons::PROFILE, "+", 17.0),
        lookup(locale, LangKey::AccountAdd),
        None,
        theme,
        move |window, cx| {
            add(window, cx);
            close(window, cx);
        },
    ))
}

pub(super) fn render_navigation_items(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> Div {
    let saved_peer = snapshot
        .active_account
        .and_then(|acct| PeerId::try_new(acct.get()).ok());
    let active_downloads = snapshot
        .downloads
        .items
        .iter()
        .filter(|d| {
            matches!(
                d.status,
                DownloadStatus::Downloading | DownloadStatus::Queued
            )
        })
        .count();
    let dl_badge =
        (active_downloads > 0).then(|| SharedString::from(format!("{active_downloads}")));

    let emit_saved = Rc::clone(&actions.on_command);
    let close_saved = Rc::clone(&actions.on_close);
    let open_profile = Rc::clone(&actions.on_open_inspector);
    let close_profile = Rc::clone(&actions.on_close);
    let open_contacts = Rc::clone(&actions.on_open_inspector);
    let close_contacts = Rc::clone(&actions.on_close);
    let open_dl = Rc::clone(&actions.on_open_overlay);
    let close_dl = Rc::clone(&actions.on_close);
    let open_watcher = Rc::clone(&actions.on_open_overlay);
    let close_watcher = Rc::clone(&actions.on_close);

    let list = div()
        .flex()
        .flex_col()
        .child(drawer_action_row(
            "drawer-nav-profile",
            UiIconRef::new(common_icons::PROFILE, "◉", 17.0),
            lookup(locale, LangKey::MenuMyProfile),
            None,
            theme,
            move |window, cx| {
                open_profile(InspectorTab::Profile, window, cx);
                close_profile(window, cx);
            },
        ))
        .when_some(saved_peer, |el, peer| {
            el.child(drawer_action_row(
                "drawer-nav-saved",
                UiIconRef::new(common_icons::ARCHIVE, "★", 17.0),
                lookup(locale, LangKey::MenuSavedMessages),
                None,
                theme,
                move |window, cx| {
                    emit_saved(CoreCommand::SelectChat {
                        peer,
                        topic: TopicId::NONE,
                    });
                    close_saved(window, cx);
                },
            ))
        })
        .child(drawer_action_row(
            "drawer-nav-contacts",
            UiIconRef::new(common_icons::SECTION_CHAT, "👤", 17.0),
            lookup(locale, LangKey::MenuContacts),
            None,
            theme,
            move |window, cx| {
                open_contacts(InspectorTab::Profile, window, cx);
                close_contacts(window, cx);
            },
        ))
        .child(drawer_action_row(
            "drawer-nav-downloads",
            UiIconRef::new(common_icons::DOWNLOAD, "↓", 17.0),
            lookup(locale, LangKey::DownloadsSection),
            dl_badge,
            theme,
            move |window, cx| {
                open_dl(ActiveOverlay::DownloadsModal, window, cx);
                close_dl(window, cx);
            },
        ))
        .child(drawer_action_row(
            "drawer-nav-watcher",
            UiIconRef::new(luxury_icons::EDITS_HISTORY, "🕒", 17.0),
            lookup(locale, LangKey::WatcherTitle),
            None,
            theme,
            move |window, cx| {
                open_watcher(ActiveOverlay::WatcherModal, window, cx);
                close_watcher(window, cx);
            },
        ));

    append_settings_nav_rows(list, locale, theme, actions)
}

fn append_settings_nav_rows(
    col: Div,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> Div {
    let open_vault = Rc::clone(&actions.on_open_overlay);
    let close_vault = Rc::clone(&actions.on_close);
    let open_settings = Rc::clone(&actions.on_open_overlay);
    let close_settings = Rc::clone(&actions.on_close);
    let open_lux = Rc::clone(&actions.on_open_overlay);
    let close_lux = Rc::clone(&actions.on_close);

    col.child(drawer_action_row(
        "drawer-nav-vault",
        UiIconRef::new(common_icons::LOCK, "🔒", 17.0),
        "Hidden Vault",
        Some(SharedString::from("Ctrl+H")),
        theme,
        move |window, cx| {
            open_vault(ActiveOverlay::HiddenVault, window, cx);
            close_vault(window, cx);
        },
    ))
    .child(drawer_action_row(
        "drawer-nav-settings",
        UiIconRef::new(common_icons::SECTION_SETTINGS, "⚙", 17.0),
        lookup(locale, LangKey::MenuSettings),
        None,
        theme,
        move |window, cx| {
            open_settings(ActiveOverlay::QuickSettings, window, cx);
            close_settings(window, cx);
        },
    ))
    .child(drawer_action_row(
        "drawer-nav-luxury",
        UiIconRef::new(luxury_icons::GHOST_GLOBAL, "◈", 17.0),
        lookup(locale, LangKey::ControlCenterTitle),
        None,
        theme,
        move |window, cx| {
            open_lux(
                ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode),
                window,
                cx,
            );
            close_lux(window, cx);
        },
    ))
}

pub(super) fn render_quick_toggles(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let ghost_state = if snapshot
        .control_center
        .effective_ghost
        .any_packet_suppressed()
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let streamer_state = if settings.spy.contains(SpyToggles::STREAMER_MODE) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let night_state = if settings.theme_preset == ThemePreset::Daylight {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };
    let next_theme = if night_state.is_enabled() {
        ThemePreset::Daylight
    } else {
        ThemePreset::ClassicDark
    };

    let on_ghost = Rc::clone(&actions.on_toggle_ghost);
    let on_streamer = Rc::clone(&actions.on_toggle_streamer);
    let on_night = Rc::clone(&actions.on_command);

    div()
        .flex()
        .flex_col()
        .px(px(6.0))
        .child(switch_control(
            "drawer-toggle-ghost",
            lookup(locale, LangKey::GhostModeToggle),
            None,
            ghost_state,
            SwitchLockHint::Unlocked,
            theme,
            move |_, window, cx| on_ghost(window, cx),
        ))
        .child(switch_control(
            "drawer-toggle-streamer",
            lookup(locale, LangKey::StreamerModeToggle),
            None,
            streamer_state,
            SwitchLockHint::Unlocked,
            theme,
            move |_, window, cx| on_streamer(window, cx),
        ))
        .child(switch_control(
            "drawer-toggle-night",
            lookup(locale, LangKey::MenuNightMode),
            None,
            night_state,
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| on_night(CoreCommand::SetThemePreset(next_theme)),
        ))
}

fn drawer_action_row(
    id: impl Into<ElementId>,
    icon: UiIconRef,
    label: impl Into<SharedString>,
    badge: Option<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(14.0))
        .px(px(16.0))
        .py(px(9.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(render_ui_icon(icon, theme.text_secondary))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.text_primary)
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .child(label.into()),
        )
        .when_some(badge, |el, txt| {
            el.child(pill_badge(txt, with_alpha(theme.accent, 0.2), theme.accent))
        })
}
