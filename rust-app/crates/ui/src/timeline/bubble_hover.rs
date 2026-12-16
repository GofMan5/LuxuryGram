//! Subtle floating hover-side reply & context-menu trigger beside timeline bubbles.

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, InteractiveElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_domain::settings::{LuxurySettings, SpyToggles};
use luxurygram_domain::{MessageRowSnapshot, MsgFlags, ToggleState};

use super::TimelineActions;
use super::bubble::BubbleRenderCtx;
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn build_hover_side_trigger(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    group_id: SharedString,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let raw_msg_id = msg.id.msg;
    let reply_snip = CompactString::from(msg.text.chars().take(64).collect::<String>());
    let on_reply = Rc::clone(&actions.on_reply);
    let open_ctx = Rc::clone(&actions.on_open_context_menu);
    let hover_bg = theme.row_hover;
    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let is_deleted = msg.flags.contains(MsgFlags::DELETED);
    let bypass_copy = settings.spy.contains(SpyToggles::BYPASS_COPY_PROTECTION);
    let msg_id = msg.id;
    let body_copy = msg.text.to_string();

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .opacity(0.0)
        .group_hover(group_id, |s| s.opacity(1.0))
        .child(
            div()
                .id(("msg-hover-reply", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(px(26.0))
                .h(px(26.0))
                .rounded_full()
                .bg(with_alpha(theme.sidebar_bg, 0.85))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| on_reply(raw_msg_id, reply_snip.clone(), window, cx))
                .child(render_ui_icon(
                    UiIconRef::new(common_icons::REPLY, "↩", 13.0),
                    theme.text_secondary,
                )),
        )
        .child(
            div()
                .id(("msg-hover-menu", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(px(26.0))
                .h(px(26.0))
                .rounded_full()
                .bg(with_alpha(theme.sidebar_bg, 0.85))
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_ctx(
                        ContextMenuState {
                            target: ContextMenuTarget::Message {
                                msg_id,
                                peer: msg_id.peer,
                                text: body_copy.clone(),
                                is_outgoing: if is_outgoing {
                                    ToggleState::Enabled
                                } else {
                                    ToggleState::Disabled
                                },
                                is_saved_messages: ctx.is_saved_messages,
                                can_copy: if !is_deleted || bypass_copy {
                                    ToggleState::Enabled
                                } else {
                                    ToggleState::Disabled
                                },
                            },
                            position_x: f32::from(ev.position.x),
                            position_y: f32::from(ev.position.y),
                            show_saved_submenu: ToggleState::Disabled,
                        },
                        window,
                        cx,
                    );
                })
                .child("⋮"),
        )
}
