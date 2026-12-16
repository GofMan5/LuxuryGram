//! Clean `52px` Telegram Desktop chat header bar: peer name, real presence/member status,
//! monochrome action icons (`Search`, `Admins`, `Call`, `Inspector`, `More ⋮`), and mini-player strip.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, ListState, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{GeneralToggles, ShowPeerIdMode, SpyToggles};
use luxurygram_domain::{
    CoreCommand, DialogRowFlags, DialogRowSnapshot, MsgFlags, PeerId, ToggleState, TopicId,
    UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::TimelineActions;
use crate::components::tooltips::build_hover_tooltip;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::icons::{
    UiIconRef, common_icons, inline_bytes_preview, luxury_icons, render_ui_icon, themed_svg_icon,
};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::{ActiveOverlay, ControlCenterTab, InspectorTab};
use crate::theme::{LuxuryTheme, with_alpha};

const TD_CHAT_HEADER_HEIGHT: f32 = 52.0;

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
    let title = if privacy == StreamerPrivacy::Hidden {
        "Hidden Chat".to_owned()
    } else {
        dialog.map_or_else(
            || snapshot.inspector.title.to_string(),
            |d| d.title.to_string(),
        )
    };
    let filtered_count = snapshot
        .messages
        .iter()
        .filter(|m| m.flags.contains(MsgFlags::FILTERED))
        .count();

    let identity = render_header_identity(snapshot, dialog, title, privacy, locale, theme);
    let controls = render_header_controls(
        snapshot,
        dialog,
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
        .h(px(TD_CHAT_HEADER_HEIGHT))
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
            render_mini_player_strip(snapshot, theme, actions),
            gpui::ParentElement::child,
        )
}

fn render_header_identity(
    snapshot: &UiSnapshot,
    dialog: Option<&DialogRowSnapshot>,
    title: String,
    privacy: StreamerPrivacy,
    locale: Locale,
    theme: &LuxuryTheme,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let show_id = privacy == StreamerPrivacy::Visible
        && settings.show_peer_id != ShowPeerIdMode::Hidden
        && snapshot.inspector.formatted_peer_id.is_some();

    let status_text = resolve_status_subtitle(dialog, privacy, locale);
    let is_online = dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::ONLINE));
    let status_color = if is_online && privacy == StreamerPrivacy::Visible {
        theme.accent_hover
    } else {
        theme.text_muted
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .justify_center()
        .gap(px(1.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(title),
                )
                .when(show_id, |el| {
                    let id_str = snapshot
                        .inspector
                        .formatted_peer_id
                        .as_deref()
                        .unwrap_or("");
                    el.child(pill_badge(
                        SharedString::from(id_str.to_owned()),
                        theme.input_bg,
                        theme.text_muted,
                    ))
                }),
        )
        .child(
            div()
                .text_color(status_color)
                .text_size(px(12.0))
                .truncate()
                .child(status_text),
        )
}

