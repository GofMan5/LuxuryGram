//! Sub-tab views inside the right inspector drawer (`Profile`, `Deleted`, `Edits`, `Watcher`).

use std::rc::Rc;

use gpui::{
    Div, FontWeight, ParentElement, SharedString, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::models::{OnlineSession, WatcherEvent, WatcherEventKind};
use luxurygram_domain::settings::{GeneralToggles, SpyToggles};
use luxurygram_domain::{
    CoreCommand, DialogRowFlags, FullMsgId, MessageRowSnapshot, MsgFlags, PeerId, ToggleState,
    UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::InspectorActions;
use crate::callbacks::UiValueCallback;
use crate::components::widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, action_pill, glass_card, pill_badge,
    squircle_avatar,
};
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
    let watched = snapshot.active_chat.is_some_and(|peer| {
        snapshot
            .dialogs
            .iter()
            .find(|d| d.peer == peer)
            .is_some_and(|d| d.flags.contains(DialogRowFlags::WATCHED))
    });

    let emit = Rc::clone(&actions.on_command);
    let watch_btn = info.peer.map(|peer| {
        let next_state = if watched {
            ToggleState::Disabled
        } else {
            ToggleState::Enabled
        };
        let label = if watched {
            lookup(locale, LangKey::WatcherStopWatchingMedia)
        } else {
            lookup(locale, LangKey::WatcherWatchMedia)
        };
        action_pill(
            "inspector-toggle-watch",
            label,
            if watched {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, _, _| {
                emit(CoreCommand::SetWatchChat {
                    peer,
                    state: next_state,
                });
            },
        )
    });

    let watch_ring = if watched {
        AvatarWatchRing::Watched
    } else {
        AvatarWatchRing::Inactive
    };
    let display_title = if streamer_mode {
        "Hidden in Streamer Mode"
    } else {
        info.title.as_str()
    };
    let display_username = if streamer_mode {
        None
    } else {
        info.username.as_deref()
    };

    glass_card(theme)
        .p(px(14.0))
        .gap(px(10.0))
        .child(render_profile_header_row(
            peer_raw,
            display_title,
            display_username,
            watch_ring,
            theme,
        ))
        .when(info.formatted_peer_id.is_some() && !streamer_mode, |el| {
            let pid = info.formatted_peer_id.as_deref().unwrap_or("");
            el.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(pill_badge("ID", theme.surface_elevated, theme.text_muted))
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(12.0))
                            .child(pid.to_owned()),
                    ),
            )
        })
        .when(!info.bio.is_empty() && !streamer_mode, |el| {
            el.child(
                div()
                    .text_color(theme.text_secondary)
                    .text_size(px(12.5))
                    .child(info.bio.to_string()),
            )
        })
        .when_some(watch_btn, ParentElement::child)
}

fn render_profile_header_row(
    peer_raw: i64,
    display_title: &str,
    display_username: Option<&str>,
    watch_ring: AvatarWatchRing,
    theme: &LuxuryTheme,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(squircle_avatar(
            peer_raw,
            display_title,
            52.0,
            PeerStatusDot::Online,
            watch_ring,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .child(display_title.to_owned()),
                )
                .when_some(display_username, |el, uname| {
                    el.child(
                        div()
                            .text_color(theme.accent)
                            .text_size(px(12.5))
                            .child(format!("@{uname}")),
                    )
                }),
        )
}

pub(super) fn render_deleted_tab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
) -> Div {
    let deleted = &snapshot.inspector.deleted_history;
    if deleted.is_empty() {
        return glass_card(theme).p(px(18.0)).items_center().child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.5))
                .child(lookup(locale, LangKey::DeletedHistoryEmptyTitle)),
        );
    }

    let mark = snapshot.control_center.settings.deleted_mark.as_str();
    let mut list = div().flex().flex_col().gap(px(8.0));
    for msg in deleted.iter() {
        list = list.child(render_archived_msg_card(msg, mark, theme));
    }
    list
}

