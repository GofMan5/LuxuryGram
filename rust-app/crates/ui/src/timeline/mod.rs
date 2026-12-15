//! Fluid chat stage: `56px` glassmorphic header, floating pinned bar, virtualized `list()`
//! timeline (`ListAlignment::Bottom` + `FollowMode::Tail`), selection bar, and Forward modal.

mod bubble;
mod bubble_entities;
mod bubble_media;
mod header;
mod selection_bar;

use core::fmt;
use std::rc::Rc;
use std::sync::Arc;

use compact_str::CompactString;
use gpui::{
    AnyElement, App, Div, FontWeight, InteractiveElement, IntoElement, ListState, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, list, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::GeneralToggles;
use luxurygram_domain::{
    ForwardAttribution, FullMsgId, MessageRowSnapshot, MsgFlags, MsgId, PeerId, ToggleState,
    UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::modal_state::ContextMenuState;
use crate::state::{ActiveOverlay, ComposerDraftState, InspectorTab};
use crate::theme::{LuxuryTheme, with_alpha};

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
    let custom_bg_enabled = !snapshot
        .control_center
        .settings
        .general
        .contains(GeneralToggles::DISABLE_CUSTOM_BACKGROUNDS);
    let pinned_strip = render_pinned_strip(&snapshot.messages, list_state, theme);
    let feed = build_virtualized_feed(
        snapshot,
        list_state,
        draft,
        reveal_filtered,
        locale,
        theme,
        actions,
    );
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
        .when(custom_bg_enabled, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(40.0))
                    .right(px(-60.0))
                    .w(px(320.0))
                    .h(px(320.0))
                    .rounded(px(999.0))
                    .bg(with_alpha(theme.accent, 0.05)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(-40.0))
                    .left(px(-60.0))
                    .w(px(280.0))
                    .h(px(280.0))
                    .rounded(px(999.0))
                    .bg(with_alpha(theme.gold_badge, 0.04)),
            )
        })
        .child(chat_header)
        .when_some(pinned_strip, ParentElement::child)
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .overflow_hidden()
                .child(feed),
        )
        .when_some(scroll_fab, ParentElement::child)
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
    let bubble_max_w = (460.0 * theme.wide_multiplier).clamp(360.0, 920.0);

    list(list_state.clone(), move |ix, _window, _cx| -> AnyElement {
        report_count(ix);
        let Some(msg) = messages.get(ix) else {
            return div().into_any_element();
        };
        let row_ctx = BubbleRenderCtx {
            reveal_filtered,
            selection: ActiveFlag::from(selected_ids.contains(&msg.id)),
            spoiler_revealed: ActiveFlag::from(revealed_spoilers.contains(&msg.id)),
            is_saved_messages,
            bubble_max_w,
        };
        render_message_item(
            ix,
            msg,
            &settings,
            row_ctx,
            locale,
            &theme_clone,
            &row_actions,
        )
        .into_any_element()
    })
    .size_full()
    .into_any_element()
}

fn build_scroll_to_bottom_fab(list_state: &ListState, theme: &LuxuryTheme) -> Option<Div> {
    if list_state.is_scrolled_to_end() != Some(false) {
        return None;
    }
    let ls = list_state.clone();
    Some(
        div().absolute().bottom(px(14.0)).right(px(18.0)).child(
            action_pill(
                "timeline-scroll-bottom-btn",
                "Bottom",
                ButtonVariant::Primary,
                theme,
                move |_, _, _| ls.scroll_to_end(),
            )
            .child(render_ui_icon(
                UiIconRef::new(common_icons::DOWN_ARROW, "↓", 13.0),
                theme.accent,
            )),
        ),
    )
}

fn render_empty_stage(locale: Locale, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .h_full()
        .bg(theme.window_bg)
        .child(
            glass_card(theme)
                .p(px(22.0))
                .items_center()
                .gap(px(8.0))
                .child(pill_badge(
                    lookup(locale, LangKey::AppName),
                    with_alpha(theme.gold_badge, 0.2),
                    theme.gold_badge,
                ))
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(13.0))
                        .child("Select a conversation or press Ctrl+K to jump anywhere."),
                ),
        )
}

fn render_pinned_strip(
    messages: &[MessageRowSnapshot],
    list_state: &ListState,
    theme: &LuxuryTheme,
) -> Option<impl IntoElement> {
    let (pinned_ix, pinned_msg) = messages
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| m.flags.contains(MsgFlags::PINNED))?;
    let ls = list_state.clone();
    let snippet = pinned_msg.text.chars().take(72).collect::<String>();

    Some(
        div()
            .id("timeline-pinned-strip")
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(10.0))
            .w_full()
            .px(px(16.0))
            .py(px(7.0))
            .bg(with_alpha(theme.surface_card, 0.92))
            .border_b_1()
            .border_color(theme.border_subtle)
            .on_click(move |_, _, _| ls.scroll_to_reveal_item(pinned_ix))
            .child(
                div()
                    .w(px(3.0))
                    .h(px(22.0))
                    .rounded_full()
                    .bg(theme.gold_badge),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_color(theme.gold_badge)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Pinned Message"),
                    )
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .text_size(px(12.0))
                            .child(snippet),
                    ),
            ),
    )
}
