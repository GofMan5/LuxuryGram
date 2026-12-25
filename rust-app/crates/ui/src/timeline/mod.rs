//! Fluid chat stage: `56px` glassmorphic header, floating pinned bar, virtualized `list()`
//! timeline (`ListAlignment::Bottom` + `FollowMode::Tail`), selection bar, and Forward modal.

mod bubble;
mod bubble_entities;
mod bubble_hover;
mod bubble_media;
mod header;
mod mini_player;
mod selection_bar;

use core::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use compact_str::CompactString;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Div, FontWeight, InteractiveElement,
    IntoElement, ListState, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    Window, div, ease_out_quint, list, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::{
    ForwardAttribution, FullMsgId, MessageRowSnapshot, MsgFlags, MsgId, PeerId, PeerKind,
    ToggleState, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::tooltips::build_hover_tooltip;
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modal_state::ContextMenuState;
use crate::state::{ActiveOverlay, ComposerDraftState, InspectorTab};
use crate::theme::{LuxuryTheme, MotionSetting, with_alpha};

use bubble::{BubbleRenderCtx, render_message_item};
use header::render_chat_header;
pub use selection_bar::render_forward_modal;
use selection_bar::render_selection_bar;

/// Callback starting reply mode for a timeline message.
pub type ReplyCallback = Rc<dyn Fn(MsgId, CompactString, &mut Window, &mut App)>;
/// Callback starting edit mode for an outgoing timeline message.
pub type EditCallback = Rc<dyn Fn(FullMsgId, String, &mut Window, &mut App)>;
/// Callback focusing the right inspector drawer at `InspectorTab` and optional message.
pub type OpenInspectorCallback = Rc<dyn Fn(InspectorTab, Option<FullMsgId>, &mut Window, &mut App)>;
/// Callback confirming message forwarding with target peer and attribution policy.
pub type ConfirmForwardCallback = Rc<dyn Fn(PeerId, ForwardAttribution, &mut Window, &mut App)>;
/// Lightweight counter update emitted as rows are rendered.
pub type VisibleCountCallback = Rc<dyn Fn(usize)>;

/// Interactive callbacks emitted by [`render_timeline_stage`].
#[derive(Clone)]
pub struct TimelineActions {
    /// Emits [`luxurygram_domain::CoreCommand`] payloads directly to `crates/core`.
    pub on_command: CommandCallback,
    /// Starts replying to a message in the composer.
    pub on_reply: ReplyCallback,
    /// Starts editing an outgoing message in the composer.
    pub on_edit: EditCallback,
    /// Opens or focuses the right inspector drawer at `InspectorTab`.
    pub on_open_inspector: OpenInspectorCallback,
    /// Toggles multi-selection on a message ID.
    pub on_toggle_select: UiValueCallback<FullMsgId>,
    /// Clears multi-selection.
    pub on_clear_selection: UiVoidCallback,
    /// Opens the Forward attribution modal for `ids`.
    pub on_open_forward: UiValueCallback<Vec<FullMsgId>>,
    /// Toggles revealing regex-filtered messages in the active chat.
    pub on_toggle_reveal_filtered: UiVoidCallback,
    /// Copies sanitized text (`strip_tracking_params` aware) and shows a toast.
    pub on_copy_clean_text: UiValueCallback<String>,
    /// Opens modal overlays (`MediaViewer`, `ExpandedPlayer`, `MessageShot`, `MessageDetails`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Opens floating right-click message context menu.
    pub on_open_context_menu: UiValueCallback<ContextMenuState>,
    /// Toggles spoiler reveal state for `msg_id`.
    pub on_toggle_spoiler: UiValueCallback<FullMsgId>,
    /// Extends current multi-selection across messages between min & max selected items (`Issue #6`).
    pub on_select_between: UiVoidCallback,
    /// Toggles master Ghost Mode from the floating chat-stage button.
    pub on_toggle_ghost: UiVoidCallback,
    /// Reports each rendered row index `ix` from GPUI `list()` for live viewport telemetry.
    pub on_report_visible_count: VisibleCountCallback,
}

impl fmt::Debug for TimelineActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimelineActions").finish_non_exhaustive()
    }
}

/// Interactive callbacks for [`render_forward_modal`].
#[derive(Clone)]
pub struct ForwardModalActions {
    /// Updates the selected [`ForwardAttribution`] mode.
    pub on_select_attribution: UiValueCallback<ForwardAttribution>,
    /// Confirms forwarding selected messages to the target peer.
    pub on_confirm: ConfirmForwardCallback,
    /// Dismisses the forward attribution modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for ForwardModalActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ForwardModalActions")
            .finish_non_exhaustive()
    }
}

