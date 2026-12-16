//! Deleted history, edit-revision timeline, and Watcher online session audit tabs
//! inside the right inspector drawer.

use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, px};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::models::{OnlineSession, WatcherEvent, WatcherEventKind};
use luxurygram_domain::{FullMsgId, MessageRowSnapshot, MsgFlags, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::components::widgets::{glass_card, pill_badge};
use crate::theme::{LuxuryTheme, with_alpha};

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
