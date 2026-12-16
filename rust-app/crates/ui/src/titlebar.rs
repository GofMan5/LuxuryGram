//! Clean minimal `28px` custom frameless window titlebar (`app.png` + `LuxuryGram` + drag + chrome).

use core::fmt;

use gpui::{
    Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled,
    WindowControlArea, div, px,
};
use luxurygram_domain::CoreCommand;
use luxurygram_domain::UiSnapshot;
use luxurygram_domain::settings::{SpyToggles, ToggleState};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::icons::app_icon_emblem;
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

/// Minimal frameless tdesktop-style window titlebar height in logical pixels.
pub const CLEAN_TITLEBAR_HEIGHT: f32 = 28.0;

/// Callback hooks preserved on [`TitlebarActions`] for shortcuts and shell actions.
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

/// Renders the clean `28px` frameless window titlebar matching Telegram Desktop.
#[must_use]
pub fn render_titlebar(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    _actions: &TitlebarActions,
) -> Div {
    let icon = snapshot.control_center.settings.app_icon;

    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(CLEAN_TITLEBAR_HEIGHT))
        .pl(px(10.0))
        .pr(px(4.0))
        .bg(theme.sidebar_bg)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .window_control_area(WindowControlArea::Drag)
                .child(app_icon_emblem(icon, 16.0, theme))
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(lookup(locale, LangKey::AppName)),
                ),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(render_window_chrome_buttons(theme))
}

fn render_window_chrome_buttons(theme: &LuxuryTheme) -> Div {
    let hover_bg = theme.row_hover;
    let close_hover = gpui::rgba(0xE811_23FF);

    let min_btn = div()
        .id("window-btn-minimize")
        .window_control_area(WindowControlArea::Min)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(36.0))
        .h(px(26.0))
        .rounded(px(4.0))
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
        .w(px(36.0))
        .h(px(26.0))
        .rounded(px(4.0))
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
        .w(px(38.0))
        .h(px(26.0))
        .rounded(px(4.0))
        .text_color(theme.text_secondary)
        .text_size(px(13.0))
        .hover(move |s| {
            s.bg(close_hover)
                .text_color(with_alpha(gpui::rgba(0xFFFF_FFFF), 1.0))
        })
        .on_click(|_, window, _| window.remove_window())
        .child("✕");

    div()
        .flex()
        .items_center()
        .gap(px(2.0))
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
