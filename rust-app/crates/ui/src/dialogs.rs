//! Virtualized resizable `310px` tdesktop dialog list using GPUI `uniform_list`
//! with strict single-line overflow containment, live circular avatars, and folder tags.

use core::fmt;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Div, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    UniformListScrollHandle, div, px, uniform_list,
};
use luxurygram_domain::settings::{GeneralToggles, SpyToggles};
use luxurygram_domain::{DialogRowSnapshot, PeerId, ToggleState, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{
    ActiveFlag, CommandCallback, UiMouseCallback, UiValueCallback, UiVoidCallback,
};
use crate::components::text_input::LuxuryTextInput;
use crate::dialogs_header::render_dialogs_header;
use crate::dialogs_row::{CounterVisibility, DialogRowContext, StreamerPrivacy, render_dialog_row};
use crate::modal_state::ContextMenuState;
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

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
    /// Opens modal overlays (`HiddenVault`, `CommandPalette`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
}

impl fmt::Debug for DialogsActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogsActions").finish_non_exhaustive()
    }
}

/// Renders the resizable dialog column with search header, `uniform_list`, and splitter.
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
    let hover_accent = theme.accent;
    let splitter = div()
        .id("dialogs-column-splitter")
        .cursor_col_resize()
        .w(px(3.0))
        .h_full()
        .bg(with_alpha(theme.border_subtle, 0.0))
        .border_l_1()
        .border_color(theme.border_subtle)
        .hover(move |s| s.bg(with_alpha(hover_accent, 0.45)))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_resize(ev, window, cx);
        });

    let column = div()
        .flex()
        .flex_none()
        .flex_col()
        .w(px(theme
            .scaled(column_width_px.clamp(260.0, 540.0))
            .clamp(220.0, 640.0)))
        .h_full()
        .overflow_hidden()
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
