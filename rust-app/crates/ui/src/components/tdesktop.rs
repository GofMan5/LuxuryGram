//! Exact Telegram Desktop (`tdesktop`) UI primitives: left-aligned checkboxes, borderless text
//! action buttons, `8px` recessed section dividers, QR module grid, and floating toasts.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Div, ElementId, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Rgba, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, ease_out_quint, prelude::FluentBuilder as _,
    px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::ToggleState;

use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::state::{QrMatrixCache, ToastBanner, ToastSeverity};
use crate::theme::{LuxuryTheme, MotionSetting};

/// Telegram Desktop square checkbox (`16x16` `rounded(4px)` on LEFT, `13.5px` label on right).
pub fn checkbox_control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: ToggleState,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = theme.row_hover;
    let is_checked = state.is_enabled();
    let box_el = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(16.0))
        .h(px(16.0))
        .rounded(px(4.0))
        .when(is_checked, |el| {
            el.bg(theme.accent)
                .text_color(gpui::rgba(0xFFFF_FFFF))
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .child("✓")
        })
        .when(!is_checked, |el| {
            el.border_1().border_color(theme.text_muted)
        });

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(14.0))
        .w_full()
        .px(px(22.0))
        .py(px(7.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(box_el)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(13.5)))
                .child(label.into()),
        )
}

/// Borderless Telegram Desktop dialog text action button (`OK`, `Cancel`, `Close`, `SETTINGS`).
pub fn flat_text_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    fg: Rgba,
    hover_bg: Rgba,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .hover(move |s| s.bg(hover_bg))
        .text_color(fg)
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .on_click(on_click)
        .child(label.into())
}

/// Exact `8px` recessed horizontal separator band between Telegram Desktop settings sections.
#[must_use]
pub fn tdesktop_section_divider(theme: &LuxuryTheme) -> Div {
    div()
        .w_full()
        .h(px(8.0))
        .bg(theme.window_bg)
        .border_y_1()
        .border_color(theme.border_subtle)
}

/// Telegram's crisp `44x44px` `#40A7E3` center plane circle with a `3px` white halo
/// matching `intro_qr.cpp:574-590`.
#[must_use]
pub fn render_qr_center_badge(theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .p(px(3.0))
        .rounded_full()
        .bg(theme.qr_light)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(44.0))
                .h(px(44.0))
                .rounded_full()
                .bg(gpui::rgba(0x40A7_E3FF))
                .child(render_ui_icon(
                    UiIconRef::new(common_icons::INTRO_QR_PLANE, "✈", 26.0),
                    gpui::rgba(0xFFFF_FFFF),
                )),
        )
}

/// Renders a precomputed QR matrix as a crisp module grid inside an `intro.style` `204x204` frame.
#[must_use]
pub fn render_qr_matrix(matrix: &QrMatrixCache, pixel_size: f32, theme: &LuxuryTheme) -> Div {
    let width_u16 = u16::try_from(matrix.width).unwrap_or(29).max(1);
    let cell_px = (pixel_size / f32::from(width_u16)).floor().max(2.0);
    let board_px = cell_px * f32::from(width_u16);

    let mut rows_col = div()
        .flex()
        .flex_col()
        .w(px(board_px))
        .h(px(board_px))
        .bg(theme.qr_light);

    for row_idx in 0..matrix.width {
        let start = row_idx.saturating_mul(matrix.width);
        let end = start.saturating_add(matrix.width).min(matrix.modules.len());
        let mut row_div = div().flex().flex_row().h(px(cell_px));
        for &is_dark in &matrix.modules[start..end] {
            let color = if is_dark {
                theme.qr_dark
            } else {
                theme.qr_light
            };
            row_div = row_div.child(div().w(px(cell_px)).h(px(cell_px)).bg(color));
        }
        rows_col = rows_col.child(row_div);
    }

    let margin_box = if (pixel_size - 180.0).abs() <= 12.0 {
        204.0
    } else {
        board_px + 24.0
    };

    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(margin_box))
        .h(px(margin_box))
        .rounded(px(8.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.qr_light)
        .child(rows_col)
        .child(div().absolute().child(render_qr_center_badge(theme)))
}

/// Renders the bottom-right floating toast notification stack.
#[must_use]
pub fn render_toast_host(
    toasts: &[ToastBanner],
    theme: &LuxuryTheme,
    on_dismiss: impl Fn(u64, &mut Window, &mut App) + Clone + 'static,
) -> Option<AnyElement> {
    if toasts.is_empty() {
        return None;
    }

    let mut stack = div()
        .absolute()
        .bottom(px(64.0))
        .right(px(20.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(360.0));

    for toast in toasts {
        let toast_id = toast.id;
        let dismiss = on_dismiss.clone();
        let stripe_color = match toast.severity {
            ToastSeverity::Info => theme.accent,
            ToastSeverity::Error => theme.danger,
        };
        let row = div()
            .id(("toast", toast_id))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(10.0))
            .w_full()
            .overflow_hidden()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(theme.menu_radius + 2.0))
            .bg(theme.surface_glass)
            .border_1()
            .border_color(stripe_color)
            .text_color(theme.text_primary)
            .text_size(px(12.5))
            .on_click(move |_, window, cx| dismiss(toast_id, window, cx))
            .child(
                div()
                    .flex_none()
                    .w(px(4.0))
                    .h(px(20.0))
                    .rounded_full()
                    .bg(stripe_color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(toast.message.to_string()),
            );
        let row_el = if theme.motion == MotionSetting::Normal {
            row.with_animation(
                ("toast-enter", toast_id),
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |el, delta| el.opacity(delta).mt(px(6.0 * (1.0 - delta))),
            )
            .into_any_element()
        } else {
            row.into_any_element()
        };
        stack = stack.child(row_el);
    }

    Some(stack.into_any_element())
}
