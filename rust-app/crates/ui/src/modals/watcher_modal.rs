//! `520x480` Watcher modal (`watcher_box.cpp`, `luxury_styles.style:156-243`):
//! `All`/`Sessions`/`Events` `38px` tabs, `Newest`/`Oldest`/`Longest` `32px` sort pills,
//! live pulsing dot on open sessions, and Clear History with kept-media toggle.

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{
    LUXURY_WATCHER_CARD_RADIUS, LUXURY_WATCHER_DOT_SIZE, LUXURY_WATCHER_PULSE_DIAMETER,
    LUXURY_WATCHER_SORT_HEIGHT, LUXURY_WATCHER_TAB_HEIGHT, LUXURY_WATCHER_VIEW_HEIGHT,
    LUXURY_WATCHER_WIDTH, SQUIRCLE_CORNER_SMOOTHING,
};
use luxurygram_domain::models::{OnlineSession, WatcherEvent, WatcherEventKind};
use luxurygram_domain::{CoreCommand, ToggleState, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{
    ButtonVariant, SwitchLockHint, action_pill, glass_card, pill_badge, switch_control,
};
use crate::modal_state::{WatcherModalState, WatcherSort, WatcherTab};
use crate::theme::{LuxuryTheme, with_alpha};

use super::modal_backdrop;

/// Interactive callbacks wired from [`render_watcher_modal`].
#[derive(Clone)]
pub struct WatcherActions {
    /// Updates [`WatcherModalState`] (tab, sort, clear confirmation, kept-media checkbox).
    pub on_update_state: UiValueCallback<WatcherModalState>,
    /// Emits `CoreCommand` refresh or cache clear commands.
    pub on_command: CommandCallback,
    /// Confirms clearing local Watcher logs (optionally including kept media files).
    pub on_confirm_clear: UiValueCallback<ToggleState>,
    /// Closes the Watcher modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for WatcherActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WatcherActions").finish_non_exhaustive()
    }
}

/// Renders the `520x480` Watcher Sessions & Events modal (`watcher_box.cpp`).
#[must_use]
pub fn render_watcher_modal(
    snapshot: &UiSnapshot,
    state: WatcherModalState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &WatcherActions,
) -> impl IntoElement {
    let header = render_watcher_header(snapshot, state, locale, theme, actions);
    let tabs_and_sort = render_watcher_controls(state, theme, actions);
    let confirm_strip = render_clear_confirm(state, locale, theme, actions);
    let timeline = render_watcher_entries(snapshot, state, theme);

    let modal = glass_card(theme)
        .w(px(LUXURY_WATCHER_WIDTH))
        .h(px(LUXURY_WATCHER_VIEW_HEIGHT))
        .p(px(16.0))
        .gap(px(10.0))
        .bg(theme.surface_glass)
        .child(header)
        .child(tabs_and_sort)
        .when_some(confirm_strip, ParentElement::child)
        .child(timeline);

    modal_backdrop("watcher-modal-backdrop", modal, &actions.on_close)
}

