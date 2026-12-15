//! Virtualized resizable chat dialog list using GPUI `uniform_list`.

use core::fmt;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, UniformListScrollHandle, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use luxurygram_design_tokens::{DIALOGS_PHOTO_SIZE, DIALOGS_ROW_HEIGHT, SQUIRCLE_CORNER_SMOOTHING};
use luxurygram_domain::settings::{GeneralToggles, SpyToggles};
use luxurygram_domain::{
    CoreCommand, DialogRowFlags, DialogRowSnapshot, PeerId, PeerKind, ToggleState, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, format_compact_counter, lookup};

use crate::callbacks::{
    ActiveFlag, CommandCallback, UiMouseCallback, UiValueCallback, UiVoidCallback,
};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, pill_badge, squircle_avatar};
use crate::dialogs_header::render_dialogs_header;
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CounterVisibility {
    Shown,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamerPrivacy {
    Normal,
    Redacted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DialogRowContext {
    selection: ActiveFlag,
    counters: CounterVisibility,
    privacy: StreamerPrivacy,
    is_hidden: ToggleState,
}

/// Interactive callbacks wired from [`render_dialogs_column`].
#[derive(Clone)]
pub struct DialogsActions {
    /// Emits `CoreCommand::SelectChat` or `CoreCommand::Search`.
    pub on_command: CommandCallback,
    /// Begins horizontal drag resizing of the dialog list column.
    pub on_start_resize: UiMouseCallback,
    /// Cleans or resets active search query.
    pub on_clear_search: UiVoidCallback,
    /// Opens the floating right-click dialog context menu.
    pub on_open_context_menu: UiValueCallback<ContextMenuState>,
    /// Opens modal overlays (`HiddenVault`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
}

impl fmt::Debug for DialogsActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogsActions").finish_non_exhaustive()
    }
}

/// Renders the resizable dialog column with search input, `uniform_list`, and resize splitter.
#[must_use]
pub fn render_dialogs_column(
    snapshot: &UiSnapshot,
    locale: Locale,
    column_width_px: f32,
    search_input: &Entity<LuxuryTextInput>,
    scroll_handle: &UniformListScrollHandle,
    theme: &LuxuryTheme,
    actions: &DialogsActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let counters = if settings
        .general
        .contains(GeneralToggles::HIDE_NOTIFICATION_COUNTERS)
    {
        CounterVisibility::Hidden
    } else {
        CounterVisibility::Shown
    };
    let privacy = if settings.spy.contains(SpyToggles::STREAMER_MODE) {
        StreamerPrivacy::Redacted
    } else {
        StreamerPrivacy::Normal
    };

    let list_body = build_virtualized_dialog_list(
        snapshot,
        counters,
        privacy,
        locale,
        scroll_handle,
        theme,
        actions,
    );

    let on_resize = Rc::clone(&actions.on_start_resize);
    let splitter = div()
        .id("dialogs-column-splitter")
        .cursor_col_resize()
        .w(px(5.0))
        .h_full()
        .bg(with_alpha(theme.border_subtle, 0.5))
        .hover(|s| s.bg(theme.accent))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_resize(ev, window, cx);
        });

    let column = div()
        .flex()
        .flex_none()
        .flex_col()
        .w(px(column_width_px.clamp(260.0, 540.0)))
        .h_full()
        .bg(theme.sidebar_bg)
        .child(render_dialogs_header(
            snapshot,
            locale,
            search_input,
            theme,
            actions,
        ))
        .child(
            div()
                .flex()
                .flex_1()
                .w_full()
                .overflow_hidden()
                .child(list_body),
        );

    div()
        .flex()
        .flex_none()
        .h_full()
        .child(column)
        .child(splitter)
}

fn build_virtualized_dialog_list(
    snapshot: &UiSnapshot,
    counters: CounterVisibility,
    privacy: StreamerPrivacy,
    locale: Locale,
    scroll_handle: &UniformListScrollHandle,
    theme: &LuxuryTheme,
    actions: &DialogsActions,
) -> gpui::AnyElement {
    let hidden_chats = &snapshot.control_center.settings.hidden_chats;
    let dialogs: Arc<[DialogRowSnapshot]> =
        if snapshot.hidden_entries_revealed || hidden_chats.is_empty() {
            Arc::clone(&snapshot.dialogs)
        } else {
            snapshot
                .dialogs
                .iter()
                .filter(|row| !hidden_chats.contains(&row.peer))
                .cloned()
                .collect::<Vec<_>>()
                .into()
        };
    let count = dialogs.len();
    if count == 0 {
        return div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p(px(20.0))
            .text_color(theme.text_muted)
            .text_size(px(13.0))
            .child(if snapshot.active_folder_id == 0 {
                lookup(locale, LangKey::ChatNoChats)
            } else {
                lookup(locale, LangKey::ChatNoChatsInFolder)
            })
            .into_any_element();
    }

    let active_chat = snapshot.active_chat;
    let active_topic = snapshot.active_topic;
    let hidden_ids: Arc<[PeerId]> = hidden_chats.iter().copied().collect();
    let theme_clone = theme.clone();
    let emit_select = Rc::clone(&actions.on_command);
    let open_menu = Rc::clone(&actions.on_open_context_menu);

    uniform_list(
        "luxurygram-dialog-list",
        count,
        move |range: Range<usize>, _, _| {
            let mut rows = Vec::with_capacity(range.len());
            for ix in range {
                if let Some(row) = dialogs.get(ix) {
                    let is_hidden = if hidden_ids.contains(&row.peer) {
                        ToggleState::Enabled
                    } else {
                        ToggleState::Disabled
                    };
                    let row_ctx = DialogRowContext {
                        selection: ActiveFlag::from(
                            active_chat == Some(row.peer) && active_topic == row.topic,
                        ),
                        counters,
                        privacy,
                        is_hidden,
                    };
                    rows.push(render_dialog_row(
                        ix,
                        row,
                        row_ctx,
                        &theme_clone,
                        &emit_select,
                        &open_menu,
                    ));
                }
            }
            rows
        },
    )
    .track_scroll(scroll_handle)
    .size_full()
    .into_any_element()
}

