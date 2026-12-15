//! Custom frameless desktop titlebar with connection latency pill, Ghost Mode toggle,
//! Streamer Mode status badge, `Ctrl+K` command trigger, and native window controls.

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WindowControlArea, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{SQUIRCLE_CORNER_SMOOTHING, TITLEBAR_HEIGHT};
use luxurygram_domain::settings::{AppIconKind, GeneralToggles, SpyToggles, ToggleState};
use luxurygram_domain::{ConnectionPhase, CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{ActiveFlag, UiValueCallback, UiVoidCallback};
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::icons::{UiIconRef, app_icon_emblem, common_icons, luxury_icons, render_ui_icon};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

/// Callback hooks emitted by the titlebar shell controls.
#[derive(Clone)]
pub struct TitlebarActions {
    /// Opens or closes an overlay (`CommandPalette`, `TelemetryHud`, `ControlCenter`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Toggles Streamer Mode capture protection.
    pub on_toggle_streamer: UiVoidCallback,
    /// Toggles master Ghost Mode (or Shift-locks when Shift is held).
    pub on_toggle_ghost: UiVoidCallback,
}

impl fmt::Debug for TitlebarActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TitlebarActions").finish_non_exhaustive()
    }
}

/// Renders the `38px` custom frameless titlebar with Windows Mica Alt / cross-platform chrome.
#[must_use]
pub fn render_titlebar(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TitlebarActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let ghost_state = ActiveFlag::from(
        snapshot
            .control_center
            .effective_ghost
            .any_packet_suppressed(),
    );
    let streamer_state = ActiveFlag::from(settings.spy.contains(SpyToggles::STREAMER_MODE));
    let mica_state = ActiveFlag::from(settings.general.contains(GeneralToggles::MICA_BACKDROP));

    let left_brand = render_brand_emblem(settings.app_icon, locale, theme);
    let center_search = render_palette_trigger(locale, theme, &actions.on_open_overlay);
    let right_controls = render_right_cluster(
        snapshot,
        locale,
        theme,
        ghost_state,
        streamer_state,
        mica_state,
        actions,
    );

    div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(TITLEBAR_HEIGHT))
        .px(px(12.0))
        .bg(theme.rail_bg)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .window_control_area(WindowControlArea::Drag)
                .child(left_brand)
                .child(render_connection_pill(&snapshot.connection, locale, theme)),
        )
        .child(center_search)
        .child(right_controls)
}

fn render_brand_emblem(icon: AppIconKind, locale: Locale, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(app_icon_emblem(icon, 22.0, theme))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::AppName)),
        )
}

fn render_connection_pill(phase: &ConnectionPhase, locale: Locale, theme: &LuxuryTheme) -> Div {
    let (label, fg, bg) = match phase {
        ConnectionPhase::Connected {
            via_websocket,
            dc_id,
            rtt_ms,
        } => {
            let transport = if *via_websocket { "WS" } else { "TCP" };
            let text = SharedString::from(format!(
                "{} · DC{} · {} · {rtt_ms}ms",
                lookup(locale, LangKey::TitlebarConnected),
                dc_id.get(),
                transport
            ));
            (text, theme.success, with_alpha(theme.success, 0.16))
        }
        ConnectionPhase::Connecting => (
            SharedString::from(lookup(locale, LangKey::TitlebarConnecting)),
            theme.warning,
            with_alpha(theme.warning, 0.16),
        ),
        ConnectionPhase::PoweredOff => (
            SharedString::from(lookup(locale, LangKey::AccountTurnedOffLabel)),
            theme.text_muted,
            with_alpha(theme.text_muted, 0.18),
        ),
        ConnectionPhase::Waiting { retry_in_secs } => (
            SharedString::from(format!("Retry {retry_in_secs}s")),
            theme.danger,
            with_alpha(theme.danger, 0.18),
        ),
        _ => (
            SharedString::from("Offline"),
            theme.text_muted,
            with_alpha(theme.text_muted, 0.16),
        ),
    };

    pill_badge(label, bg, fg)
}

fn render_palette_trigger(
    locale: Locale,
    theme: &LuxuryTheme,
    on_open_overlay: &UiValueCallback<ActiveOverlay>,
) -> impl IntoElement {
    let hover_bg = theme.surface_elevated;
    let open_cb = Rc::clone(on_open_overlay);
    div()
        .id("titlebar-command-palette-trigger")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .w(px(300.0))
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_card)
        .border_1()
        .border_color(theme.border_subtle)
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| open_cb(ActiveOverlay::CommandPalette, window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(render_ui_icon(
                    UiIconRef::new(common_icons::TOP_BAR_SEARCH, "⌕", 13.0),
                    theme.text_secondary,
                ))
                .child(lookup(locale, LangKey::TitlebarSearchPlaceholder)),
        )
        .child(pill_badge(
            "Ctrl+K",
            with_alpha(theme.accent, 0.16),
            theme.accent,
        ))
}

