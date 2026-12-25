//! GPUI text shaping, selection highlight, caret, and IME underline painting helpers.

use std::ops::Range;

use gpui::{
    Bounds, PaintQuad, Pixels, Rgba, SharedString, TextAlign, TextRun, Window, point, px,
    rgb_to_hsla, size,
};

use super::{InputMaskMode, normalize_byte_range, snap_char_boundary};
use crate::callbacks::ActiveFlag;
use crate::fonts::luxury_ui_font;

pub(super) struct PaintInputSpec {
    pub shown_text: SharedString,
    pub font_size_px: f32,
    pub text_color: Rgba,
    pub caret_color: Rgba,
    pub selection_bg: Rgba,
    pub sel_range: Range<usize>,
    pub cursor_byte: usize,
    pub empty_state: ActiveFlag,
    pub focused_state: ActiveFlag,
    pub marked_state: ActiveFlag,
}

pub(super) fn paint_input_text(
    bounds: Bounds<Pixels>,
    spec: &PaintInputSpec,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let font_size = px(spec.font_size_px);
    let line_height = px(20.0);
    let run = TextRun {
        len: spec.shown_text.len(),
        font: luxury_ui_font(),
        color: rgb_to_hsla(spec.text_color),
        ..Default::default()
    };
    let Ok(shaped) =
        window
            .text_system()
            .shape_text(spec.shown_text.clone(), font_size, &[run], None, None)
    else {
        return;
    };

    let safe_sel = normalize_byte_range(&spec.shown_text, spec.sel_range.clone());
    if !spec.empty_state.is_active() && !safe_sel.is_empty() {
        for rect in shaped.selection_bounds(safe_sel, line_height) {
            let paint_rect = Bounds::new(bounds.origin + rect.origin, rect.size);
            window.paint_quad(PaintQuad::new(paint_rect).background(spec.selection_bg));
        }
    }

    let _ = shaped.paint(
        bounds.origin,
        line_height,
        TextAlign::Left,
        None,
        window,
        cx,
    );

    if spec.focused_state.is_active() {
        let safe_cursor = snap_char_boundary(&spec.shown_text, spec.cursor_byte);
        let caret_x = if spec.empty_state.is_active() {
            px(0.0)
        } else {
            shaped
                .visual_position_for_byte_index(safe_cursor, line_height)
                .map_or(shaped.width(), |pt| pt.x)
        };
        let caret_bounds = Bounds::new(
            point(bounds.origin.x + caret_x, bounds.origin.y + px(2.0)),
            size(px(2.0), px(17.0)),
        );
        window.paint_quad(PaintQuad::new(caret_bounds).background(spec.caret_color));
    }

    if !spec.empty_state.is_active() && spec.marked_state.is_active() {
        let underline_bounds = Bounds::new(
            point(bounds.origin.x, bounds.origin.y + px(19.0)),
            size(shaped.width().max(px(6.0)), px(1.5)),
        );
        window.paint_quad(PaintQuad::new(underline_bounds).background(spec.caret_color));
    }
}

pub(super) fn map_byte_index_for_mask(
    raw: &str,
    masked: &str,
    mask_mode: InputMaskMode,
    raw_byte: usize,
) -> usize {
    let safe_byte = snap_char_boundary(raw, raw_byte);
    match mask_mode {
        InputMaskMode::Plain => snap_char_boundary(masked, safe_byte),
        InputMaskMode::Password => {
            let char_idx = raw.get(..safe_byte).map_or(0, |s| s.chars().count());
            masked
                .char_indices()
                .nth(char_idx)
                .map_or(masked.len(), |(b, _)| b)
        }
    }
}

pub(super) fn map_byte_range_for_mask(
    raw: &str,
    masked: &str,
    mask_mode: InputMaskMode,
    raw_range: Range<usize>,
) -> Range<usize> {
    let s = map_byte_index_for_mask(raw, masked, mask_mode, raw_range.start);
    let e = map_byte_index_for_mask(raw, masked, mask_mode, raw_range.end);
    s.min(e)..s.max(e)
}