fn render_dialog_row(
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
    let is_pinned = if row.flags.contains(DialogRowFlags::PINNED) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let is_muted = if row.flags.contains(DialogRowFlags::MUTED) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let is_watched = if row.flags.contains(DialogRowFlags::WATCHED) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let is_hidden = row_ctx.is_hidden;
    let row_bg = if row_ctx.selection.is_active() {
        theme.accent_subtle
    } else {
        with_alpha(theme.surface_card, 0.0)
    };
    let hover_bg = if row_ctx.selection.is_active() {
        theme.accent_subtle
    } else {
        theme.surface_card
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
    let (preview_str, preview_color) = format_dialog_preview(row, row_ctx.privacy, theme);

    div()
        .id(("dialog-row", ix))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .h(px(DIALOGS_ROW_HEIGHT))
        .px(px(10.0))
        .py(px(8.0))
        .bg(row_bg)
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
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
                        is_hidden,
                    },
                    position_x: f32::from(ev.position.x),
                    position_y: f32::from(ev.position.y),
                    show_saved_submenu: ToggleState::Disabled,
                },
                window,
                cx,
            );
        })
        .child(squircle_avatar(
            row.peer.get(),
            &row.title,
            DIALOGS_PHOTO_SIZE,
            presence,
            watch_ring,
            theme,
        ))
        .child(render_dialog_row_text(
            row,
            preview_str,
            preview_color,
            row_ctx.counters,
            theme,
        ))
}

fn format_dialog_preview(
    row: &DialogRowSnapshot,
    privacy: StreamerPrivacy,
    theme: &LuxuryTheme,
) -> (SharedString, gpui::Rgba) {
    if privacy == StreamerPrivacy::Redacted {
        return (SharedString::from("••••••••••••"), theme.text_secondary);
    }
    if let Some(action) = &row.action_label {
        let color = if action.starts_with("Draft") {
            gpui::rgb(0x00DD_4B39)
        } else {
            theme.accent
        };
        return (SharedString::from(action.to_string()), color);
    }
    (
        SharedString::from(row.preview.to_string()),
        theme.text_secondary,
    )
}

fn render_dialog_row_text(
    row: &DialogRowSnapshot,
    preview_str: SharedString,
    preview_color: gpui::Rgba,
    counters: CounterVisibility,
    theme: &LuxuryTheme,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .overflow_hidden()
        .gap(px(3.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .flex_1()
                        .overflow_hidden()
                        .text_color(theme.text_primary)
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(row.peer.kind() == PeerKind::ChannelOrSupergroup, |el| {
                            el.child(render_ui_icon(
                                UiIconRef::new(luxury_icons::CHANNEL, "📢", 12.0),
                                theme.text_muted,
                            ))
                        })
                        .child(row.title.to_string())
                        .when(row.flags.contains(DialogRowFlags::MUTED), |el| {
                            el.child(render_ui_icon(
                                UiIconRef::new(common_icons::MUTE_SVG, "M", 11.0),
                                theme.text_muted,
                            ))
                        }),
                )
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.0))
                        .child(row.time_label.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_color(preview_color)
                        .text_size(px(12.0))
                        .child(preview_str),
                )
                .child(render_dialog_badges(row, counters, theme)),
        )
}

fn render_dialog_badges(
    row: &DialogRowSnapshot,
    counters: CounterVisibility,
    theme: &LuxuryTheme,
) -> Div {
    let muted = row.flags.contains(DialogRowFlags::MUTED);
    let pill_bg = if muted {
        theme.surface_elevated
    } else {
        theme.accent
    };
    let pill_text = if muted {
        theme.text_secondary
    } else {
        gpui::rgba(0x1111_16FF)
    };

    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .when(row.flags.contains(DialogRowFlags::PINNED), |el| {
            el.child(render_ui_icon(
                UiIconRef::new(common_icons::PIN, "📌", 11.0),
                theme.gold_badge,
            ))
        })
        .when(
            counters == CounterVisibility::Shown && row.unread_mentions > 0,
            |el| el.child(pill_badge("@", theme.gold_badge, gpui::rgba(0x1111_16FF))),
        )
        .when(
            counters == CounterVisibility::Shown && row.unread_count > 0,
            |el| {
                let formatted = format_compact_counter(u64::from(row.unread_count));
                el.child(pill_badge(
                    SharedString::from(formatted.as_str()),
                    pill_bg,
                    pill_text,
                ))
            },
        )
}
