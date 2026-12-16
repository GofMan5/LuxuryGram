//! Profile tab renderer inside the right inspector drawer: `72px` circular avatar,
//! centered identity + online status, 3 sleek rounded icon action tiles, and detail rows.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, StatefulInteractiveElement as _,
    Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{GeneralToggles, SpyToggles};
use luxurygram_domain::{
    CoreCommand, DialogRowFlags, DialogRowSnapshot, PeerId, ToggleState, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::InspectorActions;
use crate::callbacks::UiValueCallback;
use crate::components::widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, action_pill, glass_card, peer_avatar, pill_badge,
};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modals::render_funstat_profile_card;
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_profile_tab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let card = render_profile_identity_card(snapshot, locale, theme, actions);
    let info = &snapshot.inspector;

    let open_fs = Rc::clone(&actions.on_open_overlay);
    let open_funstat_cb: UiValueCallback<PeerId> =
        Rc::new(move |peer, window, cx| open_fs(ActiveOverlay::FunStatModal(peer), window, cx));
    let funstat_card = render_funstat_profile_card(
        snapshot,
        ToggleState::Disabled,
        theme,
        &actions.on_command,
        &open_funstat_cb,
    );

    let open_watcher = Rc::clone(&actions.on_open_overlay);
    let stats_card = glass_card(theme)
        .p(px(12.0))
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(lookup(locale, LangKey::WatcherTitle)),
                )
                .child(pill_badge(
                    if snapshot
                        .control_center
                        .settings
                        .general
                        .contains(GeneralToggles::LOCAL_PREMIUM)
                    {
                        "Local Premium"
                    } else {
                        "Standard"
                    },
                    with_alpha(theme.gold_badge, 0.16),
                    theme.gold_badge,
                )),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(format!(
                    "Saved deleted: {} · Watcher sessions: {}",
                    info.deleted_history.len(),
                    info.online_sessions.len()
                )),
        )
        .child(action_pill(
            "inspector-open-watcher-modal",
            "Open Watcher Modal",
            ButtonVariant::Secondary,
            theme,
            move |_, window, cx| open_watcher(ActiveOverlay::WatcherModal, window, cx),
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(card)
        .when_some(funstat_card, ParentElement::child)
        .child(stats_card)
}

fn render_profile_identity_card(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let info = &snapshot.inspector;
    let peer_raw = info.peer.map_or(0, PeerId::get);
    let streamer_mode = snapshot
        .control_center
        .settings
        .spy
        .contains(SpyToggles::STREAMER_MODE);
    let dialog: Option<&DialogRowSnapshot> = snapshot
        .active_chat
        .and_then(|peer| snapshot.dialogs.iter().find(|d| d.peer == peer));
    let watched = dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::WATCHED));
    let is_online = dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::ONLINE));
    let privacy = if streamer_mode {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let watch_state = if watched {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let status_sub = resolve_inspector_status(dialog, privacy, locale);

    let watch_ring = if watched {
        AvatarWatchRing::Watched
    } else {
        AvatarWatchRing::Inactive
    };
    let status_dot = if is_online && !streamer_mode {
        PeerStatusDot::Online
    } else {
        PeerStatusDot::Offline
    };
    let display_title = if streamer_mode {
        "Hidden in Streamer Mode"
    } else {
        info.title.as_str()
    };
    let avatar_bytes = if streamer_mode {
        None
    } else {
        dialog.and_then(|d| d.avatar_bytes.as_deref())
    };
    let tiles = render_profile_action_tiles(info.peer, watch_state, locale, theme, actions);

    let mut card = glass_card(theme)
        .items_center()
        .p(px(14.0))
        .gap(px(10.0))
        .child(peer_avatar(
            peer_raw,
            display_title,
            avatar_bytes,
            72.0,
            status_dot,
            watch_ring,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .w_full()
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_color(theme.text_primary)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .child(display_title.to_owned()),
                )
                .child(
                    div()
                        .text_color(if is_online && !streamer_mode {
                            theme.accent_hover
                        } else {
                            theme.text_muted
                        })
                        .text_size(px(12.0))
                        .child(status_sub),
                ),
        )
        .child(tiles);

    if !streamer_mode {
        if let Some(pid) = info.formatted_peer_id.as_deref() {
            card = card.child(profile_detail_row("ID", pid, theme));
        }
        if let Some(uname) = info.username.as_deref() {
            card = card.child(profile_detail_row("Username", &format!("@{uname}"), theme));
        }
        if !info.bio.is_empty() {
            card = card.child(profile_detail_row("Bio", info.bio.as_str(), theme));
        }
    }
    card
}

fn resolve_inspector_status(
    dialog: Option<&DialogRowSnapshot>,
    streamer_hidden: ToggleState,
    locale: Locale,
) -> String {
    if streamer_hidden.is_enabled() {
        return match locale {
            Locale::Ru => "скрыт (Streamer Mode)".to_owned(),
            _ => "hidden (Streamer Mode)".to_owned(),
        };
    }
    if let Some(d) = dialog {
        if !d.status_label.trim().is_empty() {
            return d.status_label.to_string();
        }
        if d.flags.contains(DialogRowFlags::ONLINE) {
            return match locale {
                Locale::Ru => "в сети".to_owned(),
                _ => "online".to_owned(),
            };
        }
    }
    match locale {
        Locale::Ru => "был(а) недавно".to_owned(),
        _ => "last seen recently".to_owned(),
    }
}

fn render_profile_action_tiles(
    peer: Option<PeerId>,
    watch_state: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let watched = watch_state.is_enabled();
    let emit_watch = Rc::clone(&actions.on_command);
    let open_watcher = Rc::clone(&actions.on_open_overlay);
    let open_funstat = Rc::clone(&actions.on_open_overlay);
    let next_watch = if watched {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };
    let watch_label = match locale {
        Locale::Ru if watched => "Слежка вкл",
        Locale::Ru => "Следить",
        _ if watched => "Watching",
        _ => "Watch",
    };
    let watcher_label = lookup(locale, LangKey::WatcherTitle);

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .w_full()
        .child(profile_action_tile(
            "inspector-tile-watch",
            UiIconRef::new(common_icons::EYE, "👁", 18.0),
            watch_label,
            if watched {
                theme.accent_subtle
            } else {
                theme.surface_elevated
            },
            if watched {
                theme.accent_hover
            } else {
                theme.text_primary
            },
            theme,
            move |_, _| {
                if let Some(p) = peer {
                    emit_watch(CoreCommand::SetWatchChat {
                        peer: p,
                        state: next_watch,
                    });
                }
            },
        ))
        .child(profile_action_tile(
            "inspector-tile-watcher",
            UiIconRef::new(luxury_icons::EDITS_HISTORY, "🕒", 18.0),
            watcher_label,
            theme.surface_elevated,
            theme.text_primary,
            theme,
            move |window, cx| open_watcher(ActiveOverlay::WatcherModal, window, cx),
        ))
        .child(profile_action_tile(
            "inspector-tile-funstat",
            UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", 18.0),
            "FunStat",
            theme.surface_elevated,
            theme.text_primary,
            theme,
            move |window, cx| {
                if let Some(p) = peer {
                    open_funstat(ActiveOverlay::FunStatModal(p), window, cx);
                }
            },
        ))
}

fn profile_action_tile(
    id: &'static str,
    icon: UiIconRef,
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .h(px(56.0))
        .px(px(6.0))
        .rounded(px(10.0))
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(render_ui_icon(icon, fg))
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_color(fg)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .child(label.to_owned()),
        )
}

fn profile_detail_row(label: &str, value: &str, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w_full()
        .pt(px(6.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(11.0))
                .child(label.to_owned()),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(12.5))
                .child(value.to_owned()),
        )
}
