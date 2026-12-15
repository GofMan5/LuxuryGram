//! `FunStat` inline profile card and `620px` full analytics modal (`329f27d12a` redesign).

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{LUXURY_WATCHER_CARD_RADIUS, SQUIRCLE_CORNER_SMOOTHING};
use luxurygram_domain::features::FunStatSummaryItem;
use luxurygram_domain::{CoreCommand, PeerId, ToggleState, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::icons::{UiIconRef, common_icons};
use crate::modal_state::{FunStatMemberFilter, FunStatModalState, FunStatTab};
use crate::theme::{LuxuryTheme, with_alpha};

use super::modal_backdrop;

/// Interactive callbacks wired from [`render_funstat_modal`].
#[derive(Clone)]
pub struct FunStatActions {
    /// Emits `CoreCommand::FetchFunStat { peer }`.
    pub on_command: CommandCallback,
    /// Updates [`FunStatModalState`] (`tab`, `member_filter`, `filter_query`).
    pub on_update_state: UiValueCallback<FunStatModalState>,
    /// Dismisses the `FunStat` modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for FunStatActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FunStatActions").finish_non_exhaustive()
    }
}

/// Renders the collapsible `FunStat` inline card mounted inside the Inspector Profile tab
/// for both users and groups/channels (`0px` collapsed when inactive and unpopulated).
#[must_use]
pub fn render_funstat_profile_card(
    snapshot: &UiSnapshot,
    enabled_in_ui: ToggleState,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
    on_open_modal: &UiValueCallback<PeerId>,
) -> Option<Div> {
    let target_peer = snapshot.inspector.peer?;
    let fs = &snapshot.funstat;
    let has_data = fs.peer == Some(target_peer)
        && (!fs.reputation_label.is_empty()
            || !fs.summary_chips.is_empty()
            || !fs.history_items.is_empty()
            || fs.loading
            || fs.error_summary.is_some());

    if !enabled_in_ui.is_enabled() && !has_data {
        return None;
    }

    let rep_label = if fs.reputation_label.is_empty() {
        "FunStat Ready"
    } else {
        fs.reputation_label.as_str()
    };
    let emit_refresh = Rc::clone(on_command);
    let open_cb = Rc::clone(on_open_modal);

    let mut chips = div().flex().items_center().gap(px(6.0)).flex_wrap();
    for chip in fs.summary_chips.iter().take(4) {
        chips = chips.child(pill_badge(
            chip.to_string(),
            with_alpha(theme.accent, 0.14),
            theme.accent,
        ));
    }

    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0))
            .rounded(px(LUXURY_WATCHER_CARD_RADIUS))
            .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
            .bg(theme.surface_card)
            .border_1()
            .border_color(with_alpha(theme.accent, 0.38))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_color(theme.text_primary)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child("FunStat"),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(with_alpha(theme.accent, 0.14))
                                    .border_1()
                                    .border_color(with_alpha(theme.accent, 0.38))
                                    .text_color(theme.accent)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(rep_label.to_owned()),
                            ),
                    )
                    .child(action_pill(
                        "funstat-card-refresh",
                        if fs.loading { "⏳" } else { "↻" },
                        ButtonVariant::Ghost,
                        theme,
                        move |_, _, _| {
                            emit_refresh(CoreCommand::FetchFunStat { peer: target_peer });
                        },
                    )),
            )
            .when(!fs.summary_chips.is_empty(), |el| el.child(chips))
            .child(action_pill(
                "funstat-card-open-modal",
                "Open Full FunStat",
                ButtonVariant::Primary,
                theme,
                move |_, window, cx| open_cb(target_peer, window, cx),
            )),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FunStatPeerKind {
    User,
    GroupOrChannel,
}

