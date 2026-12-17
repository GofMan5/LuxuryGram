//! Smooth `50%..=200%` continuous drag interface scale slider, instant `100%/110%/125%/150%`
//! pills, default-scale toggle, and modern pill switches.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, FontWeight, InteractiveElement as _, MouseButton,
    PaintQuad, ParentElement, Pixels, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled, Window, canvas, div, point, prelude::FluentBuilder as _, px, size,
};
use luxurygram_domain::ToggleState;
use luxurygram_l10n::Locale;

use super::quick_settings::QuickSettingsActions;
use crate::theme::{LuxuryTheme, with_alpha};

const SCALE_MIN: u16 = 50;
const SCALE_MAX: u16 = 200;

/// Maps an X pointer coordinate inside `track` to a smooth clamped scale percentage (`50..=200`).
#[must_use]
pub(crate) fn slider_x_to_scale(mouse_x: Pixels, track: Bounds<Pixels>) -> u16 {
    let width = track.size.width.as_f32().max(1.0);
    let ratio = ((mouse_x.as_f32() - track.origin.x.as_f32()) / width).clamp(0.0, 1.0);
    let target = f32::from(SCALE_MIN) + ratio * f32::from(SCALE_MAX - SCALE_MIN);
    let mut best = SCALE_MIN;
    let mut best_dist = (f32::from(SCALE_MIN) - target).abs();
    for pct in SCALE_MIN..=SCALE_MAX {
        let dist = (f32::from(pct) - target).abs();
        if dist < best_dist {
            best_dist = dist;
            best = pct;
        }
    }
    best
}

pub(super) fn render_scale_slider_section(
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let active_scale = actions.active_scale_percent;
    let (scale_label, default_label) = match locale {
        Locale::Ru => ("Масштаб интерфейса", "Масштаб по умолчанию (100%)"),
        _ => ("Interface scale", "Default interface scale (100%)"),
    };
    let pills = render_scale_pills_row(active_scale, theme, actions);
    let slider_with_pills = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.scaled_px(16.0))
        .w_full()
        .child(render_scale_slider_bar(active_scale, theme, actions))
        .child(pills);

    div()
        .flex()
        .flex_col()
        .gap(theme.scaled_px(10.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(14.5))
                .font_weight(FontWeight::MEDIUM)
                .child(scale_label),
        )
        .child(slider_with_pills)
        .child(
            div()
                .w_full()
                .h(px(1.0))
                .bg(with_alpha(theme.text_primary, 0.06)),
        )
        .child(render_default_scale_row(
            active_scale,
            default_label,
            theme,
            actions,
        ))
}