fn render_watcher_header(
    snapshot: &UiSnapshot,
    state: WatcherModalState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &WatcherActions,
) -> Div {
    let close_cb = Rc::clone(&actions.on_close);
    let emit_refresh = Rc::clone(&actions.on_command);
    let on_upd = Rc::clone(&actions.on_update_state);
    let active_peer = snapshot.active_chat;
    let active_topic = snapshot.active_topic;
    let mut next_confirm = state;
    next_confirm.confirming_clear = if state.confirming_clear.is_enabled() {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .child(lookup(locale, LangKey::WatcherTitle)),
                )
                .child(pill_badge(
                    snapshot.inspector.title.to_string(),
                    theme.surface_elevated,
                    theme.text_secondary,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .when_some(active_peer, |el, peer| {
                    el.child(action_pill(
                        "watcher-refresh-btn",
                        "↻",
                        ButtonVariant::Secondary,
                        theme,
                        move |_, _, _| {
                            emit_refresh(CoreCommand::SelectChat {
                                peer,
                                topic: active_topic,
                            });
                        },
                    ))
                })
                .child(action_pill(
                    "watcher-clear-open-btn",
                    "Delete",
                    ButtonVariant::Danger,
                    theme,
                    move |_, window, cx| on_upd(next_confirm, window, cx),
                ))
                .child(icon_tool_button(
                    "watcher-close-btn",
                    crate::icons::UiIconRef::new(crate::icons::common_icons::CLOSE_SVG, "✕", 14.0),
                    "Close",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_cb(window, cx),
                )),
        )
}

fn render_watcher_controls(
    state: WatcherModalState,
    theme: &LuxuryTheme,
    actions: &WatcherActions,
) -> Div {
    let tabs = [
        (WatcherTab::All, "All"),
        (WatcherTab::Sessions, "Sessions"),
        (WatcherTab::Events, "Events"),
    ];
    let mut tab_row = div()
        .flex()
        .items_center()
        .h(px(LUXURY_WATCHER_TAB_HEIGHT))
        .gap(px(6.0));
    for (ix, (tab, label)) in tabs.into_iter().enumerate() {
        let on_upd = Rc::clone(&actions.on_update_state);
        let mut next = state;
        next.tab = tab;
        tab_row = tab_row.child(action_pill(
            ("watcher-tab", ix),
            label,
            if state.tab == tab {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, window, cx| on_upd(next, window, cx),
        ));
    }

    let sorts = [
        (WatcherSort::Newest, "Newest"),
        (WatcherSort::Oldest, "Oldest"),
        (WatcherSort::Longest, "Longest"),
    ];
    let mut sort_row = div()
        .flex()
        .items_center()
        .h(px(LUXURY_WATCHER_SORT_HEIGHT))
        .gap(px(4.0));
    for (ix, (sort, label)) in sorts.into_iter().enumerate() {
        let on_upd = Rc::clone(&actions.on_update_state);
        let mut next = state;
        next.sort = sort;
        sort_row = sort_row.child(action_pill(
            ("watcher-sort", ix),
            label,
            if state.sort == sort {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            },
            theme,
            move |_, window, cx| on_upd(next, window, cx),
        ));
    }

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(tab_row)
        .child(sort_row)
}

fn render_clear_confirm(
    state: WatcherModalState,
    _locale: Locale,
    theme: &LuxuryTheme,
    actions: &WatcherActions,
) -> Option<Div> {
    if !state.confirming_clear.is_enabled() {
        return None;
    }
    let on_upd = Rc::clone(&actions.on_update_state);
    let mut toggled_media = state;
    toggled_media.clear_kept_media = if state.clear_kept_media.is_enabled() {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };
    let on_confirm = Rc::clone(&actions.on_confirm_clear);
    let clear_media = state.clear_kept_media;

    Some(
        glass_card(theme)
            .p(px(10.0))
            .gap(px(8.0))
            .border_color(with_alpha(theme.danger, 0.5))
            .child(switch_control(
                "watcher-clear-media-toggle",
                "Clear kept media files also",
                None,
                state.clear_kept_media,
                SwitchLockHint::Unlocked,
                theme,
                move |_, window, cx| on_upd(toggled_media, window, cx),
            ))
            .child(action_pill(
                "watcher-clear-confirm-btn",
                "Delete",
                ButtonVariant::Danger,
                theme,
                move |_, window, cx| on_confirm(clear_media, window, cx),
            )),
    )
}

fn render_watcher_entries(
    snapshot: &UiSnapshot,
    state: WatcherModalState,
    theme: &LuxuryTheme,
) -> Div {
    let mut sessions = snapshot.inspector.online_sessions.to_vec();
    let mut events = snapshot.inspector.watcher_events.to_vec();
    sort_sessions(&mut sessions, state.sort);
    sort_events(&mut events, state.sort);

    let mut body = div()
        .flex()
        .flex_col()
        .flex_1()
        .gap(px(8.0))
        .overflow_hidden();

    if matches!(state.tab, WatcherTab::All | WatcherTab::Sessions) {
        for sess in sessions.iter().take(12) {
            body = body.child(render_session_card(sess, theme));
        }
    }
    if matches!(state.tab, WatcherTab::All | WatcherTab::Events) {
        for ev in events.iter().take(16) {
            body = body.child(render_event_card(ev, theme));
        }
    }
    if snapshot.inspector.online_sessions.is_empty() && snapshot.inspector.watcher_events.is_empty()
    {
        body = body.child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme.text_muted)
                .text_size(px(13.0))
                .child("No Watcher sessions or change events recorded yet"),
        );
    }
    body
}

