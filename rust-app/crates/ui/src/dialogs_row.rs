//! Single virtualized dialog row renderer with strict single-line overflow clamping,
//! live circular avatars, outgoing status ticks, unread badges, and compact folder tags.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, MouseButton, ParentElement, Rgba, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::DIALOGS_PHOTO_SIZE;
use luxurygram_domain::{CoreCommand, DialogRowFlags, DialogRowSnapshot, PeerKind, ToggleState};
use luxurygram_l10n::format_compact_counter;

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback};
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, peer_avatar};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::theme::{LuxuryTheme, with_alpha};

const TD_DIALOG_ROW_HEIGHT: f32 = 62.0;
const TD_DIALOG_TAG_ROW_HEIGHT: f32 = 72.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CounterVisibility {
    Shown,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamerPrivacy {
    Normal,
    Redacted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DialogRowContext {
    pub selection: ActiveFlag,
    pub counters: CounterVisibility,
    pub privacy: StreamerPrivacy,
    pub is_hidden: ToggleState,
}

pub(crate) fn render_dialog_row(
    ix: usize,
    row: &DialogRowSnapshot,
    row_ctx: DialogRowContext,
    theme: &LuxuryTheme,
    emit: &CommandCallback,
    on_open_menu: &UiValueCallback<ContextMenuState>,
) -> Stateful<Div> {
    let peer = row.peer;
    let topic = row.topic;
    let emit_click = Rc::clone(emit);
    let open_menu = Rc::clone(on_open_menu);
    let is_pinned = toggle_from_flag(row.flags, DialogRowFlags::PINNED);
    let is_muted = toggle_from_flag(row.flags, DialogRowFlags::MUTED);
    let is_watched = toggle_from_flag(row.flags, DialogRowFlags::WATCHED);
    let is_selected = row_ctx.selection.is_active();
    let row_bg = if is_selected {
        theme.accent_subtle
    } else {
        with_alpha(theme.sidebar_bg, 0.0)
    };
    let hover_bg = if is_selected {
        theme.accent_subtle
    } else {
        theme.row_hover
    };

    let presence = if row.flags.contains(DialogRowFlags::ONLINE) {
        PeerStatusDot::Online
    } else {
        PeerStatusDot::Offline
    };
    let watch_ring = if row.flags.contains(DialogRowFlags::WATCHED) {
        AvatarWatchRing::Watched
    } else {
        AvatarWatchRing::Inactive
    };
    let (preview_str, preview_color) = format_dialog_preview(row, row_ctx, theme);

    let row_height = if row.folder_tags.is_empty() {
        TD_DIALOG_ROW_HEIGHT
    } else {
        TD_DIALOG_TAG_ROW_HEIGHT
    };

    div()
        .id(("dialog-row", ix))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(theme.scaled_px(10.0))
        .w_full()
        .h(theme.scaled_px(row_height))
        .px(theme.scaled_px(10.0))
        .py(theme.scaled_px(6.0))
        .overflow_hidden()
        .bg(row_bg)
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, _, _| emit_click(CoreCommand::SelectChat { peer, topic }))
        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            open_menu(
                ContextMenuState {
                    target: ContextMenuTarget::Dialog {
                        peer,
                        topic,
                        is_pinned,
                        is_muted,
                        is_watched,
                        is_hidden: row_ctx.is_hidden,
                    },
                    position_x: f32::from(ev.position.x),
                    position_y: f32::from(ev.position.y),
                    show_saved_submenu: ToggleState::Disabled,
                },
                window,
                cx,
            );
        })
        .child(peer_avatar(
            row.peer.get(),
            &row.title,
            row.avatar_bytes.as_deref(),
            theme.scaled(DIALOGS_PHOTO_SIZE),
            presence,
            watch_ring,
            theme,
        ))
        .child(render_dialog_row_text(
            row,
            preview_str,
            preview_color,
            row_ctx,
            theme,
        ))
}

const fn toggle_from_flag(flags: DialogRowFlags, flag: DialogRowFlags) -> ToggleState {
    if flags.contains(flag) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    }
}

fn sanitize_single_line(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(144));
    let mut prev_space = false;
    for ch in raw.chars().take(160) {
        let mapped = if matches!(ch, '\r' | '\n' | '\t') {
            ' '
        } else {
            ch
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    out.trim().to_owned()
}

fn format_dialog_preview(
    row: &DialogRowSnapshot,
    row_ctx: DialogRowContext,
    theme: &LuxuryTheme,
) -> (SharedString, Rgba) {
    let selected = row_ctx.selection.is_active();
    if row_ctx.privacy == StreamerPrivacy::Redacted {
        return (
            SharedString::from("••••••••••••"),
            if selected {
                gpui::rgba(0xE8F1_FAFF)
            } else {
                theme.text_secondary
            },
        );
    }
    if let Some(action) = &row.action_label {
        let color = if action.starts_with("Draft") || action.starts_with("Черновик") {
            gpui::rgb(0x00EC_3942)
        } else if selected {
            gpui::rgba(0xFFFF_FFFF)
        } else {
            theme.accent_hover
        };
        return (SharedString::from(sanitize_single_line(action)), color);
    }
    let clean = sanitize_single_line(&row.preview);
    let fg = if selected {
        gpui::rgba(0xDCE9_F5FF)
    } else {
        theme.text_secondary
    };
    (SharedString::from(clean), fg)
}

fn render_dialog_row_text(
    row: &DialogRowSnapshot,
    preview_str: SharedString,
    preview_color: Rgba,
    row_ctx: DialogRowContext,
    theme: &LuxuryTheme,
) -> Div {
    let selected = row_ctx.selection;
    let line1 = render_dialog_title_line(row, selected, theme);
    let line2 = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(preview_color)
                .text_size(theme.scaled_px(12.5))
                .child(preview_str),
        )
        .child(render_dialog_badges(row, row_ctx, theme));

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .justify_center()
        .gap(px(2.0))
        .child(line1)
        .child(line2)
        .when(!row.folder_tags.is_empty(), |el| {
            el.child(render_folder_tags_row(&row.folder_tags, selected))
        })
}