fn render_scale_pills_row(
    active_scale: u16,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let mut pills = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.scaled_px(6.0));
    for scale in [100_u16, 110, 125, 150] {
        let active = active_scale == scale;
        let commit = Rc::clone(&actions.on_commit_scale);
        let hover_bg = with_alpha(theme.text_primary, 0.08);
        pills = pills.child(
            div()
                .id(("qs-scale-pill", usize::from(scale)))
                .cursor_pointer()
                .px(theme.scaled_px(12.0))
                .py(theme.scaled_px(6.0))
                .rounded(theme.scaled_px(9.0))
                .border_1()
                .border_color(if active {
                    with_alpha(theme.accent, 0.45)
                } else {
                    with_alpha(theme.text_primary, 0.08)
                })
                .bg(if active {
                    with_alpha(theme.accent, 0.22)
                } else {
                    theme.surface_elevated
                })
                .hover(move |s| if active { s } else { s.bg(hover_bg) })
                .text_color(if active {
                    theme.active_text
                } else {
                    theme.text_secondary
                })
                .text_size(theme.scaled_px(12.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .on_click(move |_, window, cx| commit(scale, window, cx))
                .child(format!("{scale}%")),
        );
    }
    pills
}

fn render_default_scale_row(
    active_scale: u16,
    default_label: &'static str,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Stateful<Div> {
    let is_default_100 = if active_scale == 100 {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let next_scale = if active_scale == 100 { 125 } else { 100 };
    let commit = Rc::clone(&actions.on_commit_scale);
    let hover_bg = with_alpha(theme.text_primary, 0.04);

    div()
        .id("qs-scale-default-toggle")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.scaled_px(12.0))
        .w_full()
        .px(theme.scaled_px(6.0))
        .py(theme.scaled_px(6.0))
        .rounded(theme.scaled_px(9.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| commit(next_scale, window, cx))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(13.5))
                .child(default_label),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(theme.scaled_px(4.0))
                .child(
                    div()
                        .text_color(theme.active_text)
                        .text_size(theme.scaled_px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{active_scale}%")),
                )
                .child(compact_toggle_knob(is_default_100, theme)),
        )
}

struct SliderPaintStyle {
    ratio: f32,
    track_h: f32,
    thumb_d: f32,
    halo_d: f32,
    core_d: f32,
    bg_track: gpui::Rgba,
    fill_color: gpui::Rgba,
    halo_color: gpui::Rgba,
    thumb_color: gpui::Rgba,
    core_color: gpui::Rgba,
}

fn paint_scale_slider(
    bounds: Bounds<Pixels>,
    track: Bounds<Pixels>,
    style: &SliderPaintStyle,
    window: &mut Window,
) {
    let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
    let tx = track.origin.x.as_f32();
    let tw = track.size.width.as_f32().max(1.0);
    let fill_w = (tw * style.ratio).clamp(0.0, tw);
    let thumb_cx = tx + fill_w;

    window.paint_quad(
        PaintQuad::new(Bounds::new(
            point(px(tx), px(cy - style.track_h * 0.5)),
            size(px(tw), px(style.track_h)),
        ))
        .corner_radii(gpui::Corners::all(px(style.track_h * 0.5)))
        .background(style.bg_track),
    );
    if fill_w > 0.5 {
        window.paint_quad(
            PaintQuad::new(Bounds::new(
                point(px(tx), px(cy - style.track_h * 0.5)),
                size(px(fill_w), px(style.track_h)),
            ))
            .corner_radii(gpui::Corners::all(px(style.track_h * 0.5)))
            .background(style.fill_color),
        );
    }
    for (diam, color) in [
        (style.halo_d, style.halo_color),
        (style.thumb_d, style.thumb_color),
        (style.core_d, style.core_color),
    ] {
        window.paint_quad(
            PaintQuad::new(Bounds::new(
                point(px(thumb_cx - diam * 0.5), px(cy - diam * 0.5)),
                size(px(diam), px(diam)),
            ))
            .corner_radii(gpui::Corners::all(px(diam * 0.5)))
            .background(color),
        );
    }
}

fn render_scale_slider_bar(
    active_scale: u16,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Stateful<Div> {
    let ratio = (f32::from(active_scale.clamp(SCALE_MIN, SCALE_MAX) - SCALE_MIN)
        / f32::from(SCALE_MAX - SCALE_MIN))
    .clamp(0.0, 1.0);
    let track_bounds = Rc::new(Cell::new(Bounds::default()));
    let prepaint_bounds = Rc::clone(&track_bounds);
    let click_bounds = Rc::clone(&track_bounds);
    let start_drag = Rc::clone(&actions.on_start_scale_drag);
    let pad = theme.scaled(10.0);
    let style = SliderPaintStyle {
        ratio,
        track_h: theme.scaled(4.0),
        thumb_d: theme.scaled(14.0),
        halo_d: theme.scaled(22.0),
        core_d: theme.scaled(5.0),
        bg_track: with_alpha(theme.text_primary, 0.12),
        fill_color: theme.accent,
        halo_color: with_alpha(theme.accent, 0.24),
        thumb_color: theme.active_text,
        core_color: with_alpha(gpui::rgba(0xFFFF_FFFF), 0.85),
    };

    let slider_canvas = canvas(
        move |bounds, _, _| {
            let usable_w = (bounds.size.width.as_f32() - pad * 2.0).max(1.0);
            let track = Bounds::new(
                point(bounds.origin.x + px(pad), bounds.origin.y),
                size(px(usable_w), bounds.size.height),
            );
            prepaint_bounds.set(track);
            track
        },
        move |bounds, track, window, _| paint_scale_slider(bounds, track, &style, window),
    )
    .size_full();

    div()
        .id("qs-scale-slider-track")
        .cursor_pointer()
        .flex()
        .flex_1()
        .min_w(theme.scaled_px(180.0))
        .h(theme.scaled_px(28.0))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            let track = click_bounds.get();
            if track.size.width.as_f32() > 1.0 {
                let next = slider_x_to_scale(ev.position.x, track);
                start_drag(next, track, window, cx);
                cx.stop_propagation();
            }
        })
        .child(slider_canvas)
}

/// Sleek rounded-`9px` Settings switch row pairing a title (and optional subtitle) with a pill toggle.
pub(super) fn modern_switch_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    state: ToggleState,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = theme.row_hover;
    let label_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(theme.scaled_px(2.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(13.5))
                .child(label.into()),
        )
        .when_some(subtitle, |el, sub| {
            el.child(
                div()
                    .text_color(theme.text_muted)
                    .text_size(theme.scaled_px(11.5))
                    .child(sub),
            )
        });

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.scaled_px(12.0))
        .w_full()
        .px(theme.scaled_px(6.0))
        .py(theme.scaled_px(9.0))
        .rounded(theme.scaled_px(9.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(label_col)
        .child(compact_toggle_knob(state, theme))
}

pub(super) fn compact_toggle_knob(state: ToggleState, theme: &LuxuryTheme) -> Div {
    let track_w = theme.scaled(42.0);
    let track_h = theme.scaled(22.0);
    let thumb_d = theme.scaled(16.0);
    let inset = theme.scaled(3.0);
    let (track_bg, thumb_left) = match state {
        ToggleState::Enabled => (theme.accent, track_w - thumb_d - inset),
        ToggleState::Disabled => (with_alpha(theme.text_muted, 0.38), inset),
    };
    div()
        .relative()
        .flex_none()
        .w(px(track_w))
        .h(px(track_h))
        .rounded_full()
        .bg(track_bg)
        .child(
            div()
                .absolute()
                .top(px(inset))
                .left(px(thumb_left))
                .w(px(thumb_d))
                .h(px(thumb_d))
                .rounded_full()
                .bg(gpui::rgba(0xFFFF_FFFF)),
        )
}