fn resolve_status_subtitle(
    dialog: Option<&DialogRowSnapshot>,
    privacy: StreamerPrivacy,
    locale: Locale,
) -> String {
    if privacy == StreamerPrivacy::Hidden {
        return match locale {
            Locale::Ru => "скрытый статус".to_owned(),
            _ => "status hidden".to_owned(),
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

#[expect(
    clippy::too_many_arguments,
    reason = "chat header bar coordinates clean tdesktop monochrome controls and inspector triggers"
)]
fn render_header_controls(
    snapshot: &UiSnapshot,
    dialog: Option<&DialogRowSnapshot>,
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
    let on_reveal = Rc::clone(&actions.on_toggle_reveal_filtered);
    let on_search = Rc::clone(&actions.on_open_overlay);
    let on_admins = Rc::clone(&actions.on_open_overlay);
    let on_inspector = Rc::clone(&actions.on_open_inspector);
    let on_call_inspector = Rc::clone(&actions.on_open_inspector);
    let on_more_menu = Rc::clone(&actions.on_open_context_menu);
    let ls = list_state.clone();

    let menu_peer = snapshot.active_chat;
    let menu_topic = snapshot.active_topic;
    let is_pinned = dialog_flag_state(dialog, DialogRowFlags::PINNED);
    let is_muted = dialog_flag_state(dialog, DialogRowFlags::MUTED);
    let is_watched = dialog_flag_state(dialog, DialogRowFlags::WATCHED);

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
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
        .child(header_icon_btn(
            "chat-header-search-btn",
            UiIconRef::new(common_icons::SEARCH, "⌕", 18.0),
            "Search (Ctrl+K)",
            theme.text_secondary,
            theme,
            move |_, window, cx| on_search(ActiveOverlay::CommandPalette, window, cx),
        ))
        .when(quick_admins, |el| {
            el.child(header_icon_btn(
                "chat-header-admins-btn",
                UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", 18.0),
                "Admins & FunStat",
                theme.text_secondary,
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
        .child(header_icon_btn(
            "chat-header-call-btn",
            UiIconRef::new(common_icons::CALL, "📞", 17.0),
            "Chat Profile & Calls",
            theme.text_secondary,
            theme,
            move |_, window, cx| on_call_inspector(InspectorTab::Profile, None, window, cx),
        ))
        .child(header_icon_btn(
            "chat-header-inspector-btn",
            UiIconRef::new(common_icons::PROFILE, "◫", 18.0),
            "Chat Info & Inspector (Ctrl+I)",
            theme.text_secondary,
            theme,
            move |_, window, cx| on_inspector(InspectorTab::Profile, None, window, cx),
        ))
        .child(header_more_button(
            menu_peer,
            menu_topic,
            is_pinned,
            is_muted,
            is_watched,
            ls,
            theme,
            on_more_menu,
        ))
}

fn dialog_flag_state(dialog: Option<&DialogRowSnapshot>, flag: DialogRowFlags) -> ToggleState {
    if dialog.is_some_and(|d| d.flags.contains(flag)) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    }
}

fn header_icon_btn(
    id: &'static str,
    icon: UiIconRef,
    tooltip: impl Into<SharedString>,
    fg: gpui::Rgba,
    theme: &LuxuryTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let tip: SharedString = tooltip.into();
    let tip_theme = theme.clone();
    let hover_bg = theme.row_hover;

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(34.0))
        .h(px(34.0))
        .rounded_full()
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(on_click)
        .child(render_ui_icon(icon, fg))
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders ⋮ overflow menu opening dialog Watch, Deleted History, and Scroll-to-Top actions"
)]
fn header_more_button(
    menu_peer: Option<PeerId>,
    topic: TopicId,
    is_pinned: ToggleState,
    is_muted: ToggleState,
    is_watched: ToggleState,
    list_state: ListState,
    theme: &LuxuryTheme,
    on_open_menu: crate::callbacks::UiValueCallback<ContextMenuState>,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.row_hover;
    let tip_theme = theme.clone();

    div()
        .id("chat-header-more-btn")
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(34.0))
        .h(px(34.0))
        .rounded_full()
        .text_color(theme.text_secondary)
        .text_size(px(16.0))
        .font_weight(FontWeight::BOLD)
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip("Chat Actions".into(), &tip_theme, cx))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            if let Some(peer) = menu_peer {
                cx.stop_propagation();
                on_open_menu(
                    ContextMenuState {
                        target: ContextMenuTarget::Dialog {
                            peer,
                            topic,
                            is_pinned,
                            is_muted,
                            is_watched,
                            is_hidden: ToggleState::Disabled,
                        },
                        position_x: f32::from(ev.position.x) - 210.0,
                        position_y: f32::from(ev.position.y) + 14.0,
                        show_saved_submenu: ToggleState::Disabled,
                    },
                    window,
                    cx,
                );
            } else {
                list_state.scroll_to_reveal_item(0);
            }
        })
        .child("⋮")
}

fn render_mini_player_strip(
    snapshot: &UiSnapshot,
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
    let cover = inline_bytes_preview(player.cover_bytes.as_deref(), 24.0, 24.0, 5.0, move || {
        themed_svg_icon(luxury_icons::NO_COVER_SVG, 20.0, accent)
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
                    .min_w_0()
                    .child(cover)
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(player.track_title.to_string()),
                    )
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .text_size(px(11.5))
                            .truncate()
                            .child(format!("· {}", player.artist)),
                    ),
            )
            .child(render_mini_player_right(
                player,
                play_icon,
                theme,
                toggle_play,
            )),
    )
}

fn render_mini_player_right(
    player: &luxurygram_domain::PlayerSnapshot,
    play_icon: UiIconRef,
    theme: &LuxuryTheme,
    toggle_play: crate::callbacks::CommandCallback,
) -> Div {
    let hover_bg = theme.row_hover;
    div()
        .flex()
        .flex_none()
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
        .child(
            div()
                .id("mini-player-toggle-play")
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(px(26.0))
                .h(px(26.0))
                .rounded_full()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    toggle_play(CoreCommand::PlayerTogglePlay);
                })
                .child(render_ui_icon(play_icon, theme.accent_hover)),
        )
}
