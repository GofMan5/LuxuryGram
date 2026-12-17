//! Clean 1:1 Telegram Desktop message bubble layout: circular `33px` sender avatar at group
//! bottom-left, inline decoded media, Anti-Recall/edit badges, time/read ticks, and hover-side triggers.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{MSG_PHOTO_SIZE, SQUIRCLE_CORNER_SMOOTHING};
use luxurygram_domain::features::MediaAttachmentKind;
use luxurygram_domain::models::ReactionCount;
use luxurygram_domain::settings::{GeneralToggles, LuxurySettings, SpyToggles};
use luxurygram_domain::{MessageRowSnapshot, MsgFlags, ToggleState};

use super::TimelineActions;
use super::bubble_entities::render_rich_entities_and_body;
use super::bubble_hover::build_hover_side_trigger;
use super::bubble_media::{has_standalone_media_overlay, render_media_attachment};
use crate::callbacks::ActiveFlag;
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, peer_avatar, pill_badge};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::InspectorTab;
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Debug, Clone, Copy)]
pub(super) struct BubbleRenderCtx {
    pub reveal_filtered: ToggleState,
    pub selection: ActiveFlag,
    pub spoiler_revealed: ActiveFlag,
    pub show_sender_avatar: ActiveFlag,
    pub is_saved_messages: ToggleState,
    pub bubble_max_w: f32,
}

pub(super) fn render_message_item(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let mut wrapper = div().flex().flex_col().w_full().px(px(14.0)).py(px(2.0));

    if msg.show_date_header && !msg.date_label.is_empty() {
        wrapper = wrapper.child(div().flex().justify_center().py(px(8.0)).child(pill_badge(
            msg.date_label.to_string(),
            with_alpha(theme.sidebar_bg, 0.85),
            theme.text_primary,
        )));
    }

    if msg.flags.contains(MsgFlags::FILTERED) && !ctx.reveal_filtered.is_enabled() {
        return wrapper.child(div().flex().justify_center().py(px(4.0)).child(pill_badge(
            "Filtered by Regex rule",
            theme.sidebar_bg,
            theme.text_muted,
        )));
    }

    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let group_id = SharedString::from(format!("msg-row-grp-{ix}"));
    let bubble = build_bubble_card(ix, msg, settings, ctx, theme, actions);
    let hover_trigger =
        build_hover_side_trigger(ix, msg, settings, ctx, group_id.clone(), theme, actions);

    let row_aligned = div()
        .id(("msg-row-wrap", ix))
        .group(group_id)
        .flex()
        .items_end()
        .gap(px(8.0))
        .w_full()
        .when(!is_outgoing, |el| {
            el.child(if ctx.show_sender_avatar.is_active() {
                peer_avatar(
                    msg.sender.get(),
                    &msg.sender_name,
                    msg.avatar_bytes.as_deref(),
                    theme.scaled(MSG_PHOTO_SIZE),
                    PeerStatusDot::Offline,
                    AvatarWatchRing::Inactive,
                    theme,
                )
            } else {
                div()
                    .flex_none()
                    .w(theme.scaled_px(MSG_PHOTO_SIZE))
                    .h(px(1.0))
            })
        })
        .child(if is_outgoing {
            div()
                .flex()
                .flex_1()
                .items_end()
                .gap(px(6.0))
                .justify_end()
                .child(hover_trigger)
                .child(bubble)
        } else {
            div()
                .flex()
                .flex_1()
                .items_end()
                .gap(px(6.0))
                .justify_start()
                .child(bubble)
                .child(hover_trigger)
        });

    wrapper.child(row_aligned)
}

