//! Clean `52px` Telegram Desktop chat header bar: peer name, real presence/member status,
//! monochrome action icons (`Search`, `Admins`, `Call`, `Inspector`, `More ⋮`), and mini-player strip.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, ListState, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{GeneralToggles, ShowPeerIdMode, SpyToggles};
use luxurygram_domain::{
    DialogRowFlags, DialogRowSnapshot, MsgFlags, PeerId, ToggleState, TopicId, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::TimelineActions;
use super::mini_player::render_mini_player_strip;
use crate::components::tooltips::build_hover_tooltip;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::{ActiveOverlay, ControlCenterTab, InspectorTab};
use crate::theme::LuxuryTheme;

const TD_CHAT_HEADER_HEIGHT: f32 = 54.0;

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

    let identity = render_header_identity(
        snapshot,
        dialog,
        title,
        privacy,
        locale,
        theme,
        &actions.on_open_inspector,
    );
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
        .gap(theme.scaled_px(12.0))
        .w_full()
        .h(theme.scaled_px(TD_CHAT_HEADER_HEIGHT))
        .px(theme.scaled_px(16.0))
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
    on_open_inspector: &super::OpenInspectorCallback,
) -> gpui::Stateful<Div> {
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
    let open_profile = Rc::clone(on_open_inspector);

    div()
        .id("chat-header-identity")
        .cursor_pointer()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .justify_center()
        .gap(theme.scaled_px(1.0))
        .on_click(move |_, window, cx| open_profile(InspectorTab::Profile, None, window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.scaled_px(6.0))
                .min_w_0()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(14.5))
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
                .text_size(theme.scaled_px(12.5))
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
        .w(theme.scaled_px(36.0))
        .h(theme.scaled_px(36.0))
        .rounded_full()
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(on_click)
        .child(render_ui_icon(
            UiIconRef::new(icon.path, icon.fallback_glyph, theme.scaled(icon.size_px)),
            fg,
        ))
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
