//! Collapsible right inspector drawer: chat profile, Anti-Recall deleted history,
//! message edit-revision inspection timeline, and Watcher online session audit log.

mod history_tabs;
mod tabs;

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use luxurygram_domain::{FullMsgId, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::widgets::{ButtonVariant, action_pill};
use crate::state::{ActiveOverlay, InspectorTab, InspectorVisibility};
use crate::theme::LuxuryTheme;

use history_tabs::{render_deleted_tab, render_edits_tab, render_watcher_tab};
use tabs::render_profile_tab;

/// Interactive callbacks dispatched by [`render_inspector_drawer`].
#[derive(Clone)]
pub struct InspectorActions {
    /// Switches the active [`InspectorTab`].
    pub on_select_tab: UiValueCallback<InspectorTab>,
    /// Collapses the inspector drawer.
    pub on_close: UiVoidCallback,
    /// Emits [`CoreCommand`](luxurygram_domain::CoreCommand) updates (`SetWatchChat`, `FetchFunStat`).
    pub on_command: CommandCallback,
    /// Opens modal overlays (`WatcherModal`, `FunStatModal`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
}

impl fmt::Debug for InspectorActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InspectorActions").finish_non_exhaustive()
    }
}

/// Renders the `340px` collapsible right inspector drawer when expanded.
#[must_use]
pub fn render_inspector_drawer(
    snapshot: &UiSnapshot,
    visibility: InspectorVisibility,
    active_tab: InspectorTab,
    inspected_msg: Option<FullMsgId>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Option<Div> {
    if visibility == InspectorVisibility::Collapsed || snapshot.active_chat.is_none() {
        return None;
    }

    let tabs_bar = render_tab_strip(active_tab, locale, theme, &actions.on_select_tab);
    let body = match active_tab {
        InspectorTab::Profile => render_profile_tab(snapshot, locale, theme, actions),
        InspectorTab::DeletedHistory => render_deleted_tab(snapshot, locale, theme),
        InspectorTab::EditsHistory => render_edits_tab(snapshot, inspected_msg, locale, theme),
        InspectorTab::Watcher => render_watcher_tab(snapshot, locale, theme),
    };
    let on_close = Rc::clone(&actions.on_close);

    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(340.0))
            .h_full()
            .bg(theme.sidebar_bg)
            .border_l_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lookup(locale, LangKey::MessageDetailsTitle)),
                    )
                    .child(action_pill(
                        "inspector-close-btn",
                        "×",
                        ButtonVariant::Ghost,
                        theme,
                        move |_, window, cx| on_close(window, cx),
                    )),
            )
            .child(tabs_bar)
            .child(
                div()
                    .id("inspector-scroll-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .gap(px(10.0))
                    .child(body),
            ),
    )
}

fn render_tab_strip(
    active: InspectorTab,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select: &UiValueCallback<InspectorTab>,
) -> Div {
    let tabs = [
        (InspectorTab::Profile, "Profile"),
        (InspectorTab::DeletedHistory, "Deleted"),
        (InspectorTab::EditsHistory, "Edits"),
        (InspectorTab::Watcher, lookup(locale, LangKey::WatcherTitle)),
    ];

    let mut strip = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(10.0))
        .py(px(8.0))
        .border_b_1()
        .border_color(theme.border_subtle);

    for (ix, (tab, label)) in tabs.into_iter().enumerate() {
        let variant = if tab == active {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        };
        let select_cb = Rc::clone(on_select);
        strip = strip.child(action_pill(
            ("inspector-tab", ix),
            label,
            variant,
            theme,
            move |_, window, cx| select_cb(tab, window, cx),
        ));
    }

    strip
}
