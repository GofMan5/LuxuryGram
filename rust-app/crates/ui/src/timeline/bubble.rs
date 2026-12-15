//! Message bubble layout, multiline text paragraphs, entity checks, Anti-Recall
//! badges, reactions, and inline quick actions.

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, FontWeight, InteractiveElement, MouseButton, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::models::ReactionCount;
use luxurygram_domain::settings::{GeneralToggles, LuxurySettings, SpyToggles};
use luxurygram_domain::{CoreCommand, MessageRowSnapshot, MsgFlags, ToggleState};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::TimelineActions;
use super::bubble_entities::render_rich_entities_and_body;
use super::bubble_media::render_media_attachment;
use crate::callbacks::ActiveFlag;
use crate::components::widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, action_pill, pill_badge, squircle_avatar,
};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::InspectorTab;
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Debug, Clone, Copy)]
pub(super) struct BubbleRenderCtx {
    pub reveal_filtered: ToggleState,
    pub selection: ActiveFlag,
    pub spoiler_revealed: ActiveFlag,
    pub is_saved_messages: ToggleState,
    pub bubble_max_w: f32,
}

pub(super) fn render_message_item(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let mut wrapper = div().flex().flex_col().w_full().px(px(16.0)).py(px(3.0));

    if msg.show_date_header && !msg.date_label.is_empty() {
        wrapper = wrapper.child(div().flex().justify_center().py(px(8.0)).child(pill_badge(
            msg.date_label.to_string(),
            with_alpha(theme.surface_card, 0.9),
            theme.text_secondary,
        )));
    }

    if msg.flags.contains(MsgFlags::FILTERED) && !ctx.reveal_filtered.is_enabled() {
        return wrapper.child(div().flex().justify_center().py(px(4.0)).child(pill_badge(
            "Filtered by Regex rule",
            theme.surface_card,
            theme.text_muted,
        )));
    }

    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let bubble = build_bubble_card(ix, msg, settings, ctx, locale, theme, actions);

    let row_aligned = div()
        .flex()
        .items_end()
        .gap(px(8.0))
        .justify_between()
        .when(!is_outgoing && msg.first_in_group, |el| {
            el.child(squircle_avatar(
                msg.sender.get(),
                &msg.sender_name,
                30.0,
                PeerStatusDot::Offline,
                AvatarWatchRing::Inactive,
                theme,
            ))
        })
        .child(
            div()
                .flex()
                .flex_1()
                .when(is_outgoing, Styled::justify_end)
                .child(bubble),
        );

    wrapper.child(row_aligned)
}

fn build_bubble_card(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let (bubble_bg, border_col) = bubble_colors(msg, settings, ctx.selection, theme);
    attach_bubble_context_menu(
        div()
            .id(("msg-bubble-card", ix))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .max_w(px(ctx.bubble_max_w))
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(theme.bubble_radius))
            .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
            .bg(bubble_bg)
            .border_1()
            .border_color(border_col),
        msg,
        settings,
        ctx,
        actions,
    )
    .when(msg.first_in_group && !is_outgoing, |el| {
        el.child(
            div()
                .text_color(theme.gold_badge)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(msg.sender_name.to_string()),
        )
    })
    .when_some(msg.reply_preview.as_ref(), |el, reply_snip| {
        el.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .pl(px(8.0))
                .py(px(3.0))
                .border_l_2()
                .border_color(theme.accent)
                .text_color(theme.text_secondary)
                .text_size(px(11.5))
                .child(reply_snip.to_string()),
        )
    })
    .when_some(
        render_media_attachment(ix, msg, theme, actions),
        gpui::ParentElement::child,
    )
    .child(render_rich_entities_and_body(
        ix,
        msg,
        ctx.spoiler_revealed,
        settings,
        theme,
        actions,
    ))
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
    .child(render_bubble_footer(
        ix,
        msg,
        ctx.selection,
        settings,
        locale,
        theme,
        actions,
    ))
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
        theme.accent_subtle
    } else if semi_transparent {
        with_alpha(base_bubble, 0.58)
    } else {
        base_bubble
    };
    let border_col = if is_deleted {
        theme.danger
    } else if selection.is_active() {
        theme.accent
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
            (theme.accent_subtle, theme.accent)
        } else {
            (theme.surface_elevated, theme.text_secondary)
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
    selection: ActiveFlag,
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let meta = render_bubble_meta(ix, msg, settings, theme, actions);
    let quick_btns = render_bubble_quick_actions(ix, msg, selection, locale, theme, actions);

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .pt(px(2.0))
        .child(meta)
        .child(quick_btns)
}