fn sort_sessions(sessions: &mut [OnlineSession], sort: WatcherSort) {
    match sort {
        WatcherSort::Newest => sessions.sort_by_key(|a| std::cmp::Reverse(a.start_unix)),
        WatcherSort::Oldest => sessions.sort_by_key(|a| a.start_unix),
        WatcherSort::Longest => sessions.sort_by_key(|a| {
            let dur = a
                .end_unix
                .unwrap_or(a.start_unix)
                .saturating_sub(a.start_unix);
            std::cmp::Reverse(dur)
        }),
    }
}

fn sort_events(events: &mut [WatcherEvent], sort: WatcherSort) {
    match sort {
        WatcherSort::Newest | WatcherSort::Longest => {
            events.sort_by_key(|a| std::cmp::Reverse(a.timestamp_unix));
        }
        WatcherSort::Oldest => events.sort_by_key(|a| a.timestamp_unix),
    }
}

fn render_session_card(sess: &OnlineSession, theme: &LuxuryTheme) -> Div {
    let is_live = sess.end_unix.is_none();
    let duration_str: SharedString = match sess.end_unix {
        Some(end) => {
            let dur = end.saturating_sub(sess.start_unix).max(0);
            SharedString::from(format!("{}m {}s", dur / 60, dur % 60))
        }
        None => SharedString::from("Online now"),
    };

    let dot = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(LUXURY_WATCHER_PULSE_DIAMETER))
        .rounded_full()
        .bg(with_alpha(
            if is_live {
                theme.success
            } else {
                theme.text_muted
            },
            0.22,
        ))
        .child(
            div()
                .size(px(LUXURY_WATCHER_DOT_SIZE))
                .rounded_full()
                .bg(if is_live {
                    theme.success
                } else {
                    theme.text_muted
                }),
        );

    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(LUXURY_WATCHER_CARD_RADIUS))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(if is_live {
            with_alpha(theme.success, 0.45)
        } else {
            theme.border_subtle
        })
        .child(
            div().flex().items_center().gap(px(10.0)).child(dot).child(
                div()
                    .text_color(theme.text_primary)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("Session #{}", sess.sequence_id)),
            ),
        )
        .child(pill_badge(
            duration_str,
            theme.surface_card,
            if is_live {
                theme.success
            } else {
                theme.text_secondary
            },
        ))
}

fn render_event_card(ev: &WatcherEvent, theme: &LuxuryTheme) -> Div {
    let kind_label = match ev.kind {
        WatcherEventKind::GiftSent => "Gift Sent",
        WatcherEventKind::GiftReceived => "Gift Received",
        WatcherEventKind::NameChanged => "Name Changed",
        WatcherEventKind::UsernameChanged => "Username Changed",
        WatcherEventKind::PhotoUpdated => "Photo Updated",
        WatcherEventKind::ReactionsChanged => "Reactions",
        WatcherEventKind::MessageEdited => "Message Edited",
        _ => "Watch Event",
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(LUXURY_WATCHER_CARD_RADIUS))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(pill_badge(
                    kind_label,
                    with_alpha(theme.accent, 0.14),
                    theme.accent,
                ))
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.0))
                        .child(format!("ts {}", ev.timestamp_unix)),
                ),
        )
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(12.0))
                .child(format!("{} → {}", ev.old_value, ev.new_value)),
        )
}
