//! Clean 1:1 Telegram Desktop message bubble layout:
//! - Incoming sender circular `33px` avatars strictly in group/supergroup chats (no gutter in 1:1 DMs)
//! - Inline timestamp + read ticks for compact messages, top full-bleed media with caption padding
//! - Transparent frameless Stickers & Circular Video Notes (`kruzhok`)
//! - Two-line tinted Reply quotes matching Telegram Desktop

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
use super::bubble_entities::{
    render_rich_entities_and_body, render_spoiler_reveal_chip, supports_inline_compact_footer,
};
use super::bubble_hover::build_hover_side_trigger;
use super::bubble_media::{
    has_full_bleed_top_media, has_standalone_media_overlay, render_media_attachment,
};
use crate::callbacks::ActiveFlag;
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, peer_avatar, pill_badge};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::InspectorTab;
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MsgDirection {
    Incoming,
    Outgoing,
}

impl MsgDirection {
    pub(super) const fn from_flags(flags: MsgFlags) -> Self {
        if flags.contains(MsgFlags::OUTGOING) {
            Self::Outgoing
        } else {
            Self::Incoming
        }
    }

    pub(super) const fn is_outgoing(self) -> bool {
        matches!(self, Self::Outgoing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BubbleSurfaceMode {
    Framed,
    FullBleedTopMedia,
    StandaloneFrameless,
}

impl BubbleSurfaceMode {
    const fn is_full_bleed(self) -> bool {
        matches!(self, Self::FullBleedTopMedia)
    }

    const fn is_standalone(self) -> bool {
        matches!(self, Self::StandaloneFrameless)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct BubbleRenderCtx {
    pub reveal_filtered: ToggleState,
    pub selection: ActiveFlag,
    pub spoiler_revealed: ActiveFlag,
    pub show_avatar_column: ActiveFlag,
    pub show_sender_avatar: ActiveFlag,
    pub is_saved_messages: ToggleState,
    pub bubble_max_w: f32,
    pub is_active_player_track: ActiveFlag,
    pub player_is_playing: ActiveFlag,
    pub player_pos_secs: u32,
}

pub(super) fn render_message_item(
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let top_pad = if msg.first_in_group { 5.0 } else { 1.5 };
    let mut wrapper = div()
        .flex()
        .flex_col()
        .w_full()
        .px(theme.scaled_px(14.0))
        .pt(theme.scaled_px(top_pad))
        .pb(theme.scaled_px(1.5));

    if msg.show_date_header && !msg.date_label.is_empty() {
        wrapper = wrapper.child(
            div()
                .flex()
                .justify_center()
                .py(theme.scaled_px(7.0))
                .child(pill_badge(
                    msg.date_label.to_string(),
                    with_alpha(theme.sidebar_bg, 0.85),
                    theme.text_primary,
                )),
        );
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
        .gap(theme.scaled_px(8.0))
        .w_full()
        .when(!is_outgoing && ctx.show_avatar_column.is_active(), |el| {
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
    let dir = MsgDirection::from_flags(msg.flags);
    let standalone_media = has_standalone_media_overlay(msg);
    let full_bleed_top = has_full_bleed_top_media(msg);
    let surface_mode = if standalone_media {
        BubbleSurfaceMode::StandaloneFrameless
    } else if full_bleed_top {
        BubbleSurfaceMode::FullBleedTopMedia
    } else {
        BubbleSurfaceMode::Framed
    };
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

    let (horiz_pad, vert_pad) =
        if transparent_sticker_or_circle || standalone_media || full_bleed_top {
            (0.0, 0.0)
        } else {
            (theme.scaled(12.0), theme.scaled(7.0))
        };
    let radius = theme.bubble_radius.min(16.0);

    let card = attach_bubble_context_menu(
        div()
            .id(("msg-bubble-card", ix))
            .flex()
            .flex_col()
            .gap(theme.scaled_px(3.0))
            .max_w(px(ctx.bubble_max_w))
            .px(px(horiz_pad))
            .py(px(vert_pad))
            .rounded(px(radius))
            .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
            .overflow_hidden()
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
        ctx.show_avatar_column.is_active()
            && msg.first_in_group
            && !dir.is_outgoing()
            && !standalone_media,
        |el| {
            el.child(apply_bleed_pad(
                div()
                    .when(surface_mode.is_full_bleed(), |d| d.pt(theme.scaled_px(6.0)))
                    .text_color(theme.accent_hover)
                    .text_size(theme.scaled_px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(msg.sender_name.to_string()),
                surface_mode,
                theme,
            ))
        },
    )
    .when_some(msg.reply_preview.as_ref(), |el, reply_snip| {
        el.child(render_reply_quote(reply_snip.as_str(), dir, theme))
    })
    .when_some(
        render_media_attachment(ix, msg, ctx, theme, actions),
        ParentElement::child,
    );

    append_bubble_body_and_footer(
        card,
        ix,
        msg,
        settings,
        ctx,
        dir,
        surface_mode,
        theme,
        actions,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "composes compact inline vs full captioned message body, reactions, and footer"
)]
fn append_bubble_body_and_footer(
    mut card: gpui::Stateful<Div>,
    ix: usize,
    msg: &MessageRowSnapshot,
    settings: &LuxurySettings,
    ctx: BubbleRenderCtx,
    dir: MsgDirection,
    surface_mode: BubbleSurfaceMode,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    if supports_inline_compact_footer(msg) {
        return card.child(
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap(theme.scaled_px(10.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(13.5))
                        .child(msg.text.to_string()),
                )
                .child(render_bubble_footer(ix, msg, settings, theme, actions)),
        );
    }

    if surface_mode.is_standalone() {
        return card;
    }

    let spoiler_chip = render_spoiler_reveal_chip(ix, msg, ctx.spoiler_revealed, theme, actions);
    let has_body = !msg.text.is_empty() || !msg.entities.is_empty();
    if has_body || spoiler_chip.is_some() {
        let mut body_wrap = div()
            .flex()
            .flex_col()
            .gap(theme.scaled_px(4.0))
            .when(surface_mode.is_full_bleed(), |d| d.pt(theme.scaled_px(6.0)));
        if has_body {
            body_wrap = body_wrap.child(render_rich_entities_and_body(
                ix,
                msg,
                ctx.spoiler_revealed,
                settings,
                theme,
                actions,
            ));
        }
        if let Some(chip) = spoiler_chip {
            body_wrap = body_wrap.child(chip);
        }
        card = card.child(apply_bleed_pad(body_wrap, surface_mode, theme));
    }

    if let Some(translated) = msg.translated_text.as_ref() {
        card = card.child(apply_bleed_pad(
            div()
                .pt(px(4.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .text_color(theme.text_secondary)
                .text_size(theme.scaled_px(12.0))
                .child(format!("🌐 {translated}")),
            surface_mode,
            theme,
        ));
    }
    if !msg.reactions.is_empty() {
        card = card.child(apply_bleed_pad(
            render_reactions(&msg.reactions, dir, theme),
            surface_mode,
            theme,
        ));
    }
    card.child(apply_bleed_pad(
        div()
            .when(surface_mode.is_full_bleed(), |d| d.pb(theme.scaled_px(6.0)))
            .child(render_bubble_footer(ix, msg, settings, theme, actions)),
        surface_mode,
        theme,
    ))
}

fn apply_bleed_pad(el: Div, surface_mode: BubbleSurfaceMode, theme: &LuxuryTheme) -> Div {
    if surface_mode.is_full_bleed() {
        el.px(theme.scaled_px(12.0))
    } else {
        el
    }
}

fn render_reply_quote(reply_snip: &str, dir: MsgDirection, theme: &LuxuryTheme) -> Div {
    let accent = if dir.is_outgoing() {
        gpui::rgba(0x9FD2_FFFF)
    } else {
        theme.accent_hover
    };
    let bg = if dir.is_outgoing() {
        with_alpha(gpui::rgba(0xFFFF_FFFF), 0.12)
    } else {
        with_alpha(theme.accent, 0.12)
    };
    let (header_line, snippet_line) = if let Some((author, rest)) = reply_snip.split_once(':')
        && !author.trim().is_empty()
        && author.chars().count() <= 28
        && !rest.trim().is_empty()
    {
        (author.trim(), rest.trim())
    } else {
        ("Reply", reply_snip.trim())
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .px(theme.scaled_px(8.0))
        .py(theme.scaled_px(4.0))
        .rounded(px(5.0))
        .border_l_2()
        .border_color(accent)
        .bg(bg)
        .child(
            div()
                .text_color(accent)
                .text_size(theme.scaled_px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(header_line.to_owned()),
        )
        .child(
            div()
                .text_color(with_alpha(theme.text_primary, 0.88))
                .text_size(theme.scaled_px(12.0))
                .truncate()
                .child(snippet_line.to_owned()),
        )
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

fn render_reactions(reactions: &[ReactionCount], dir: MsgDirection, theme: &LuxuryTheme) -> Div {
    let mut row = div().flex().items_center().gap(px(4.0)).flex_wrap();
    for reaction in reactions {
        let (bg, fg) = if reaction.chosen_by_me {
            (with_alpha(theme.accent, 0.38), gpui::rgba(0xFFFF_FFFF))
        } else if dir.is_outgoing() {
            (
                with_alpha(gpui::rgba(0xFFFF_FFFF), 0.14),
                gpui::rgba(0xFFFF_FFFF),
            )
        } else {
            (with_alpha(theme.window_bg, 0.50), theme.text_primary)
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
        gpui::rgba(theme.tokens.msg_out_date_fg)
    } else {
        gpui::rgba(theme.tokens.msg_in_date_fg)
    };

    let mut meta = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .gap(px(4.0));
    if msg.flags.contains(MsgFlags::DELETED) {
        meta = meta.child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .px(px(5.0))
                .py(px(1.0))
                .rounded_full()
                .bg(with_alpha(theme.danger, 0.18))
                .text_color(theme.danger)
                .text_size(theme.scaled_px(10.0))
                .child(render_ui_icon(
                    UiIconRef::new(luxury_icons::TRASH_BIN, "🗑", theme.scaled(10.0)),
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
                .text_size(theme.scaled_px(10.0))
                .child(render_ui_icon(
                    UiIconRef::new(luxury_icons::BURNT, "🔥", theme.scaled(10.0)),
                    theme.accent_hover,
                ))
                .child("saved"),
        );
    }
    if msg.flags.contains(MsgFlags::SILENT) {
        meta = meta.child(render_ui_icon(
            UiIconRef::new(common_icons::MUTE_SVG, "🔇", theme.scaled(10.0)),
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
                .text_size(theme.scaled_px(10.5))
                .on_click(move |_, window, cx| {
                    on_edits_drawer(InspectorTab::EditsHistory, Some(msg_id), window, cx);
                })
                .child(label),
        );
    }
    meta = meta.child(
        div()
            .text_color(time_fg)
            .text_size(theme.scaled_px(10.5))
            .child(msg.time_label.to_string()),
    );
    if outgoing {
        let check_icon = if msg.flags.contains(MsgFlags::READ) {
            UiIconRef::new(common_icons::CHECKS, "✓✓", theme.scaled(12.0))
        } else {
            UiIconRef::new(common_icons::CHECK_SENT, "✓", theme.scaled(12.0))
        };
        meta = meta.child(render_ui_icon(check_icon, time_fg));
    }
    meta
}