fn render_right_cluster(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    ghost_state: ActiveFlag,
    streamer_state: ActiveFlag,
    mica_state: ActiveFlag,
    actions: &TitlebarActions,
) -> Div {
    let on_ghost = Rc::clone(&actions.on_toggle_ghost);
    let on_streamer = Rc::clone(&actions.on_toggle_streamer);
    let on_telemetry = Rc::clone(&actions.on_open_overlay);
    let ghost_variant = if ghost_state.is_active() {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Ghost
    };
    let streamer_variant = if streamer_state.is_active() {
        ButtonVariant::Danger
    } else {
        ButtonVariant::Ghost
    };
    let frame_ms = snapshot.telemetry.last_frame_us / 1000;
    let hud_label = SharedString::from(format!("HUD {frame_ms}ms"));

    let receive_only = snapshot
        .control_center
        .settings
        .spy
        .contains(SpyToggles::RECEIVE_ONLY_MODE);
    let ghost_fg = if ghost_state.is_active() {
        theme.accent
    } else {
        theme.text_secondary
    };
    let streamer_fg = if streamer_state.is_active() {
        theme.danger
    } else {
        theme.text_secondary
    };

    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .when(receive_only, |el| {
            el.child(pill_badge(
                "Receive-Only",
                with_alpha(theme.warning, 0.18),
                theme.warning,
            ))
        })
        .when(mica_state.is_active() && theme.is_dark(), |el| {
            el.child(pill_badge(
                "Mica",
                with_alpha(theme.surface_elevated, 0.7),
                theme.text_muted,
            ))
        })
        .child(
            action_pill(
                "titlebar-ghost-toggle",
                lookup(locale, LangKey::TitlebarGhostBadge),
                ghost_variant,
                theme,
                move |_, window, cx| on_ghost(window, cx),
            )
            .child(render_ui_icon(
                UiIconRef::new(luxury_icons::GHOST, "G", 13.0),
                ghost_fg,
            )),
        )
        .child(
            action_pill(
                "titlebar-streamer-toggle",
                lookup(locale, LangKey::TitlebarStreamerBadge),
                streamer_variant,
                theme,
                move |_, window, cx| on_streamer(window, cx),
            )
            .child(render_ui_icon(
                UiIconRef::new(luxury_icons::STREAMER, "S", 13.0),
                streamer_fg,
            )),
        )
        .child(action_pill(
            "titlebar-telemetry-hud",
            hud_label,
            ButtonVariant::Secondary,
            theme,
            move |_, window, cx| on_telemetry(ActiveOverlay::TelemetryHud, window, cx),
        ))
        .child(render_window_chrome_buttons(theme))
}

fn render_window_chrome_buttons(theme: &LuxuryTheme) -> Div {
    let hover_bg = theme.surface_elevated;
    let close_hover = theme.danger;

    let min_btn = div()
        .id("window-btn-minimize")
        .window_control_area(WindowControlArea::Min)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .text_color(theme.text_secondary)
        .text_size(px(12.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(|_, window, _| window.minimize_window())
        .child("─");

    let max_btn = div()
        .id("window-btn-maximize")
        .window_control_area(WindowControlArea::Max)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .text_color(theme.text_secondary)
        .text_size(px(12.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(|_, window, _| window.zoom_window())
        .child("□");

    let close_btn = div()
        .id("window-btn-close")
        .window_control_area(WindowControlArea::Close)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .text_color(theme.text_secondary)
        .text_size(px(12.0))
        .hover(move |s| s.bg(close_hover).text_color(gpui::rgba(0xFFFF_FFFF)))
        .on_click(|_, window, _| window.remove_window())
        .child(render_ui_icon(
            UiIconRef::new(common_icons::CLOSE_SVG, "×", 11.0),
            theme.text_secondary,
        ));

    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .pl(px(4.0))
        .child(min_btn)
        .child(max_btn)
        .child(close_btn)
}

/// Builds a [`CoreCommand::SetStreamerMode`] payload toggling current state.
#[must_use]
pub const fn next_streamer_command(snapshot: &UiSnapshot) -> CoreCommand {
    let currently_on = snapshot
        .control_center
        .settings
        .spy
        .contains(SpyToggles::STREAMER_MODE);
    let next = if currently_on {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };
    CoreCommand::SetStreamerMode(next)
}