fn render_dialog_title_line(
    row: &DialogRowSnapshot,
    selection: ActiveFlag,
    theme: &LuxuryTheme,
) -> Div {
    let selected = selection.is_active();
    let title_fg = if selected {
        gpui::rgba(0xFFFF_FFFF)
    } else {
        theme.text_primary
    };
    let time_fg = if selected {
        gpui::rgba(0xD8E6_F3FF)
    } else {
        theme.text_muted
    };
    let tick_fg = if selected {
        gpui::rgba(0xFFFF_FFFF)
    } else {
        theme.read_tick
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .when(row.peer.kind() == PeerKind::ChannelOrSupergroup, |el| {
                    el.child(render_ui_icon(
                        UiIconRef::new(luxury_icons::CHANNEL, "📢", 12.0),
                        if selected { title_fg } else { theme.text_muted },
                    ))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(title_fg)
                        .text_size(theme.scaled_px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(sanitize_single_line(&row.title)),
                )
                .when(row.flags.contains(DialogRowFlags::MUTED), |el| {
                    el.child(render_ui_icon(
                        UiIconRef::new(common_icons::MUTE_SVG, "🔇", 11.0),
                        if selected { time_fg } else { theme.text_muted },
                    ))
                }),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(3.0))
                .when(row.flags.contains(DialogRowFlags::LAST_OUT), |el| {
                    let check_icon = if row.flags.contains(DialogRowFlags::LAST_READ) {
                        UiIconRef::new(common_icons::CHECKS, "✓✓", 12.0)
                    } else {
                        UiIconRef::new(common_icons::CHECK_SENT, "✓", 12.0)
                    };
                    el.child(render_ui_icon(check_icon, tick_fg))
                })
                .child(
                    div()
                        .text_color(time_fg)
                        .text_size(theme.scaled_px(11.5))
                        .child(row.time_label.to_string()),
                ),
        )
}

fn render_folder_tags_row(
    tags: &[(compact_str::CompactString, Option<i32>)],
    selection: ActiveFlag,
) -> Div {
    let selected = selection.is_active();
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .h(px(15.0))
        .w_full()
        .overflow_hidden();
    for (title, color_id) in tags.iter().take(3) {
        let base_rgb = match color_id.unwrap_or(6) % 7 {
            0 => gpui::rgb(0x00CC_5A5A),
            1 => gpui::rgb(0x00D9_8A3B),
            2 => gpui::rgb(0x009B_6DE0),
            3 => gpui::rgb(0x004D_B868),
            4 => gpui::rgb(0x003D_B5C9),
            5 => gpui::rgb(0x00D6_5E96),
            _ => gpui::rgb(0x0052_88C1),
        };
        let (bg, fg) = if selected {
            (
                with_alpha(gpui::rgba(0xFFFF_FFFF), 0.16),
                gpui::rgba(0xFFFF_FFFF),
            )
        } else {
            (with_alpha(base_rgb, 0.14), base_rgb)
        };
        row = row.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(13.0))
                .px(px(5.0))
                .rounded(px(3.5))
                .bg(bg)
                .text_color(fg)
                .text_size(px(9.0))
                .font_weight(FontWeight::MEDIUM)
                .child(sanitize_single_line(title)),
        );
    }
    row
}

fn render_dialog_badges(
    row: &DialogRowSnapshot,
    row_ctx: DialogRowContext,
    theme: &LuxuryTheme,
) -> Div {
    let selected = row_ctx.selection.is_active();
    let muted = row.flags.contains(DialogRowFlags::MUTED);
    let (pill_bg, pill_text) = if selected {
        (gpui::rgba(0xFFFF_FFFF), theme.accent_subtle)
    } else if muted {
        (theme.unread_muted_bg, gpui::rgba(0xFFFF_FFFF))
    } else {
        (theme.accent, gpui::rgba(0xFFFF_FFFF))
    };
    let show_pin = row.flags.contains(DialogRowFlags::PINNED)
        && (row_ctx.counters == CounterVisibility::Hidden || row.unread_count == 0);

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .when(
            row_ctx.counters == CounterVisibility::Shown && row.unread_mentions > 0,
            |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded_full()
                        .bg(if selected {
                            gpui::rgba(0xFFFF_FFFF)
                        } else {
                            theme.accent
                        })
                        .text_color(if selected {
                            theme.accent_subtle
                        } else {
                            gpui::rgba(0xFFFF_FFFF)
                        })
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("@"),
                )
            },
        )
        .when(
            row_ctx.counters == CounterVisibility::Shown && row.unread_count > 0,
            |el| {
                let formatted = format_compact_counter(u64::from(row.unread_count));
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(18.0))
                        .h(px(18.0))
                        .px(px(5.0))
                        .rounded_full()
                        .bg(pill_bg)
                        .text_color(pill_text)
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(formatted.as_str())),
                )
            },
        )
        .when(show_pin, |el| {
            el.child(render_ui_icon(
                UiIconRef::new(common_icons::PIN, "📌", 12.0),
                if selected {
                    gpui::rgba(0xFFFF_FFFF)
                } else {
                    theme.text_muted
                },
            ))
        })
}
