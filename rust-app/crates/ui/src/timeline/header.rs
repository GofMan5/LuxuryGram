//! Glassmorphic `56px` chat header bar with Watch Media, Deleted Archive, and Inspector actions.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, ListState, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::CHAT_HEADER_HEIGHT;
use luxurygram_domain::settings::{GeneralToggles, SpyToggles};
use luxurygram_domain::{
    CoreCommand, DialogRowFlags, DialogRowSnapshot, MsgFlags, PeerId, ToggleState, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::TimelineActions;
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, action_pill, pill_badge, squircle_avatar,
};
use crate::icons::{UiIconRef, common_icons, inline_bytes_preview, luxury_icons, themed_svg_icon};
use crate::state::{ActiveOverlay, ControlCenterTab, InspectorTab};
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamerPrivacy {
    Visible,
    Hidden,
}

pub(super) fn render_chat_header(
    snapshot: &UiSnapshot,
    dialog: Option<&DialogRowSnapshot>,
    reveal_filtered: ToggleState,
    list_state: &ListState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let privacy = if settings.spy.contains(SpyToggles::STREAMER_MODE) {
        StreamerPrivacy::Hidden
    } else {
        StreamerPrivacy::Visible
    };
    let peer_raw = snapshot.active_chat.map_or(0, PeerId::get);
    let title = if privacy == StreamerPrivacy::Hidden {
        "Hidden Chat".to_owned()
    } else {
        dialog.map_or_else(
            || snapshot.inspector.title.to_string(),
            |d| d.title.to_string(),
        )
    };
    let watch_ring = if dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::WATCHED)) {
        AvatarWatchRing::Watched
    } else {
        AvatarWatchRing::Inactive
    };
    let status_dot = if dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::ONLINE)) {
        PeerStatusDot::Online
    } else {
        PeerStatusDot::Offline
    };
    let filtered_count = snapshot
        .messages
        .iter()
        .filter(|m| m.flags.contains(MsgFlags::FILTERED))
        .count();

    let identity = render_header_identity(
        snapshot, peer_raw, title, privacy, status_dot, watch_ring, theme,
    );
    let controls = render_header_controls(
        snapshot,
        watch_ring,
        filtered_count,
        reveal_filtered,
        list_state,
        locale,
        theme,
        actions,
    );
    let top_row = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .h(px(CHAT_HEADER_HEIGHT))
        .px(px(16.0))
        .bg(theme.sidebar_bg)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(identity)
        .child(controls);

    div()
        .flex()
        .flex_none()
        .flex_col()
        .w_full()
        .child(top_row)
        .when_some(
            render_mini_player_strip(snapshot, locale, theme, actions),
            gpui::ParentElement::child,
        )
}

fn render_header_identity(
    snapshot: &UiSnapshot,
    peer_raw: i64,
    title: String,
    privacy: StreamerPrivacy,
    status_dot: PeerStatusDot,
    watch_ring: AvatarWatchRing,
    theme: &LuxuryTheme,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(squircle_avatar(
            peer_raw, &title, 36.0, status_dot, watch_ring, theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(theme.text_primary)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title)
                        .when(
                            privacy == StreamerPrivacy::Visible
                                && snapshot.inspector.formatted_peer_id.is_some(),
                            |el| {
                                let id_str = snapshot
                                    .inspector
                                    .formatted_peer_id
                                    .as_deref()
                                    .unwrap_or("");
                                el.child(pill_badge(
                                    SharedString::from(id_str.to_owned()),
                                    theme.surface_elevated,
                                    theme.text_muted,
                                ))
                            },
                        ),
                )
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(11.5))
                        .child(format!("{} messages", snapshot.messages.len())),
                ),
        )
}

#[expect(
    clippy::too_many_arguments,
    reason = "chat header bar coordinates watch, filter toggle, scroll, search, and inspector actions"
)]
fn render_header_controls(
    snapshot: &UiSnapshot,
    watch_ring: AvatarWatchRing,
    filtered_count: usize,
    reveal_filtered: ToggleState,
    list_state: &ListState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let watched = matches!(watch_ring, AvatarWatchRing::Watched);
    let on_watch = Rc::clone(&actions.on_command);
    let on_deleted = Rc::clone(&actions.on_open_inspector);
    let on_inspector = Rc::clone(&actions.on_open_inspector);
    let on_search = Rc::clone(&actions.on_open_overlay);
    let next_watch = if watched {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };

    render_header_left_actions(
        snapshot,
        filtered_count,
        reveal_filtered,
        list_state,
        locale,
        theme,
        actions,
    )
    .when_some(snapshot.active_chat, |el, peer| {
        el.child(icon_tool_button(
            "chat-header-watch-btn",
            UiIconRef::new(common_icons::EYE, "👁", 16.0),
            if watched {
                "Watching Media"
            } else {
                "Watch Media"
            },
            if watched {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            },
            theme,
            move |_, _, _| {
                on_watch(CoreCommand::SetWatchChat {
                    peer,
                    state: next_watch,
                });
            },
        ))
    })
    .child(icon_tool_button(
        "chat-header-deleted-btn",
        UiIconRef::new(luxury_icons::TRASH_BIN, "🗑", 16.0),
        format!(
            "Deleted History ({})",
            snapshot.inspector.deleted_history.len()
        ),
        ButtonVariant::Ghost,
        theme,
        move |_, window, cx| on_deleted(InspectorTab::DeletedHistory, None, window, cx),
    ))
    .child(icon_tool_button(
        "chat-header-search-btn",
        UiIconRef::new(common_icons::SEARCH, "⌕", 16.0),
        "Search Chat (Ctrl+K)",
        ButtonVariant::Ghost,
        theme,
        move |_, window, cx| on_search(ActiveOverlay::CommandPalette, window, cx),
    ))
    .child(icon_tool_button(
        "chat-header-inspector-btn",
        UiIconRef::new(common_icons::PROFILE, "ℹ", 16.0),
        "Chat Info & Media",
        ButtonVariant::Secondary,
        theme,
        move |_, window, cx| on_inspector(InspectorTab::Profile, None, window, cx),
    ))
}

