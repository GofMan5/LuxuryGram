//! Slide-in animated `276px` Telegram Desktop / `LuxuryGram` main hamburger drawer menu.

use core::fmt;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, Div, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Stateful, StatefulInteractiveElement, Styled, div, ease_out_quint,
    prelude::FluentBuilder as _, px,
};
use luxurygram_domain::UiSnapshot;
use luxurygram_domain::settings::ToggleState;
use luxurygram_l10n::Locale;

use super::main_menu_sections::{
    render_accounts_accordion, render_navigation_items, render_quick_toggles,
};
use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, peer_avatar};
use crate::state::{ActiveOverlay, ControlCenterTab, InspectorTab};
use crate::theme::{LuxuryTheme, MotionSetting, with_alpha};

/// Interactive callbacks dispatched by [`render_main_menu_drawer`].
#[derive(Clone)]
pub struct MainMenuActions {
    /// Dismisses the drawer overlay.
    pub on_close: UiVoidCallback,
    /// Expands or collapses the inline multi-account switcher accordion.
    pub on_toggle_accounts: UiVoidCallback,
    /// Dispatches domain commands (`SelectChat`, `SelectAccount`, `SetThemePreset`, etc.).
    pub on_command: CommandCallback,
    /// Opens modal overlays (`DownloadsModal`, `WatcherModal`, `ControlCenter`, `HiddenVault`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Opens a right inspector tab (`Profile`, etc.).
    pub on_open_inspector: UiValueCallback<InspectorTab>,
    /// Toggles master Ghost Mode.
    pub on_toggle_ghost: UiVoidCallback,
    /// Toggles Streamer Mode.
    pub on_toggle_streamer: UiVoidCallback,
    /// Starts adding an additional Telegram account.
    pub on_add_account: UiVoidCallback,
}

impl fmt::Debug for MainMenuActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MainMenuActions").finish_non_exhaustive()
    }
}

/// Renders the animated `276px` left slide-in hamburger drawer menu + dark backdrop scrim.
#[must_use]
pub fn render_main_menu_drawer(
    snapshot: &UiSnapshot,
    accounts_expanded: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> AnyElement {
    let close_scrim = Rc::clone(&actions.on_close);
    let animate = theme.motion == MotionSetting::Normal;

    let drawer_body = div()
        .id("main-menu-drawer")
        .flex()
        .flex_none()
        .flex_col()
        .w(px(276.0))
        .h_full()
        .bg(theme.sidebar_bg)
        .border_r_1()
        .border_color(theme.border_subtle)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(render_drawer_header(
            snapshot,
            accounts_expanded,
            locale,
            theme,
            actions,
        ))
        .when(accounts_expanded.is_enabled(), |el| {
            el.child(render_accounts_accordion(snapshot, locale, theme, actions))
        })
        .child(
            div()
                .id("main-menu-items-scroll")
                .flex()
                .flex_1()
                .flex_col()
                .py(px(6.0))
                .overflow_y_scroll()
                .child(render_navigation_items(snapshot, locale, theme, actions))
                .child(div().my(px(6.0)).h(px(1.0)).bg(theme.border_subtle))
                .child(render_quick_toggles(snapshot, locale, theme, actions)),
        )
        .child(render_drawer_footer(theme, actions));

    let animated_drawer = if animate {
        drawer_body
            .with_animation(
                "main-menu-slide-in",
                Animation::new(Duration::from_millis(190)).with_easing(ease_out_quint()),
                |el, delta| el.ml(px(-276.0 * (1.0 - delta))),
            )
            .into_any_element()
    } else {
        drawer_body.into_any_element()
    };

    let scrim_base = div()
        .id("main-menu-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .flex_row()
        .on_click(move |_, window, cx| close_scrim(window, cx))
        .child(animated_drawer);

    if animate {
        scrim_base
            .with_animation(
                "main-menu-scrim-fade",
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |el, delta| el.bg(with_alpha(gpui::rgba(0x0000_00FF), 0.52 * delta)),
            )
            .into_any_element()
    } else {
        scrim_base
            .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.52))
            .into_any_element()
    }
}

fn render_drawer_header(
    snapshot: &UiSnapshot,
    accounts_expanded: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> Div {
    let active = snapshot
        .accounts
        .iter()
        .find(|acct| Some(acct.id) == snapshot.active_account)
        .or_else(|| snapshot.accounts.first());
    let (peer_id, name, subline) = active.map_or_else(
        || (0_i64, "LuxuryGram".to_owned(), "Desktop".to_owned()),
        |acct| {
            let phone = if acct.phone_masked.is_empty() {
                format!("DC{}", acct.home_dc.get())
            } else {
                acct.phone_masked.to_string()
            };
            (acct.id.get(), acct.display_name.to_string(), phone)
        },
    );
    let toggle = Rc::clone(&actions.on_toggle_accounts);
    let prefs_label = match locale {
        Locale::Ru => "Настройки LuxuryGram",
        _ => "LuxuryGram Preferences",
    };
    let hover_bg = theme.row_hover;

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(16.0))
        .bg(theme.window_bg)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(peer_avatar(
                    peer_id,
                    &name,
                    None,
                    48.0,
                    PeerStatusDot::Online,
                    AvatarWatchRing::Inactive,
                    theme,
                ))
                .child(
                    div()
                        .id("drawer-acct-chevron")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded_full()
                        .text_color(theme.text_secondary)
                        .text_size(px(13.0))
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, window, cx| toggle(window, cx))
                        .child(if accounts_expanded.is_enabled() {
                            "▴"
                        } else {
                            "▾"
                        }),
                ),
        )
        .child(render_drawer_identity_labels(
            name,
            subline,
            prefs_label,
            theme,
            actions,
        ))
}

fn render_drawer_identity_labels(
    name: String,
    subline: String,
    prefs_label: &'static str,
    theme: &LuxuryTheme,
    actions: &MainMenuActions,
) -> Div {
    let open_prefs = Rc::clone(&actions.on_open_overlay);
    let close_prefs = Rc::clone(&actions.on_close);
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(name),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .truncate()
                .child(subline),
        )
        .child(
            div()
                .id("drawer-header-luxury-prefs")
                .cursor_pointer()
                .pt(px(4.0))
                .text_color(theme.accent_hover)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .on_click(move |_, window, cx| {
                    open_prefs(
                        ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode),
                        window,
                        cx,
                    );
                    close_prefs(window, cx);
                })
                .child(prefs_label),
        )
}

fn render_drawer_footer(theme: &LuxuryTheme, actions: &MainMenuActions) -> Stateful<Div> {
    let open_about = Rc::clone(&actions.on_open_overlay);
    let close = Rc::clone(&actions.on_close);
    let hover_bg = theme.row_hover;

    div()
        .id("drawer-footer-about")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .px(px(16.0))
        .py(px(12.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| {
            open_about(
                ActiveOverlay::ControlCenter(ControlCenterTab::About),
                window,
                cx,
            );
            close(window, cx);
        })
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(11.5))
                .child(format!(
                    "LuxuryGram Desktop v{}",
                    luxurygram_domain::LUXURY_PRODUCT_VERSION
                )),
        )
}
