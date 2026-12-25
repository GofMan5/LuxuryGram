//! Collapsible right Telegram Desktop Info / Profile column (`340px` scaled):
//! clean `54px` header (`User Info` / `Chat Info` + Back navigation for subviews),
//! flat `tdesktop` Profile layout, and Anti-Recall / Edits / Watcher drill-down panels.

mod history_tabs;
mod tabs;

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement as _, ParentElement,
    StatefulInteractiveElement, Styled, div,
};
use luxurygram_domain::{FullMsgId, PeerKind, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::state::{ActiveOverlay, InspectorTab, InspectorVisibility};
use crate::theme::{LuxuryTheme, with_alpha};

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

/// Renders the `tdesktop`-faithful collapsible right Info/Inspector column when expanded.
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
    if visibility == InspectorVisibility::Collapsed {
        return None;
    }
    let active_peer = snapshot.active_chat?;

    let header_title = resolve_header_title(active_tab, active_peer.kind(), locale);
    let body = match active_tab {
        InspectorTab::Profile => render_profile_tab(snapshot, locale, theme, actions),
        InspectorTab::DeletedHistory => div()
            .p(theme.scaled_px(12.0))
            .child(render_deleted_tab(snapshot, locale, theme)),
        InspectorTab::EditsHistory => div().p(theme.scaled_px(12.0)).child(render_edits_tab(
            snapshot,
            inspected_msg,
            locale,
            theme,
        )),
        InspectorTab::Watcher => div()
            .p(theme.scaled_px(12.0))
            .child(render_watcher_tab(snapshot, locale, theme)),
    };
    let on_close = Rc::clone(&actions.on_close);
    let on_back = Rc::clone(&actions.on_select_tab);
    let hover_bg = theme.row_hover;

    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(theme.scaled_px(340.0))
            .h_full()
            .bg(theme.sidebar_bg)
            .border_l_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(theme.scaled_px(8.0))
                    .h(theme.scaled_px(54.0))
                    .px(theme.scaled_px(14.0))
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.scaled_px(10.0))
                            .flex_1()
                            .min_w_0()
                            .child(if active_tab == InspectorTab::Profile {
                                div().into_any_element()
                            } else {
                                div()
                                    .id("inspector-back-to-profile")
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(theme.scaled_px(30.0))
                                    .h(theme.scaled_px(30.0))
                                    .rounded_full()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(move |_, window, cx| {
                                        on_back(InspectorTab::Profile, window, cx);
                                    })
                                    .child(render_ui_icon(
                                        UiIconRef::new(common_icons::BACK, "←", theme.scaled(16.0)),
                                        theme.text_primary,
                                    ))
                                    .into_any_element()
                            })
                            .child(
                                div()
                                    .text_color(theme.text_primary)
                                    .text_size(theme.scaled_px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(header_title),
                            ),
                    )
                    .child(crate::modals::modal_close_icon_button(
                        "inspector-close-btn",
                        theme,
                        on_close,
                    )),
            )
            .child(
                div()
                    .id("inspector-scroll-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .bg(with_alpha(theme.sidebar_bg, 1.0))
                    .child(body),
            ),
    )
}

fn resolve_header_title(tab: InspectorTab, kind: PeerKind, locale: Locale) -> String {
    match tab {
        InspectorTab::Profile => match (kind, locale) {
            (PeerKind::User, Locale::Ru) => "Информация".to_owned(),
            (PeerKind::User, _) => "User Info".to_owned(),
            (PeerKind::BasicGroup, Locale::Ru) => "О группе".to_owned(),
            (PeerKind::BasicGroup, _) => "Group Info".to_owned(),
            (_, Locale::Ru) => "Информация".to_owned(),
            (_, _) => "Channel Info".to_owned(),
        },
        InspectorTab::DeletedHistory => match locale {
            Locale::Ru => "Удалённые сообщения".to_owned(),
            _ => "Deleted History".to_owned(),
        },
        InspectorTab::EditsHistory => match locale {
            Locale::Ru => "История правок".to_owned(),
            _ => "Edit History".to_owned(),
        },
        InspectorTab::Watcher => lookup(locale, LangKey::WatcherTitle).to_owned(),
    }
}
