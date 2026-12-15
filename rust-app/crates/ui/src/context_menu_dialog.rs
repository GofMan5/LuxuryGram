//! Dialog right-click context menu builder and shared floating menu item primitives.

use std::rc::Rc;

use gpui::{
    ClickEvent, Div, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::{CoreCommand, MarkReadMode, MsgId, PeerId, ToggleState, TopicId};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::UiVoidCallback;
use crate::context_menus::ContextMenuActions;
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::state::InspectorTab;
use crate::theme::{LuxuryTheme, with_alpha};

#[expect(
    clippy::too_many_arguments,
    reason = "dialog context menu row uses typed ToggleState flags and position metadata"
)]
pub(crate) fn build_dialog_menu(
    peer: PeerId,
    _topic: TopicId,
    is_pinned: ToggleState,
    _is_muted: ToggleState,
    is_watched: ToggleState,
    is_hidden: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ContextMenuActions,
) -> Div {
    let max_msg =
        MsgId::try_new(i64::from(i32::MAX)).unwrap_or_else(|_| MsgId::try_new(1).expect("id 1"));
    let emit_local_read = Rc::clone(&actions.on_command);
    let emit_server_read = Rc::clone(&actions.on_command);
    let next_watch = flip(is_watched);
    let next_hide = flip(is_hidden);

    let pin_icon = if is_pinned.is_enabled() {
        common_icons::UNPIN
    } else {
        common_icons::PIN
    };
    let pin_label = if is_pinned.is_enabled() {
        "Unpin Chat"
    } else {
        "Pin Chat"
    };
    let watch_label = if is_watched.is_enabled() {
        lookup(locale, LangKey::WatcherStopWatchingMedia)
    } else {
        lookup(locale, LangKey::WatcherWatchMedia)
    };
    let hide_label = if is_hidden.is_enabled() {
        "Unhide Chat"
    } else {
        "Hide Chat"
    };

    let menu = menu_surface(theme)
        .child(menu_item_close(
            "ctx-dlg-pin",
            UiIconRef::new(pin_icon, "📌", 14.0),
            pin_label,
            theme,
            &actions.on_close,
            |_, _| {},
        ))
        .child(menu_item_close(
            "ctx-dlg-lread",
            UiIconRef::new(luxury_icons::LOCAL_READ, "✓", 14.0),
            "Mark Local Read",
            theme,
            &actions.on_close,
            move |_, _| {
                emit_local_read(CoreCommand::MarkReadLocalOrServer {
                    peer,
                    max_id: max_msg,
                    mode: MarkReadMode::LocalOnly,
                });
            },
        ))
        .child(menu_item_close(
            "ctx-dlg-sread",
            UiIconRef::new(luxury_icons::SERVER_READ, "✓✓", 14.0),
            "Mark Server Read",
            theme,
            &actions.on_close,
            move |_, _| {
                emit_server_read(CoreCommand::MarkReadLocalOrServer {
                    peer,
                    max_id: max_msg,
                    mode: MarkReadMode::SendServerRead,
                });
            },
        ));
    append_dialog_tail_items(
        menu,
        peer,
        watch_label,
        hide_label,
        next_watch,
        next_hide,
        locale,
        theme,
        actions,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "dialog menu tail keeps watch, watcher drawer, and hide actions factored under 100 LOC"
)]
fn append_dialog_tail_items(
    menu: Div,
    peer: PeerId,
    watch_label: &'static str,
    hide_label: &'static str,
    next_watch: ToggleState,
    next_hide: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ContextMenuActions,
) -> Div {
    let emit_watch = Rc::clone(&actions.on_command);
    let emit_hide = Rc::clone(&actions.on_command);
    let open_watcher = Rc::clone(&actions.on_open_inspector);
    menu.child(menu_item_close(
        "ctx-dlg-watch",
        UiIconRef::new(common_icons::EYE, "👁", 14.0),
        watch_label,
        theme,
        &actions.on_close,
        move |_, _| {
            emit_watch(CoreCommand::SetWatchChat {
                peer,
                state: next_watch,
            });
        },
    ))
    .child(menu_item_close(
        "ctx-dlg-watcher",
        UiIconRef::new(luxury_icons::EDITS_HISTORY, "🕒", 14.0),
        lookup(locale, LangKey::WatcherTitle),
        theme,
        &actions.on_close,
        move |window, cx| {
            open_watcher(InspectorTab::Watcher, None, window, cx);
        },
    ))
    .child(menu_item_close(
        "ctx-dlg-hide",
        UiIconRef::new(common_icons::LOCK, "🔒", 14.0),
        hide_label,
        theme,
        &actions.on_close,
        move |_, _| {
            emit_hide(CoreCommand::SetHideChat {
                peer,
                hidden: next_hide,
            });
        },
    ))
}

pub(crate) fn menu_surface(theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w(px(244.0))
        .p(px(6.0))
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_glass)
        .border_1()
        .border_color(theme.border_subtle)
}

pub(crate) fn menu_item(
    id: impl Into<gpui::ElementId>,
    icon: UiIconRef,
    label: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let fg = theme.text_primary;
    let hover_bg = with_alpha(theme.accent, 0.14);
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px((theme.menu_radius - 3.0).max(4.0)))
        .text_color(fg)
        .text_size(px(12.5))
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(render_ui_icon(icon, fg))
        .child(label.into())
}

pub(crate) fn menu_item_close(
    id: impl Into<gpui::ElementId>,
    icon: UiIconRef,
    label: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_close: &UiVoidCallback,
    action: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let close_cb = Rc::clone(on_close);
    menu_item(id, icon, label, theme, move |_, window, cx| {
        action(window, cx);
        close_cb(window, cx);
    })
}

const fn flip(state: ToggleState) -> ToggleState {
    match state {
        ToggleState::Enabled => ToggleState::Disabled,
        ToggleState::Disabled => ToggleState::Enabled,
    }
}