pub(super) fn render_edits_tab(
    snapshot: &UiSnapshot,
    inspected_msg: Option<FullMsgId>,
    locale: Locale,
    theme: &LuxuryTheme,
) -> Div {
    let edited_msgs: Vec<&MessageRowSnapshot> = snapshot
        .messages
        .iter()
        .filter(|m| {
            m.flags.contains(MsgFlags::EDITED)
                || m.revision_count > 0
                || Some(m.id) == inspected_msg
        })
        .collect();
    let edit_events: Vec<&WatcherEvent> = snapshot
        .inspector
        .watcher_events
        .iter()
        .filter(|ev| ev.kind == WatcherEventKind::MessageEdited)
        .collect();

    if edited_msgs.is_empty() && edit_events.is_empty() {
        return glass_card(theme).p(px(18.0)).items_center().child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.5))
                .child(lookup(locale, LangKey::EditsHistoryEmptyTitle)),
        );
    }

    let mut col = div().flex().flex_col().gap(px(8.0));
    for ev in edit_events {
        col = col.child(
            glass_card(theme)
                .p(px(10.0))
                .gap(px(4.0))
                .child(pill_badge(
                    SharedString::from(format!("Edit #{}", ev.sequence_id)),
                    with_alpha(theme.accent, 0.16),
                    theme.accent,
                ))
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.5))
                        .child(format!("Before: {}", ev.old_value)),
                )
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.0))
                        .child(format!("After: {}", ev.new_value)),
                ),
        );
    }

    for msg in edited_msgs {
        let rev_label = format!("{} · {} rev", msg.time_label, msg.revision_count.max(1));
        col = col.child(render_archived_msg_card(msg, &rev_label, theme));
    }

    col
}

pub(super) fn render_watcher_tab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
) -> Div {
    let sessions = &snapshot.inspector.online_sessions;
    let events = &snapshot.inspector.watcher_events;

    let mut col = div().flex().flex_col().gap(px(8.0)).child(
        div()
            .text_color(theme.text_muted)
            .text_size(px(11.0))
            .child(lookup(locale, LangKey::WatcherTrackingHint)),
    );

    if sessions.is_empty() && events.is_empty() {
        return col.child(
            glass_card(theme).p(px(16.0)).items_center().child(
                div()
                    .text_color(theme.text_muted)
                    .text_size(px(12.5))
                    .child(lookup(locale, LangKey::WatcherSessionsEmpty)),
            ),
        );
    }

    for session in sessions.iter().take(20) {
        col = col.child(render_online_session_card(session, locale, theme));
    }
    for event in events.iter().take(20) {
        col = col.child(render_watcher_event_card(event, theme));
    }
    col
}

fn render_online_session_card(session: &OnlineSession, locale: Locale, theme: &LuxuryTheme) -> Div {
    let status = match (session.end_unix, session.end_known) {
        (None, _) => SharedString::from(lookup(locale, LangKey::WatcherOnlineNow)),
        (Some(end_ts), false) => SharedString::from(format!(
            "{end_ts} ({})",
            lookup(locale, LangKey::WatcherEndUnobserved)
        )),
        (Some(end_ts), true) => {
            let dur = end_ts.saturating_sub(session.start_unix).max(0);
            SharedString::from(format!("{dur}s session"))
        }
    };
    let badge_color = if session.end_unix.is_none() {
        theme.success
    } else {
        theme.text_secondary
    };

    glass_card(theme).p(px(10.0)).gap(px(4.0)).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(pill_badge(
                status,
                with_alpha(badge_color, 0.16),
                badge_color,
            ))
            .child(
                div()
                    .text_color(theme.text_muted)
                    .text_size(px(11.0))
                    .child(if session.start_known {
                        format!("Start: {}", session.start_unix)
                    } else {
                        format!("Observed mid-session: {}", session.start_unix)
                    }),
            ),
    )
}

fn render_watcher_event_card(event: &WatcherEvent, theme: &LuxuryTheme) -> Div {
    let kind_tag = match event.kind {
        WatcherEventKind::GiftSent => "Gift Sent",
        WatcherEventKind::GiftReceived => "Gift Received",
        WatcherEventKind::NameChanged => "Name Changed",
        WatcherEventKind::UsernameChanged => "Username Changed",
        WatcherEventKind::PhotoUpdated => "Photo Updated",
        WatcherEventKind::ReactionsChanged => "Reactions",
        WatcherEventKind::MessageEdited => "Message Edited",
        _ => "Watcher Event",
    };

    glass_card(theme)
        .p(px(10.0))
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(pill_badge(kind_tag, theme.accent_subtle, theme.accent))
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.0))
                        .child(format!("t={}", event.timestamp_unix)),
                ),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(format!("{} -> {}", event.old_value, event.new_value)),
        )
}

fn render_archived_msg_card(msg: &MessageRowSnapshot, badge: &str, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_card)
        .border_1()
        .border_color(theme.border_subtle)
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
                        .child(msg.sender_name.to_string()),
                )
                .child(pill_badge(
                    SharedString::from(badge.to_owned()),
                    with_alpha(theme.danger, 0.16),
                    theme.danger,
                )),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(msg.text.to_string()),
        )
}
