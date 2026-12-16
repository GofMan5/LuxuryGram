//! `EntityInputHandler` IME composition, text shaping bounds, and GPUI `Render`
//! implementation for [`LuxuryTextInput`].

use std::ops::Range;

use gpui::{
    Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, InteractiveElement,
    IntoElement, MouseButton, PaintQuad, ParentElement, Pixels, Point, Render, Rgba, SharedString,
    Styled, TextAlign, TextRun, UTF16Selection, Window, canvas, div, point, px, rgb_to_hsla, size,
    utf8_to_utf16_offset, utf16_to_utf8_offset,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;

use super::{InputChromeMode, InputLineMode, InputMaskMode, LuxuryTextInput};
use crate::callbacks::ActiveFlag;
use crate::fonts::luxury_ui_font;
use crate::theme::{LuxuryTheme, with_alpha};

impl EntityInputHandler for LuxuryTextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<String> {
        let start = utf16_to_utf8_offset(&self.text, range_utf16.start);
        let end = utf16_to_utf8_offset(&self.text, range_utf16.end);
        let clamped_start = start.min(end);
        let clamped_end = start.max(end).min(self.text.len());
        *adjusted_range = Some(
            utf8_to_utf16_offset(&self.text, clamped_start)
                ..utf8_to_utf16_offset(&self.text, clamped_end),
        );
        Some(self.text[clamped_start..clamped_end].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<UTF16Selection> {
        let start = utf8_to_utf16_offset(&self.text, self.selected_range.start);
        let end = utf8_to_utf16_offset(&self.text, self.selected_range.end);
        Some(UTF16Selection {
            range: start..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| {
            utf8_to_utf16_offset(&self.text, range.start)
                ..utf8_to_utf16_offset(&self.text, range.end)
        })
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let replace_utf8 = match range_utf16 {
            Some(r) => {
                let s = utf16_to_utf8_offset(&self.text, r.start);
                let e = utf16_to_utf8_offset(&self.text, r.end);
                s.min(e)..s.max(e).min(self.text.len())
            }
            None => self
                .marked_range
                .clone()
                .unwrap_or_else(|| self.selected_range.clone()),
        };

        let normalized = match self.line_mode {
            InputLineMode::SingleLine => new_text.replace(['\r', '\n'], ""),
            InputLineMode::MultiLine => new_text.replace('\r', ""),
        };
        let insert_start = replace_utf8.start;
        self.text.replace_range(replace_utf8, &normalized);
        let cursor = insert_start.saturating_add(normalized.len());
        self.selected_range = cursor..cursor;
        self.marked_range = None;
        self.notify_changed(window, cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let replace_utf8 = match range_utf16 {
            Some(r) => {
                let s = utf16_to_utf8_offset(&self.text, r.start);
                let e = utf16_to_utf8_offset(&self.text, r.end);
                s.min(e)..s.max(e).min(self.text.len())
            }
            None => self
                .marked_range
                .clone()
                .unwrap_or_else(|| self.selected_range.clone()),
        };

        let insert_start = replace_utf8.start;
        self.text.replace_range(replace_utf8, new_text);
        let marked_end = insert_start.saturating_add(new_text.len());
        self.marked_range = if new_text.is_empty() {
            None
        } else {
            Some(insert_start..marked_end)
        };
        self.selected_range = match new_selected_range_utf16 {
            Some(sel) => {
                let s = insert_start.saturating_add(utf16_to_utf8_offset(new_text, sel.start));
                let e = insert_start.saturating_add(utf16_to_utf8_offset(new_text, sel.end));
                s.min(e)..s.max(e)
            }
            None => marked_end..marked_end,
        };
        self.notify_changed(window, cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Bounds<Pixels>> {
        let display = self.display_text();
        let line_height = px(20.0);
        let start_utf8 = utf16_to_utf8_offset(&self.text, range_utf16.start);
        let end_utf8 = utf16_to_utf8_offset(&self.text, range_utf16.end);

        let mapped_start =
            map_byte_index_for_mask(&self.text, &display, self.mask_mode, start_utf8);
        let mapped_end = map_byte_index_for_mask(&self.text, &display, self.mask_mode, end_utf8);

        let font_size = input_font_size(self.chrome_mode);
        let run = TextRun {
            len: display.len(),
            font: luxury_ui_font(),
            color: gpui::hsla(0.0, 0.0, 1.0, 1.0),
            ..Default::default()
        };
        let shaped = window
            .text_system()
            .shape_text(SharedString::from(display), font_size, &[run], None, None)
            .ok()?;
        let start_pos = shaped
            .visual_position_for_byte_index(mapped_start, line_height)
            .unwrap_or_default();
        let end_pos = shaped
            .visual_position_for_byte_index(mapped_end, line_height)
            .unwrap_or(start_pos);

        let width = (end_pos.x - start_pos.x).max(px(2.0));
        Some(Bounds::new(
            point(bounds.origin.x + start_pos.x, bounds.origin.y + start_pos.y),
            size(width, line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point_pos: Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        let display = self.display_text();
        let local = point(
            (point_pos.x - self.last_bounds.origin.x).max(px(0.0)),
            px(4.0),
        );
        let font_size = input_font_size(self.chrome_mode);
        let run = TextRun {
            len: display.len(),
            font: luxury_ui_font(),
            color: gpui::hsla(0.0, 0.0, 1.0, 1.0),
            ..Default::default()
        };
        let shaped = window
            .text_system()
            .shape_text(SharedString::from(display), font_size, &[run], None, None)
            .ok()?;
        let byte_ix = shaped
            .closest_byte_index_for_pixel_point(local, px(20.0))
            .unwrap_or_else(|edge| edge);
        Some(utf8_to_utf16_offset(
            &self.text,
            byte_ix.min(self.text.len()),
        ))
    }
}

struct PaintInputSpec {
    shown_text: SharedString,
    font_size_px: f32,
    text_color: Rgba,
    caret_color: Rgba,
    selection_bg: Rgba,
    sel_range: Range<usize>,
    cursor_byte: usize,
    empty_state: ActiveFlag,
    focused_state: ActiveFlag,
    marked_state: ActiveFlag,
}

const fn input_font_size_px(chrome_mode: InputChromeMode) -> f32 {
    match chrome_mode {
        InputChromeMode::Underline => 15.0,
        _ => 13.5,
    }
}

fn input_font_size(chrome_mode: InputChromeMode) -> Pixels {
    px(input_font_size_px(chrome_mode))
}

struct InputChromeMetrics {
    min_h: f32,
    bg: Rgba,
    border_col: Rgba,
    radius_px: f32,
    horiz_pad: f32,
    vert_pad: f32,
}

fn input_chrome_metrics(
    chrome_mode: InputChromeMode,
    line_mode: InputLineMode,
    focused: ActiveFlag,
    theme: &LuxuryTheme,
) -> InputChromeMetrics {
    let border = if focused.is_active() {
        theme.accent
    } else {
        theme.border_subtle
    };
    match chrome_mode {
        InputChromeMode::SearchPill => InputChromeMetrics {
            min_h: 34.0,
            bg: theme.input_bg,
            border_col: with_alpha(theme.border_subtle, 0.0),
            radius_px: 17.0,
            horiz_pad: 14.0,
            vert_pad: 4.0,
        },
        InputChromeMode::Borderless => InputChromeMetrics {
            min_h: 28.0,
            bg: with_alpha(theme.input_bg, 0.0),
            border_col: with_alpha(theme.border_subtle, 0.0),
            radius_px: 0.0,
            horiz_pad: 4.0,
            vert_pad: 2.0,
        },
        InputChromeMode::Underline => InputChromeMetrics {
            min_h: 40.0,
            bg: with_alpha(theme.input_bg, 0.0),
            border_col: if focused.is_active() {
                theme.accent_hover
            } else {
                with_alpha(theme.text_muted, 0.45)
            },
            radius_px: 0.0,
            horiz_pad: 2.0,
            vert_pad: 6.0,
        },
        _ => InputChromeMetrics {
            min_h: match line_mode {
                InputLineMode::SingleLine => 34.0,
                InputLineMode::MultiLine => 44.0,
            },
            bg: theme.input_bg,
            border_col: border,
            radius_px: theme.menu_radius,
            horiz_pad: 12.0,
            vert_pad: 6.0,
        },
    }
}

impl Render for LuxuryTextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = LuxuryTheme::of(cx);
        let focused = ActiveFlag::from(self.focus_handle.is_focused(window));
        let display = self.display_text();
        let empty = ActiveFlag::from(display.is_empty());
        let shown_text = if empty.is_active() {
            self.placeholder.clone()
        } else {
            SharedString::from(display.clone())
        };
        let text_color = if empty.is_active() {
            theme.text_muted
        } else {
            theme.text_primary
        };
        let metrics = input_chrome_metrics(self.chrome_mode, self.line_mode, focused, &theme);

        let spec = PaintInputSpec {
            shown_text,
            font_size_px: input_font_size_px(self.chrome_mode),
            text_color,
            caret_color: theme.accent,
            selection_bg: with_alpha(theme.accent, 0.25),
            sel_range: map_byte_range_for_mask(
                &self.text,
                &display,
                self.mask_mode,
                self.selected_range.clone(),
            ),
            cursor_byte: map_byte_index_for_mask(
                &self.text,
                &display,
                self.mask_mode,
                self.selected_range.end,
            ),
            empty_state: empty,
            focused_state: focused,
            marked_state: ActiveFlag::from(self.marked_range.is_some()),
        };

        let view = cx.entity();
        let focus_for_canvas = self.focus_handle.clone();
        let focus_for_click = self.focus_handle.clone();

        let base = div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_this, _ev, window, cx| {
                    window.focus(&focus_for_click, cx);
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_h(px(metrics.min_h))
            .px(px(metrics.horiz_pad))
            .py(px(metrics.vert_pad))
            .bg(metrics.bg);

        let container = match self.chrome_mode {
            InputChromeMode::Underline => {
                if focused.is_active() {
                    base.border_b_2().border_color(metrics.border_col)
                } else {
                    base.border_b_1().border_color(metrics.border_col)
                }
            }
            _ => base
                .rounded(px(metrics.radius_px))
                .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
                .border_1()
                .border_color(metrics.border_col),
        };

        container.child(build_input_canvas(view, focus_for_canvas, spec))
    }
}

fn build_input_canvas(
    view: gpui::Entity<LuxuryTextInput>,
    focus_for_canvas: FocusHandle,
    spec: PaintInputSpec,
) -> impl IntoElement {
    let view_for_prepaint = view.clone();
    canvas(
        move |bounds, _window, cx| {
            view_for_prepaint.update(cx, |this, _| {
                this.last_bounds = bounds;
            });
            bounds
        },
        move |bounds, _, window, cx| {
            window.handle_input(
                &focus_for_canvas,
                ElementInputHandler::new(bounds, view),
                cx,
            );
            paint_input_text(bounds, &spec, window, cx);
        },
    )
    .w_full()
    .h(px(22.0))
}

fn paint_input_text(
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

    if !spec.empty_state.is_active() && !spec.sel_range.is_empty() {
        for rect in shaped.selection_bounds(spec.sel_range.clone(), line_height) {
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
        let caret_x = if spec.empty_state.is_active() {
            px(0.0)
        } else {
            shaped
                .visual_position_for_byte_index(spec.cursor_byte, line_height)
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

fn map_byte_index_for_mask(
    raw: &str,
    masked: &str,
    mask_mode: InputMaskMode,
    raw_byte: usize,
) -> usize {
    match mask_mode {
        InputMaskMode::Plain => raw_byte.min(raw.len()),
        InputMaskMode::Password => {
            let char_idx = raw[..raw_byte.min(raw.len())].chars().count();
            masked
                .char_indices()
                .nth(char_idx)
                .map_or(masked.len(), |(b, _)| b)
        }
    }
}

fn map_byte_range_for_mask(
    raw: &str,
    masked: &str,
    mask_mode: InputMaskMode,
    raw_range: Range<usize>,
) -> Range<usize> {
    let s = map_byte_index_for_mask(raw, masked, mask_mode, raw_range.start);
    let e = map_byte_index_for_mask(raw, masked, mask_mode, raw_range.end);
    s.min(e)..s.max(e)
}
