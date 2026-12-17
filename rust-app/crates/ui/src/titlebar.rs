//! Clean minimal `28px` custom frameless Telegram Desktop titlebar (`title_bg` drag strip + `[─] [□] [✕]`).

use core::fmt;

use gpui::{
    Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, WindowControlArea,
    div, px,
};
use luxurygram_domain::CoreCommand;
use luxurygram_domain::UiSnapshot;
use luxurygram_domain::settings::{SpyToggles, ToggleState};
use luxurygram_l10n::Locale;

use crate::callbacks::{UiValueCallback, UiVoidCallback};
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
    _snapshot: &UiSnapshot,
    _locale: Locale,
    theme: &LuxuryTheme,
    _actions: &TitlebarActions,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(theme.scaled(CLEAN_TITLEBAR_HEIGHT).clamp(22.0, 44.0)))
        .pr(px(2.0))
        .bg(theme.title_bg)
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
    let btn_w = theme.scaled(36.0).clamp(28.0, 52.0);
    let btn_h = theme.scaled(26.0).clamp(20.0, 40.0);
    let glyph_sz = theme.scaled(12.0).clamp(10.0, 18.0);

    let min_btn = div()
        .id("window-btn-minimize")
        .window_control_area(WindowControlArea::Min)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(btn_w))
        .h(px(btn_h))
        .rounded(px(4.0))
        .text_color(theme.text_secondary)
        .text_size(px(glyph_sz))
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
        .w(px(btn_w))
        .h(px(btn_h))
        .rounded(px(4.0))
        .text_color(theme.text_secondary)
        .text_size(px(glyph_sz))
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
        .w(px(btn_w + 2.0))
        .h(px(btn_h))
        .rounded(px(4.0))
        .text_color(theme.text_secondary)
        .text_size(px(glyph_sz + 1.0))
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