/// Renders the complete chat timeline column above the composer (or empty landing placeholder).
#[must_use]
pub fn render_timeline_stage(
    snapshot: &UiSnapshot,
    list_state: &ListState,
    draft: &ComposerDraftState,
    reveal_filtered: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let Some(active_peer) = snapshot.active_chat else {
        return render_empty_stage(locale, theme);
    };

    let dialog = snapshot.dialogs.iter().find(|d| d.peer == active_peer);
    let chat_header = render_chat_header(
        snapshot,
        dialog,
        reveal_filtered,
        list_state,
        locale,
        theme,
        actions,
    );
    let pinned_strip = render_pinned_strip(&snapshot.messages, list_state, locale, theme, actions);
    let feed = build_virtualized_feed(
        snapshot,
        list_state,
        draft,
        reveal_filtered,
        locale,
        theme,
        actions,
    );
    let ghost_fab = build_ghost_mode_fab(snapshot, locale, theme, &actions.on_toggle_ghost);
    let scroll_fab = build_scroll_to_bottom_fab(list_state, theme);
    let selection_bar = render_selection_bar(snapshot, draft, active_peer, locale, theme, actions);

    div()
        .relative()
        .flex()
        .flex_1()
        .flex_col()
        .h_full()
        .overflow_hidden()
        .bg(theme.window_bg)
        .child(chat_header)
        .when_some(pinned_strip, ParentElement::child)
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .overflow_hidden()
                .child(feed)
                .child(ghost_fab)
                .when_some(scroll_fab, ParentElement::child),
        )
        .when_some(selection_bar, ParentElement::child)
}

fn build_virtualized_feed(
    snapshot: &UiSnapshot,
    list_state: &ListState,
    draft: &ComposerDraftState,
    reveal_filtered: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> AnyElement {
    let messages = Arc::clone(&snapshot.messages);
    let total_rows = messages.len();
    if total_rows == 0 {
        return div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .text_color(theme.text_muted)
            .text_size(px(13.5))
            .child(lookup(locale, LangKey::SearchNoResults))
            .into_any_element();
    }

    let settings = snapshot.control_center.settings.clone();
    let selected_ids = draft.selected_messages.clone();
    let revealed_spoilers = draft.revealed_spoilers.clone();
    let is_saved_messages = if snapshot
        .active_account
        .zip(snapshot.active_chat)
        .is_some_and(|(a, p)| a.get() == p.get())
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let theme_clone = theme.clone();
    let row_actions = actions.clone();
    let report_count = Rc::clone(&actions.on_report_visible_count);
    let bubble_max_w = (theme.scaled(430.0) * theme.wide_multiplier).clamp(280.0, 740.0);
    let show_avatar_column = snapshot.active_chat.is_some_and(|peer| match peer.kind() {
        PeerKind::BasicGroup => true,
        PeerKind::ChannelOrSupergroup => messages.iter().any(|m| m.sender != peer),
        _ => false,
    });
    let player_track_id = snapshot.player.track_id;
    let player_is_playing = snapshot.player.is_playing;
    let player_pos_secs = snapshot.player.position_secs;

    list(list_state.clone(), move |ix, _window, _cx| -> AnyElement {
        report_count(ix);
        let Some(msg) = messages.get(ix) else {
            return div().into_any_element();
        };
        let is_outgoing = msg.flags.contains(MsgFlags::OUTGOING);
        let next_same_sender = messages.get(ix + 1).is_some_and(|next| {
            !next.flags.contains(MsgFlags::OUTGOING)
                && next.sender == msg.sender
                && !next.first_in_group
                && !next.show_date_header
        });
        let row_ctx = BubbleRenderCtx {
            reveal_filtered,
            selection: ActiveFlag::from(selected_ids.contains(&msg.id)),
            spoiler_revealed: ActiveFlag::from(revealed_spoilers.contains(&msg.id)),
            show_avatar_column: ActiveFlag::from(show_avatar_column),
            show_sender_avatar: ActiveFlag::from(
                show_avatar_column && !is_outgoing && !next_same_sender,
            ),
            is_saved_messages,
            bubble_max_w,
            is_active_player_track: ActiveFlag::from(player_track_id == Some(msg.id)),
            player_is_playing: ActiveFlag::from(player_is_playing),
            player_pos_secs,
        };
        render_message_item(ix, msg, &settings, row_ctx, &theme_clone, &row_actions)
            .into_any_element()
    })
    .size_full()
    .into_any_element()
}

fn build_ghost_mode_fab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    on_toggle_ghost: &UiVoidCallback,
) -> AnyElement {
    let ghost_on = snapshot
        .control_center
        .effective_ghost
        .any_packet_suppressed();
    let toggle = Rc::clone(on_toggle_ghost);
    let bg = if ghost_on {
        theme.accent_subtle
    } else {
        with_alpha(theme.sidebar_bg, 0.92)
    };
    let border = if ghost_on {
        with_alpha(theme.accent_hover, 0.55)
    } else {
        theme.border_subtle
    };
    let fg = if ghost_on {
        theme.accent_hover
    } else {
        theme.text_secondary
    };
    let hover_bg = theme.row_hover;
    let tip = SharedString::from(format!(
        "{}: {}",
        lookup(locale, LangKey::GhostModeToggle),
        if ghost_on { "On" } else { "Off" }
    ));
    let tip_theme = theme.clone();

    div()
        .id("timeline-floating-ghost-btn")
        .cursor_pointer()
        .absolute()
        .bottom(px(12.0))
        .left(px(14.0))
        .flex()
        .items_center()
        .justify_center()
        .w(px(36.0))
        .h(px(36.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(move |_, window, cx| toggle(window, cx))
        .child(render_ui_icon(
            UiIconRef::new(luxury_icons::GHOST, "👻", 18.0),
            fg,
        ))
        .into_any_element()
}

fn build_scroll_to_bottom_fab(list_state: &ListState, theme: &LuxuryTheme) -> Option<AnyElement> {
    if list_state.is_scrolled_to_end() != Some(false) {
        return None;
    }
    let ls = list_state.clone();
    let hover_bg = theme.row_hover;
    let fab = div()
        .id("timeline-scroll-bottom-btn")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(38.0))
        .h(px(38.0))
        .rounded_full()
        .bg(with_alpha(theme.sidebar_bg, 0.94))
        .border_1()
        .border_color(theme.border_subtle)
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, _, _| ls.scroll_to_end())
        .child(render_ui_icon(
            UiIconRef::new(common_icons::DOWN_ARROW, "↓", 16.0),
            theme.text_primary,
        ));
    let wrapped = if theme.motion == MotionSetting::Normal {
        fab.with_animation(
            "scroll-fab-enter",
            Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(delta).mb(px(8.0 * (1.0 - delta))),
        )
        .into_any_element()
    } else {
        fab.into_any_element()
    };
    Some(
        div()
            .absolute()
            .bottom(px(12.0))
            .right(px(16.0))
            .child(wrapped)
            .into_any_element(),
    )
}