fn build_bubble_card(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let standalone_media = has_standalone_media_overlay(msg);
    let transparent_sticker_or_circle = standalone_media
        && msg.media.as_ref().is_some_and(|m| {
            matches!(
                m.kind,
                MediaAttachmentKind::Sticker | MediaAttachmentKind::VideoNote
            )
        });
    let (mut bubble_bg, border_col) = bubble_colors(msg, settings, ctx.selection, theme);
    if transparent_sticker_or_circle && !ctx.selection.is_active() {
        bubble_bg = with_alpha(bubble_bg, 0.0);
    }

    let (horiz_pad, vert_pad) = if standalone_media {
        (3.0, 3.0)
    } else {
        (11.0, 7.0)
    };
    let radius = theme.bubble_radius.min(16.0);

    attach_bubble_context_menu(
        div()
            .id(("msg-bubble-card", ix))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .max_w(px(ctx.bubble_max_w))
            .px(px(horiz_pad))
            .py(px(vert_pad))
            .rounded(px(radius))
            .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
            .bg(bubble_bg)
            .when(
                msg.flags.contains(MsgFlags::DELETED) || ctx.selection.is_active(),
                |el| el.border_1().border_color(border_col),
            ),
        msg,
        settings,
        ctx,
        actions,
    )
    .when(
        msg.first_in_group && !is_outgoing && !standalone_media,
        |el| {
            el.child(
                div()
                    .text_color(theme.accent_hover)
                    .text_size(theme.scaled_px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(msg.sender_name.to_string()),
            )
        },
    )
    .when_some(msg.reply_preview.as_ref(), |el, reply_snip| {
        el.child(
            div()
                .flex()
                .items_center()
                .gap(theme.scaled_px(6.0))
                .pl(theme.scaled_px(8.0))
                .py(theme.scaled_px(2.0))
                .border_l_2()
                .border_color(theme.accent_hover)
                .text_color(theme.text_secondary)
                .text_size(theme.scaled_px(12.0))
                .truncate()
                .child(reply_snip.to_string()),
        )
    })
    .when_some(
        render_media_attachment(ix, msg, theme, actions),
        gpui::ParentElement::child,
    )
    .when(!standalone_media, |el| {
        el.child(render_rich_entities_and_body(
            ix,
            msg,
            ctx.spoiler_revealed,
            settings,
            theme,
            actions,
        ))
    })
    .when_some(msg.translated_text.as_ref(), |el, translated| {
        el.child(
            div()
                .pt(px(4.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(format!("🌐 {translated}")),
        )
    })
    .when(!msg.reactions.is_empty(), |el| {
        el.child(render_reactions(&msg.reactions, theme))
    })
    .when(!standalone_media, |el| {
        el.child(render_bubble_footer(ix, msg, settings, theme, actions))
    })
}

fn bubble_colors(
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    selection: ActiveFlag,
    theme: &LuxuryTheme,
) -> (gpui::Rgba, gpui::Rgba) {
    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let is_deleted = msg.flags.contains(MsgFlags::DELETED);
    let base_bubble = if is_outgoing {
        theme.bubble_out
    } else {
        theme.bubble_in
    };
    let semi_transparent =
        is_deleted && settings.spy.contains(SpyToggles::SEMI_TRANSPARENT_DELETED);
    let bubble_bg = if selection.is_active() {
        with_alpha(theme.accent, 0.36)
    } else if semi_transparent {
        with_alpha(base_bubble, 0.58)
    } else {
        base_bubble
    };
    let border_col = if is_deleted {
        theme.danger
    } else if selection.is_active() {
        theme.accent_hover
    } else {
        theme.border_subtle
    };
    (bubble_bg, border_col)
}

fn attach_bubble_context_menu(
    card: gpui::Stateful<Div>,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let is_deleted = msg.flags.contains(MsgFlags::DELETED);
    let bypass_copy = settings.spy.contains(SpyToggles::BYPASS_COPY_PROTECTION);
    let msg_id = msg.id;
    let body_copy = msg.text.to_string();
    let open_ctx = Rc::clone(&actions.on_open_context_menu);
    let out_flag = if is_outgoing {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let can_copy = if !is_deleted || bypass_copy {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };

    card.on_mouse_down(MouseButton::Right, move |ev, window, cx| {
        cx.stop_propagation();
        open_ctx(
            ContextMenuState {
                target: ContextMenuTarget::Message {
                    msg_id,
                    peer: msg_id.peer,
                    text: body_copy.clone(),
                    is_outgoing: out_flag,
                    is_saved_messages: ctx.is_saved_messages,
                    can_copy,
                },
                position_x: f32::from(ev.position.x),
                position_y: f32::from(ev.position.y),
                show_saved_submenu: ToggleState::Disabled,
            },
            window,
            cx,
        );
    })
}

fn render_reactions(reactions: &[ReactionCount], theme: &LuxuryTheme) -> Div {
    let mut row = div().flex().items_center().gap(px(4.0)).flex_wrap();
    for reaction in reactions {
        let (bg, fg) = if reaction.chosen_by_me {
            (with_alpha(theme.accent, 0.35), gpui::rgba(0xFFFF_FFFF))
        } else {
            (with_alpha(theme.window_bg, 0.45), theme.text_primary)
        };
        row = row.child(pill_badge(
            SharedString::from(format!("{} {}", reaction.emoji, reaction.count)),
            bg,
            fg,
        ));
    }
    row
}

fn render_bubble_footer(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let icons_only = settings
        .general
        .contains(GeneralToggles::REPLACE_BOTTOM_INFO_WITH_ICONS);
    let msg_id = msg.id;
    let on_edits_drawer = Rc::clone(&actions.on_open_inspector);
    let outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let time_fg = if outgoing {
        with_alpha(gpui::rgba(0xFFFF_FFFF), 0.65)
    } else {
        theme.text_muted
    };

    let mut meta = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(5.0))
        .pt(px(1.0));
    if msg.flags.contains(MsgFlags::DELETED) {
        meta = meta.child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .px(px(5.0))
                .py(px(1.0))
                .rounded_full()
                .bg(with_alpha(theme.danger, 0.2))
                .text_color(theme.danger)
                .text_size(px(10.0))
                .child(render_ui_icon(
                    UiIconRef::new(luxury_icons::TRASH_BIN, "🗑", 10.0),
                    theme.danger,
                ))
                .when(!icons_only, |el| {
                    el.child(settings.deleted_mark.to_string())
                }),
        );
    }
    if msg.flags.contains(MsgFlags::VIEW_ONCE) {
        meta = meta.child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .px(px(5.0))
                .py(px(1.0))
                .rounded_full()
                .bg(with_alpha(theme.accent, 0.2))
                .text_color(theme.accent_hover)
                .text_size(px(10.0))
                .child(render_ui_icon(
                    UiIconRef::new(luxury_icons::BURNT, "🔥", 10.0),
                    theme.accent_hover,
                ))
                .child("saved"),
        );
    }
    if msg.flags.contains(MsgFlags::SILENT) {
        meta = meta.child(render_ui_icon(
            UiIconRef::new(common_icons::MUTE_SVG, "🔇", 10.0),
            time_fg,
        ));
    }
    if msg.flags.contains(MsgFlags::EDITED) {
        let label = if icons_only {
            format!("✎{}", msg.revision_count.max(1))
        } else {
            format!("{} ({})", settings.edited_mark, msg.revision_count.max(1))
        };
        meta = meta.child(
            div()
                .id(("msg-edits-badge", ix))
                .cursor_pointer()
                .text_color(time_fg)
                .text_size(px(10.5))
                .on_click(move |_, window, cx| {
                    on_edits_drawer(InspectorTab::EditsHistory, Some(msg_id), window, cx);
                })
                .child(label),
        );
    }
    meta = meta.child(
        div()
            .text_color(time_fg)
            .text_size(px(10.5))
            .child(msg.time_label.to_string()),
    );
    if outgoing {
        meta = meta.child(render_ui_icon(
            UiIconRef::new(common_icons::CHECKS, "✓✓", 11.0),
            theme.read_tick,
        ));
    }
    meta
}
