//! Modal overlays for Wave 5B parity: Lightbox Media Viewer, Message Shot PNG export,
//! Expanded Audio Player, Watcher Sessions/Events, `FunStat` analytics, Downloads Manager,
//! Hidden Vault, and Message Details.

pub mod country_picker;
pub mod downloads_modal;
pub mod expanded_player;
pub mod funstat_modal;
pub mod hidden_vault;
pub mod main_menu;
mod main_menu_sections;
pub mod media_viewer;
pub mod message_shot;
pub mod proxy_settings;
pub mod quick_settings;
pub mod quick_settings_popups;
pub(crate) mod quick_settings_scale;
pub(crate) mod quick_settings_sections;
mod quick_settings_sections_extra;
mod quick_settings_theme;
pub mod watcher_modal;

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, Div, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, div,
    ease_out_quint, px,
};
use luxurygram_domain::{FullMsgId, MsgFlags, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::callbacks::UiVoidCallback;
use crate::components::tooltips::build_hover_tooltip;
use crate::components::widgets::{glass_card, pill_badge};
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::theme::{LuxuryTheme, MotionSetting, with_alpha};

pub use country_picker::render_country_picker_modal;
pub use downloads_modal::{DownloadsActions, render_downloads_modal};
pub use expanded_player::{ExpandedPlayerActions, render_expanded_player};
pub use funstat_modal::{FunStatActions, render_funstat_modal, render_funstat_profile_card};
pub use hidden_vault::render_hidden_vault_modal;
pub use main_menu::{MainMenuActions, render_main_menu_drawer};
pub use media_viewer::{MediaViewerActions, render_media_viewer};
pub use message_shot::{MessageShotActions, render_message_shot_modal};
pub use proxy_settings::render_proxy_settings_modal;
pub use quick_settings::{QuickSettingsActions, render_quick_settings_modal};
pub use quick_settings_popups::{QuickPopupActions, render_language_picker_modal};
pub use watcher_modal::{WatcherActions, render_watcher_modal};

/// Crisp `32x32` rounded-`8px` modal close icon button rendering `common_icons::CLOSE_SVG`.
#[must_use]
pub(crate) fn modal_close_icon_button(
    id: &'static str,
    theme: &LuxuryTheme,
    on_close: UiVoidCallback,
) -> Stateful<Div> {
    let hover_bg = with_alpha(theme.text_primary, 0.08);
    let tip_theme = theme.clone();
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(32.0))
        .h(px(32.0))
        .rounded(px(8.0))
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip("Close".into(), &tip_theme, cx))
        .on_click(move |_, window, cx| on_close(window, cx))
        .child(render_ui_icon(
            UiIconRef::new(common_icons::CLOSE_SVG, "✕", 20.0),
            theme.text_secondary,
        ))
}

/// Shared centered glass backdrop that dismisses the overlay on outside left-click.
#[must_use]
pub(super) fn modal_backdrop(
    id: &'static str,
    modal: Div,
    on_close: &UiVoidCallback,
) -> Stateful<Div> {
    let backdrop_close = Rc::clone(on_close);
    div()
        .id(id)
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.58))
        .on_click(move |_, window, cx| backdrop_close(window, cx))
        .child(
            div()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(modal),
        )
}

/// Animated modal backdrop pairing subtle dark scrim fade with gentle dialog entrance.
#[must_use]
pub(super) fn animated_modal_backdrop(
    id: &'static str,
    modal: Div,
    theme: &LuxuryTheme,
    on_close: &UiVoidCallback,
) -> AnyElement {
    let animate = theme.motion == MotionSetting::Normal;
    let backdrop_close = Rc::clone(on_close);
    let inner = div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(modal);
    let animated_card = if animate {
        inner
            .with_animation(
                (id, 1_u64),
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |el, delta| el.opacity(delta).mt(px(8.0 * (1.0 - delta))),
            )
            .into_any_element()
    } else {
        inner.into_any_element()
    };

    div()
        .id(id)
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.58))
        .on_click(move |_, window, cx| backdrop_close(window, cx))
        .child(animated_card)
        .into_any_element()
}

/// Renders an inspected message's technical metadata modal (`Message Details` menu item).
#[must_use]
pub fn render_message_details_modal(
    snapshot: &UiSnapshot,
    target_id: FullMsgId,
    _locale: Locale,
    theme: &LuxuryTheme,
    on_close: &UiVoidCallback,
) -> impl IntoElement {
    let row = snapshot
        .messages
        .iter()
        .find(|m| m.id == target_id)
        .or_else(|| {
            snapshot
                .inspector
                .deleted_history
                .iter()
                .find(|m| m.id == target_id)
        });
    let close_cb = Rc::clone(on_close);
    let mut card = glass_card(theme)
        .w(px(440.0))
        .p(px(18.0))
        .gap(px(10.0))
        .bg(theme.surface_glass)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .child("Message Details"),
                )
                .child(modal_close_icon_button(
                    "msg-details-close",
                    theme,
                    close_cb,
                )),
        );

    let pairs: Vec<(&str, SharedString)> = if let Some(msg) = row {
        vec![
            ("Peer ID", SharedString::from(msg.id.peer.get().to_string())),
            (
                "Message ID",
                SharedString::from(msg.id.msg.get().to_string()),
            ),
            (
                "Sender ID",
                SharedString::from(msg.sender.get().to_string()),
            ),
            ("Sender", SharedString::from(msg.sender_name.to_string())),
            (
                "Timestamp",
                SharedString::from(format!("{} {}", msg.date_label, msg.time_label)),
            ),
            (
                "Edit Revisions",
                SharedString::from(msg.revision_count.to_string()),
            ),
            (
                "Anti-Recall Deleted",
                SharedString::from(if msg.flags.contains(MsgFlags::DELETED) {
                    "Preserved locally"
                } else {
                    "No"
                }),
            ),
            (
                "Entities",
                SharedString::from(msg.entities.len().to_string()),
            ),
        ]
    } else {
        vec![("Status", SharedString::from("Message unavailable"))]
    };

    for (label, value) in pairs {
        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(theme.surface_elevated)
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(12.0))
                        .child(label),
                )
                .child(pill_badge(value, theme.surface_card, theme.text_primary)),
        );
    }

    modal_backdrop("msg-details-backdrop", card, on_close)
}

/// Modern rounded-`10px` sidebar navigation pill shared between Settings Hub and Control Center.
pub(crate) fn sleek_sidebar_nav_row(
    id: impl Into<gpui::ElementId>,
    icon: UiIconRef,
    label: impl Into<SharedString>,
    active: luxurygram_domain::ToggleState,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let is_active = active.is_enabled();
    let is_light = matches!(
        theme.tokens.tone,
        luxurygram_design_tokens::ThemeTone::Light
    );
    let hover_bg = with_alpha(theme.text_primary, 0.05);
    let accent = theme.accent;
    let fg = if is_active {
        if is_light { accent } else { theme.active_text }
    } else {
        theme.text_secondary
    };
    let icon_fg = if is_active {
        if is_light { accent } else { theme.active_text }
    } else {
        theme.text_muted
    };

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(if is_active {
            with_alpha(accent, 0.36)
        } else {
            with_alpha(accent, 0.0)
        })
        .bg(if is_active {
            with_alpha(accent, 0.20)
        } else {
            with_alpha(theme.rail_bg, 0.0)
        })
        .hover(move |s| if is_active { s } else { s.bg(hover_bg) })
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(render_ui_icon(icon, icon_fg))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(fg)
                .text_size(px(theme.scaled(13.5)))
                .font_weight(if is_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .child(label.into()),
        )
}