fn render_bubble_meta(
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

    let mut meta = div().flex().items_center().gap(px(5.0));
    if msg.flags.contains(MsgFlags::DELETED) {
        meta = meta.child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .px(px(6.0))
                .py(px(1.5))
                .rounded(px(999.0))
                .bg(with_alpha(theme.danger, 0.2))
                .text_color(theme.danger)
                .text_size(px(10.5))
                .child(render_ui_icon(
                    UiIconRef::new(luxury_icons::TRASH_BIN, "🗑", 11.0),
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
                .px(px(6.0))
                .py(px(1.5))
                .rounded(px(999.0))
                .bg(with_alpha(theme.gold_badge, 0.2))
                .text_color(theme.gold_badge)
                .text_size(px(10.5))
                .child(render_ui_icon(
                    UiIconRef::new(luxury_icons::BURNT, "🔥", 11.0),
                    theme.gold_badge,
                ))
                .child("saved"),
        );
    }
    if msg.flags.contains(MsgFlags::SILENT) {
        meta = meta.child(render_ui_icon(
            UiIconRef::new(common_icons::MUTE_SVG, "M", 11.0),
            theme.text_muted,
        ));
    }
    if msg.flags.contains(MsgFlags::EDITED) {
        let label = if icons_only {
            format!("✎{}", msg.revision_count.max(1))
        } else {
            format!("{} ({})", settings.edited_mark, msg.revision_count.max(1))
        };
        meta = meta
            .child(render_ui_icon(
                UiIconRef::new(luxury_icons::EDITED, "✎", 11.0),
                theme.accent,
            ))
            .child(action_pill(
                ("msg-edits-badge", ix),
                label,
                ButtonVariant::Ghost,
                theme,
                move |_, window, cx| {
                    on_edits_drawer(InspectorTab::EditsHistory, Some(msg_id), window, cx);
                },
            ));
    }
    if msg.flags.contains(MsgFlags::OUTGOING) {
        meta = meta.child(render_ui_icon(
            UiIconRef::new(common_icons::CHECKS, "✓✓", 11.0),
            theme.accent,
        ));
    }
    meta.child(
        div()
            .text_color(theme.text_muted)
            .text_size(px(10.5))
            .child(msg.time_label.to_string()),
    )
}

fn render_bubble_quick_actions(
    ix: usize,
    msg: &MessageRowSnapshot,
    selection: ActiveFlag,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let msg_id = msg.id;
    let raw_msg_id = msg.id.msg;
    let reply_snip = CompactString::from(msg.text.chars().take(64).collect::<String>());
    let edit_text = msg.text.to_string();
    let copy_text = msg.text.to_string();

    let on_reply = Rc::clone(&actions.on_reply);
    let on_edit = Rc::clone(&actions.on_edit);
    let on_select = Rc::clone(&actions.on_toggle_select);
    let on_forward = Rc::clone(&actions.on_open_forward);
    let on_copy = Rc::clone(&actions.on_copy_clean_text);
    let on_clear_cache = Rc::clone(&actions.on_command);

    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .child(action_pill(
            ("msg-reply-btn", ix),
            "↩",
            ButtonVariant::Ghost,
            theme,
            move |_, window, cx| on_reply(raw_msg_id, reply_snip.clone(), window, cx),
        ))
        .child(action_pill(
            ("msg-copy-btn", ix),
            lookup(locale, LangKey::ActionCopy),
            ButtonVariant::Ghost,
            theme,
            move |_, window, cx| {
                on_copy(copy_text.clone(), window, cx);
            },
        ))
        .child(action_pill(
            ("msg-fwd-btn", ix),
            "⤴",
            ButtonVariant::Ghost,
            theme,
            move |_, window, cx| on_forward(vec![msg_id], window, cx),
        ))
        .child(action_pill(
            ("msg-sel-btn", ix),
            if selection.is_active() { "☑" } else { "☐" },
            if selection.is_active() {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            },
            theme,
            move |_, window, cx| on_select(msg_id, window, cx),
        ))
        .when(msg.flags.contains(MsgFlags::OUTGOING), |el| {
            el.child(action_pill(
                ("msg-edit-btn", ix),
                "✎",
                ButtonVariant::Ghost,
                theme,
                move |_, window, cx| on_edit(msg_id, edit_text.clone(), window, cx),
            ))
        })
        .when(msg.flags.contains(MsgFlags::HAS_MEDIA), |el| {
            el.child(action_pill(
                ("msg-clear-cache-btn", ix),
                "🧹 Cache",
                ButtonVariant::Ghost,
                theme,
                move |_, _, _| on_clear_cache(CoreCommand::ClearMessageMediaCache { id: msg_id }),
            ))
        })
}
