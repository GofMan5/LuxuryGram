//! Hover tooltips and compact icon toolbar buttons (`Issue #6` & top-bar actions).

use gpui::{
    AnyView, App, AppContext as _, ClickEvent, Div, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, Rgba, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;

use crate::components::widgets::ButtonVariant;
use crate::icons::{UiIconRef, render_ui_icon};
use crate::theme::{LuxuryTheme, with_alpha};

struct HoverTooltip {
    text: SharedString,
    bg: Rgba,
    border: Rgba,
    fg: Rgba,
}

impl Render for HoverTooltip {
    fn render(
        &mut self,
        _window: &mut Window,
        _cx: &mut gpui::Context<'_, Self>,
    ) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .text_color(self.fg)
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .child(self.text.clone())
    }
}

/// Builds a GPUI hover tooltip [`AnyView`] matching the active [`LuxuryTheme`].
#[must_use]
pub fn build_hover_tooltip(text: SharedString, theme: &LuxuryTheme, cx: &mut App) -> AnyView {
    let bg = theme.surface_glass;
    let border = theme.border_subtle;
    let fg = theme.text_primary;
    cx.new(move |_| HoverTooltip {
        text,
        bg,
        border,
        fg,
    })
    .into()
}

/// Compact square icon button with GPUI hover tooltip (`Issue #6` toolbar & top-bar actions).
pub fn icon_tool_button(
    id: impl Into<ElementId>,
    icon: UiIconRef,
    tooltip_text: impl Into<SharedString>,
    variant: ButtonVariant,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, hover_bg, fg, border) = match variant {
        ButtonVariant::Primary => (
            with_alpha(theme.accent, 0.2),
            with_alpha(theme.accent, 0.34),
            theme.accent,
            with_alpha(theme.accent, 0.45),
        ),
        ButtonVariant::Secondary => (
            theme.surface_elevated,
            with_alpha(theme.surface_elevated, 0.95),
            theme.text_primary,
            theme.border_subtle,
        ),
        ButtonVariant::Ghost => (
            with_alpha(theme.surface_card, 0.0),
            with_alpha(theme.surface_elevated, 0.8),
            theme.text_secondary,
            with_alpha(theme.border_subtle, 0.0),
        ),
        ButtonVariant::Danger => (
            with_alpha(theme.danger, 0.14),
            with_alpha(theme.danger, 0.28),
            theme.danger,
            with_alpha(theme.danger, 0.4),
        ),
    };
    let tip: SharedString = tooltip_text.into();
    let tip_theme = theme.clone();
    let box_px = (icon.size_px + 14.0).max(32.0);

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(box_px))
        .h(px(box_px))
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(bg)
        .border_1()
        .border_color(border)
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(on_click)
        .child(render_ui_icon(icon, fg))
}