fn render_empty_stage(locale: Locale, theme: &LuxuryTheme) -> Div {
    let hint = match locale {
        Locale::Ru => "Выберите чат, чтобы начать общение",
        _ => "Select a chat to start messaging",
    };
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .h_full()
        .bg(theme.window_bg)
        .child(
            div()
                .px(px(16.0))
                .py(px(8.0))
                .rounded_full()
                .bg(with_alpha(theme.sidebar_bg, 0.85))
                .border_1()
                .border_color(theme.border_subtle)
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .child(hint),
        )
}

fn render_pinned_strip(
    messages: &[MessageRowSnapshot],
    list_state: &ListState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<impl IntoElement> {
    let (pinned_ix, pinned_msg) = messages
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| m.flags.contains(MsgFlags::PINNED))?;
    let ls = list_state.clone();
    let snippet: String = pinned_msg
        .text
        .chars()
        .map(|c| {
            if matches!(c, '\r' | '\n' | '\t') {
                ' '
            } else {
                c
            }
        })
        .take(96)
        .collect();
    let title = match locale {
        Locale::Ru => "Закреплённое сообщение",
        _ => "Pinned Message",
    };
    let target_msg_id = pinned_msg.id;
    let open_details = Rc::clone(&actions.on_open_overlay);
    let hover_bg = theme.row_hover;

    Some(
        div()
            .id("timeline-pinned-strip")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .w_full()
            .h(px(44.0))
            .px(px(14.0))
            .bg(theme.sidebar_bg)
            .border_b_1()
            .border_color(theme.border_subtle)
            .on_click(move |_, _, _| ls.scroll_to_reveal_item(pinned_ix))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .w(px(2.0))
                            .h(px(26.0))
                            .rounded_full()
                            .bg(theme.accent_hover),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_color(theme.accent_hover)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_color(theme.text_secondary)
                                    .text_size(px(12.0))
                                    .truncate()
                                    .child(snippet),
                            ),
                    ),
            )
            .child(
                div()
                    .id("timeline-pinned-inspect")
                    .cursor_pointer()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded_full()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        open_details(ActiveOverlay::MessageDetails(target_msg_id), window, cx);
                    })
                    .child(render_ui_icon(
                        UiIconRef::new(common_icons::PIN, "📌", 13.0),
                        theme.text_secondary,
                    )),
            ),
    )
}