fn render_header_left_actions(
    snapshot: &UiSnapshot,
    filtered_count: usize,
    reveal_filtered: ToggleState,
    list_state: &ListState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let quick_admins = snapshot
        .control_center
        .settings
        .general
        .contains(GeneralToggles::QUICK_ADMIN_SHORTCUTS);
    let on_recent = Rc::clone(&actions.on_open_inspector);
    let on_admins = Rc::clone(&actions.on_open_overlay);
    let on_reveal = Rc::clone(&actions.on_toggle_reveal_filtered);
    let scroll_list = list_state.clone();

    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .when(filtered_count > 0, |el| {
            let label = if reveal_filtered.is_enabled() {
                lookup(locale, LangKey::FiltersHideFiltered)
            } else {
                lookup(locale, LangKey::FiltersShowFiltered)
            };
            el.child(action_pill(
                "chat-header-toggle-filtered",
                label,
                ButtonVariant::Secondary,
                theme,
                move |_, window, cx| on_reveal(window, cx),
            ))
        })
        .when(quick_admins, |el| {
            el.child(icon_tool_button(
                "chat-header-admins-btn",
                UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", 16.0),
                "Quick Admin & FunStat",
                ButtonVariant::Ghost,
                theme,
                move |_, window, cx| {
                    on_admins(
                        ActiveOverlay::ControlCenter(ControlCenterTab::FunStat),
                        window,
                        cx,
                    );
                },
            ))
        })
        .child(icon_tool_button(
            "chat-header-recent-btn",
            UiIconRef::new(luxury_icons::TOP_BAR_RECENT_ACTIONS, "🕒", 16.0),
            "Watcher & Recent Actions",
            ButtonVariant::Ghost,
            theme,
            move |_, window, cx| on_recent(InspectorTab::Watcher, None, window, cx),
        ))
        .child(icon_tool_button(
            "chat-header-to-beginning-btn",
            UiIconRef::new(luxury_icons::TO_BEGINNING, "⤒", 16.0),
            "Scroll to Beginning",
            ButtonVariant::Ghost,
            theme,
            move |_, _, _| scroll_list.scroll_to_reveal_item(0),
        ))
}

fn render_mini_player_strip(
    snapshot: &UiSnapshot,
    _locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<gpui::Stateful<Div>> {
    snapshot.player.track_id?;
    let player = &snapshot.player;
    let adaptive = snapshot
        .control_center
        .settings
        .general
        .contains(GeneralToggles::ADAPTIVE_COVER_COLOR);
    let accent = if adaptive {
        player.adaptive_accent_rgb.map_or(theme.accent, gpui::rgb)
    } else {
        theme.accent
    };
    let toggle_play = Rc::clone(&actions.on_command);
    let open_expanded = Rc::clone(&actions.on_open_overlay);
    let play_icon = if player.is_playing {
        UiIconRef::new(common_icons::PAUSE, "⏸", 14.0)
    } else {
        UiIconRef::new(common_icons::PLAY, "▶", 14.0)
    };
    let fallback_accent = accent;
    let cover = inline_bytes_preview(player.cover_bytes.as_deref(), 24.0, 24.0, 5.0, move || {
        themed_svg_icon(luxury_icons::NO_COVER_SVG, 20.0, fallback_accent)
    });

    Some(
        div()
            .id("timeline-mini-player")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .w_full()
            .h(px(36.0))
            .px(px(16.0))
            .bg(with_alpha(accent, 0.14))
            .border_b_1()
            .border_color(with_alpha(accent, 0.35))
            .on_click(move |_, window, cx| {
                open_expanded(ActiveOverlay::ExpandedPlayer, window, cx);
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cover)
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(player.track_title.to_string()),
                    )
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .text_size(px(11.5))
                            .child(format!("· {}", player.artist)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .text_size(px(11.0))
                            .child(format!(
                                "{:02}:{:02} / {:02}:{:02}",
                                player.position_secs / 60,
                                player.position_secs % 60,
                                player.duration_secs / 60,
                                player.duration_secs % 60,
                            )),
                    )
                    .child(icon_tool_button(
                        "mini-player-toggle-play",
                        play_icon,
                        "Play / Pause (Space)",
                        ButtonVariant::Primary,
                        theme,
                        move |_, _, cx| {
                            cx.stop_propagation();
                            toggle_play(CoreCommand::PlayerTogglePlay);
                        },
                    )),
            ),
    )
}