/// Renders the `620px` `FunStat` analytics modal (`329f27d12a` redesign).
#[expect(
    clippy::too_many_arguments,
    reason = "FunStat modal accepts typed filter entity, live query, and state handles cleanly"
)]
#[must_use]
pub fn render_funstat_modal(
    snapshot: &UiSnapshot,
    peer: PeerId,
    state: &FunStatModalState,
    filter_input: &Entity<LuxuryTextInput>,
    filter_query_live: &str,
    _locale: Locale,
    theme: &LuxuryTheme,
    actions: &FunStatActions,
) -> impl IntoElement {
    let peer_kind = if peer.get() < 0 {
        FunStatPeerKind::GroupOrChannel
    } else {
        FunStatPeerKind::User
    };
    let header = render_funstat_header(snapshot, peer, theme, actions);
    let tabs_grid = render_funstat_tab_grid(snapshot, peer_kind, state, theme, actions);
    let member_chips = render_member_filter_row(state, theme, actions);
    let rows = render_funstat_rows(snapshot, state.tab, filter_query_live, theme);

    let modal = glass_card(theme)
        .w(px(620.0))
        .h(px(520.0))
        .p(px(18.0))
        .gap(px(12.0))
        .bg(theme.surface_glass)
        .child(header)
        .child(tabs_grid)
        .when(state.tab == FunStatTab::Members, |el| {
            el.child(member_chips)
        })
        .child(filter_input.clone())
        .child(rows);

    modal_backdrop("funstat-modal-backdrop", modal, &actions.on_close)
}

fn render_funstat_header(
    snapshot: &UiSnapshot,
    peer: PeerId,
    theme: &LuxuryTheme,
    actions: &FunStatActions,
) -> Div {
    let fs = &snapshot.funstat;
    let emit_refresh = Rc::clone(&actions.on_command);
    let close_cb = Rc::clone(&actions.on_close);
    let username = snapshot
        .inspector
        .username
        .as_deref()
        .map_or_else(|| format!("id:{}", peer.get()), |u| format!("@{u}"));
    let rep = if fs.reputation_label.is_empty() {
        "Reputation: Ready"
    } else {
        fs.reputation_label.as_str()
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(with_alpha(theme.accent, 0.35))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(15.5))
                                .font_weight(FontWeight::BOLD)
                                .child(snapshot.inspector.title.to_string()),
                        )
                        .child(pill_badge(
                            username,
                            with_alpha(theme.accent, 0.14),
                            theme.accent,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(pill_badge(
                            rep.to_owned(),
                            theme.surface_card,
                            theme.gold_badge,
                        ))
                        .when_some(fs.summary_chips.first(), |el, first| {
                            el.child(pill_badge(
                                first.to_string(),
                                theme.surface_card,
                                theme.text_secondary,
                            ))
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(action_pill(
                    "fs-refresh-btn",
                    if fs.loading {
                        "⏳ Syncing"
                    } else {
                        "↻ Refresh"
                    },
                    ButtonVariant::Primary,
                    theme,
                    move |_, _, _| emit_refresh(CoreCommand::FetchFunStat { peer }),
                ))
                .child(icon_tool_button(
                    "fs-close-btn",
                    UiIconRef::new(common_icons::CLOSE_SVG, "✕", 14.0),
                    "Close",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_cb(window, cx),
                )),
        )
}

fn render_funstat_tab_grid(
    snapshot: &UiSnapshot,
    peer_kind: FunStatPeerKind,
    state: &FunStatModalState,
    theme: &LuxuryTheme,
    actions: &FunStatActions,
) -> Div {
    let tabs: &[FunStatTab] = match peer_kind {
        FunStatPeerKind::GroupOrChannel => &FunStatTab::GROUP_TABS,
        FunStatPeerKind::User => &FunStatTab::USER_TABS,
    };
    let cached_marker = if snapshot.funstat.loading {
        "⏳"
    } else if !snapshot.funstat.history_items.is_empty() {
        "✓"
    } else {
        ""
    };

    let mut grid = div().flex().items_center().gap(px(6.0)).flex_wrap();
    for (ix, &tab) in tabs.iter().enumerate() {
        let on_upd = Rc::clone(&actions.on_update_state);
        let mut next = state.clone();
        next.tab = tab;
        let label = format!("{} {cached_marker}", funstat_tab_label(tab));
        grid = grid.child(
            action_pill(
                ("fs-tab", ix),
                label.trim().to_owned(),
                if state.tab == tab {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                theme,
                move |_, window, cx| on_upd(next.clone(), window, cx),
            )
            .h(px(30.0)),
        );
    }
    grid
}

fn render_member_filter_row(
    state: &FunStatModalState,
    theme: &LuxuryTheme,
    actions: &FunStatActions,
) -> Div {
    let chips = [
        (FunStatMemberFilter::All, "All"),
        (FunStatMemberFilter::Admins, "Admins"),
        (FunStatMemberFilter::Premium, "Premium"),
        (FunStatMemberFilter::Today, "Today"),
    ];
    let mut row = div().flex().items_center().gap(px(6.0));
    for (ix, (filter, label)) in chips.into_iter().enumerate() {
        let on_upd = Rc::clone(&actions.on_update_state);
        let mut next = state.clone();
        next.member_filter = filter;
        row = row.child(action_pill(
            ("fs-member-filter", ix),
            label,
            if state.member_filter == filter {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            },
            theme,
            move |_, window, cx| on_upd(next.clone(), window, cx),
        ));
    }
    row
}

fn render_funstat_rows(
    snapshot: &UiSnapshot,
    active_tab: FunStatTab,
    filter_query: &str,
    theme: &LuxuryTheme,
) -> Div {
    let fs = &snapshot.funstat;
    let query_lower = filter_query.trim().to_ascii_lowercase();
    let mut list_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .gap(px(6.0))
        .overflow_hidden();

    if let Some(err) = &fs.error_summary {
        list_col = list_col.child(pill_badge(
            err.to_string(),
            with_alpha(theme.danger, 0.16),
            theme.danger,
        ));
    }

    let tab_hint = funstat_tab_label(active_tab).to_ascii_lowercase();
    let mut matched = 0_usize;
    for item in fs.history_items.iter() {
        if !matches_funstat_item(item, &query_lower, &tab_hint, active_tab) {
            continue;
        }
        matched = matched.saturating_add(1);
        list_col = list_col.child(render_funstat_item_card(item, theme));
    }

    if matched == 0 {
        list_col = list_col.child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme.text_muted)
                .text_size(px(12.5))
                .child(format!(
                    "No {} records matching filter (click Refresh to sync)",
                    funstat_tab_label(active_tab)
                )),
        );
    }

    list_col
}

fn matches_funstat_item(
    item: &FunStatSummaryItem,
    query_lower: &str,
    tab_hint: &str,
    active_tab: FunStatTab,
) -> bool {
    if !query_lower.is_empty() {
        let in_label = item.label.to_ascii_lowercase().contains(query_lower);
        let in_value = item.value.to_ascii_lowercase().contains(query_lower);
        let in_detail = item
            .detail
            .as_deref()
            .is_some_and(|d| d.to_ascii_lowercase().contains(query_lower));
        if !in_label && !in_value && !in_detail {
            return false;
        }
    }
    if matches!(active_tab, FunStatTab::Overview | FunStatTab::Info) {
        return true;
    }
    let lbl = item.label.to_ascii_lowercase();
    lbl.contains(tab_hint) || item.detail.is_some()
}

fn render_funstat_item_card(item: &FunStatSummaryItem, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.label.to_string()),
                )
                .when_some(item.detail.as_ref(), |el, det| {
                    el.child(
                        div()
                            .text_color(theme.text_muted)
                            .text_size(px(11.0))
                            .child(det.to_string()),
                    )
                }),
        )
        .child(pill_badge(
            SharedString::from(item.value.to_string()),
            with_alpha(theme.accent, 0.14),
            theme.accent,
        ))
}

const fn funstat_tab_label(tab: FunStatTab) -> &'static str {
    match tab {
        FunStatTab::Overview => "Overview",
        FunStatTab::Names => "Names",
        FunStatTab::Usernames => "Usernames",
        FunStatTab::Groups => "Groups",
        FunStatTab::Messages => "Messages",
        FunStatTab::Gifts => "Gifts",
        FunStatTab::Stickers => "Stickers",
        FunStatTab::CommonGroups => "Common Groups",
        FunStatTab::Info => "Info",
        FunStatTab::Members => "Members",
    }
}
