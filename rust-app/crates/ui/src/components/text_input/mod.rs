//! Native GPUI text input supporting UTF-16 IME composition, caret geometry,
//! password masking, multiline compose mode, and `zxcvbn-translit` secret feedback.

mod ime_render;
mod paint;

use std::ops::Range;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    App, Bounds, ClipboardItem, Context, FocusHandle, Focusable, KeyDownEvent, Pixels,
    SharedString, Window, utf8_to_utf16_offset,
};
use luxurygram_zxcvbn_translit::map_word;

use crate::callbacks::TextCallback;

/// Single-line vs multi-line editing behavior for [`LuxuryTextInput`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant line input behavior selector"
)]
pub enum InputLineMode {
    /// Enter submits immediately (`Search`, `Phone`, `OTP`, `2FA`, `CommandPalette`).
    #[default]
    SingleLine,
    /// `Shift+Enter` inserts newline while bare `Enter` submits (`Composer`).
    MultiLine,
}

/// Clear vs masked display rendering for [`LuxuryTextInput`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant input visibility selector"
)]
pub enum InputMaskMode {
    /// Normal cleartext display.
    #[default]
    Plain,
    /// Displays `•` bullets visually while preserving real UTF-8 bytes internally.
    Password,
}

/// Visual chrome preset for [`LuxuryTextInput`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InputChromeMode {
    /// Elevated bordered field for auth/settings inputs.
    #[default]
    Boxed,
    /// Rounded pill fill (`#242F3D`) matching Telegram Desktop's dialog search field.
    SearchPill,
    /// Full-width borderless popup search bar with left lens icon and `1px` bottom hairline.
    SearchFlat,
    /// Flat borderless input embedded cleanly inside the `46px` composer bar.
    Borderless,
    /// Flat Telegram Desktop bottom-border field (`border_b_1` / accent `border_b_2`) for intro forms.
    Underline,
}

/// Strength classification for 2FA passwords and passcodes powered by `zxcvbn-translit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SecretStrengthLevel {
    /// Empty or trivially short (`< 6` chars).
    Weak,
    /// Moderate entropy or keyboard-transliterated Russian dictionary hit.
    Fair,
    /// Strong multi-class secret.
    Strong,
}

/// Evaluation summary for user passcodes or cloud passwords.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStrengthReport {
    /// Qualitative rating.
    pub level: SecretStrengthLevel,
    /// Whether `luxurygram-zxcvbn-translit` mapped a Cyrillic keyboard pattern (weakening hint).
    pub keyboard_translit_hit: Option<CompactString>,
}

/// Evaluates secret quality using length, character classes, and `luxurygram-zxcvbn-translit`.
#[must_use]
pub fn assess_secret_strength(secret: &str) -> SecretStrengthReport {
    let translit = map_word(secret.as_bytes()).map(CompactString::from);
    let char_count = secret.chars().count();
    let has_upper = secret.chars().any(char::is_uppercase);
    let has_lower = secret.chars().any(char::is_lowercase);
    let has_digit = secret.chars().any(|c| c.is_ascii_digit());
    let has_symbol = secret.chars().any(|c| !c.is_alphanumeric());
    let class_count =
        u8::from(has_upper) + u8::from(has_lower) + u8::from(has_digit) + u8::from(has_symbol);

    let level = if char_count < 6 {
        SecretStrengthLevel::Weak
    } else if char_count >= 12 && class_count >= 3 && translit.is_none() {
        SecretStrengthLevel::Strong
    } else {
        SecretStrengthLevel::Fair
    };

    SecretStrengthReport {
        level,
        keyboard_translit_hit: translit,
    }
}

/// Reusable GPUI text field with full [`EntityInputHandler`](gpui::EntityInputHandler) support.
pub struct LuxuryTextInput {
    pub(super) id: SharedString,
    pub(super) focus_handle: FocusHandle,
    pub(super) text: String,
    pub(super) placeholder: SharedString,
    pub(super) selected_range: Range<usize>,
    pub(super) selection_reversed: bool,
    pub(super) marked_range: Option<Range<usize>>,
    pub(super) line_mode: InputLineMode,
    pub(super) mask_mode: InputMaskMode,
    pub(super) chrome_mode: InputChromeMode,
    pub(super) last_bounds: Bounds<Pixels>,
    pub(super) on_change: Option<TextCallback>,
    pub(super) on_submit: Option<TextCallback>,
}

impl std::fmt::Debug for LuxuryTextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuxuryTextInput")
            .field("id", &self.id)
            .field("text_len", &self.text.len())
            .field("selected_range", &self.selected_range)
            .field("marked_range", &self.marked_range)
            .field("line_mode", &self.line_mode)
            .field("mask_mode", &self.mask_mode)
            .finish_non_exhaustive()
    }
}

impl Focusable for LuxuryTextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl LuxuryTextInput {
    /// Creates a new input entity backed by `cx.focus_handle()`.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        line_mode: InputLineMode,
        mask_mode: InputMaskMode,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            text: String::new(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            line_mode,
            mask_mode,
            chrome_mode: InputChromeMode::Boxed,
            last_bounds: Bounds::default(),
            on_change: None,
            on_submit: None,
        }
    }

    /// Configures visual container chrome ([`InputChromeMode`]).
    pub fn set_chrome_mode(&mut self, mode: InputChromeMode) {
        self.chrome_mode = mode;
    }

    /// Updates placeholder text dynamically when locale changes (`"Search"` / `"Поиск"`, etc.).
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    /// Toggles cleartext vs masked bullet display (`Eye` show/hide password control).
    pub fn set_mask_mode(&mut self, mode: InputMaskMode, cx: &mut Context<'_, Self>) {
        self.mask_mode = mode;
        cx.notify();
    }

    /// Returns the active [`InputMaskMode`].
    #[must_use]
    pub const fn mask_mode(&self) -> InputMaskMode {
        self.mask_mode
    }

    /// Attaches a callback fired whenever the text mutates.
    pub fn set_on_change(&mut self, callback: impl Fn(&str, &mut Window, &mut App) + 'static) {
        self.on_change = Some(Rc::new(callback));
    }

    /// Attaches a submit callback triggered on Enter (single-line) or bare Enter (multi-line).
    pub fn set_on_submit(&mut self, callback: impl Fn(&str, &mut Window, &mut App) + 'static) {
        self.on_submit = Some(Rc::new(callback));
    }

    /// Returns the current raw UTF-8 text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the active placeholder copy displayed when the field is empty.
    #[must_use]
    pub fn placeholder(&self) -> &str {
        self.placeholder.as_ref()
    }

    /// Returns the current normalized UTF-8 byte selection range (`start <= end`, char-aligned).
    #[must_use]
    pub fn selected_byte_range(&self) -> Range<usize> {
        normalize_byte_range(&self.text, self.selected_range.clone())
    }

    /// Returns the active IME composition UTF-8 range if composing.
    #[must_use]
    pub fn marked_byte_range(&self) -> Option<Range<usize>> {
        self.marked_range
            .clone()
            .map(|r| normalize_byte_range(&self.text, r))
    }

    /// Replaces the field contents programmatically and moves the cursor to the end.
    pub fn set_text(&mut self, value: &str, cx: &mut Context<'_, Self>) {
        self.text.clear();
        self.text.push_str(value);
        let len = self.text.len();
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        cx.notify();
    }

    /// Clears the text field completely.
    pub fn clear(&mut self, cx: &mut Context<'_, Self>) {
        self.set_text("", cx);
    }

    /// Inserts `snippet` at the current caret or replaces the active selection.
    pub fn insert_at_cursor(
        &mut self,
        snippet: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        use gpui::EntityInputHandler as _;
        let safe_sel = self.selected_byte_range();
        let range_utf16 = utf8_to_utf16_offset(&self.text, safe_sel.start)
            ..utf8_to_utf16_offset(&self.text, safe_sel.end);
        self.replace_text_in_range(Some(range_utf16), snippet, window, cx);
    }

    pub(super) fn display_text(&self) -> String {
        match self.mask_mode {
            InputMaskMode::Plain => self.text.clone(),
            InputMaskMode::Password => "•".repeat(self.text.chars().count()),
        }
    }

    pub(super) fn active_cursor_byte(&self) -> usize {
        let safe = self.selected_byte_range();
        if self.selection_reversed {
            safe.start
        } else {
            safe.end
        }
    }

    pub(super) fn notify_changed(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(cb) = &self.on_change {
            let cb_ref = Rc::clone(cb);
            let current = self.text.clone();
            window.defer(cx, move |window, cx| cb_ref(&current, window, cx));
        }
    }

    fn trigger_submit(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(cb) = &self.on_submit {
            let cb_ref = Rc::clone(cb);
            let current = self.text.clone();
            window.defer(cx, move |window, cx| cb_ref(&current, window, cx));
        }
    }

    pub(crate) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let ctrl_like = mods.control || mods.platform;
        let extend = if mods.shift {
            SelectionMoveMode::Extend
        } else {
            SelectionMoveMode::Collapse
        };
        match event.keystroke.key.as_str() {
            "backspace" => self.delete_backward(window, cx),
            "delete" => self.delete_forward(window, cx),
            "left" => self.move_left(extend, cx),
            "right" => self.move_right(extend, cx),
            "home" => self.move_home(extend, cx),
            "end" => self.move_end(extend, cx),
            "enter" => {
                if self.line_mode == InputLineMode::MultiLine && mods.shift {
                    self.insert_at_cursor("\n", window, cx);
                } else {
                    self.trigger_submit(window, cx);
                }
            }
            "a" if ctrl_like => {
                self.selected_range = 0..self.text.len();
                self.selection_reversed = false;
                cx.notify();
            }
            "c" if ctrl_like => self.copy_selection(cx),
            "x" if ctrl_like => {
                self.copy_selection(cx);
                self.delete_selection(window, cx);
            }
            "v" if ctrl_like => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let sanitized = match self.line_mode {
                        InputLineMode::SingleLine => text.replace(['\r', '\n'], " "),
                        InputLineMode::MultiLine => text.replace('\r', ""),
                    };
                    self.insert_at_cursor(&sanitized, window, cx);
                }
            }
            _ => {}
        }
    }

    fn copy_selection(&self, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        if self.mask_mode == InputMaskMode::Password || safe.is_empty() {
            return;
        }
        if let Some(slice) = self.text.get(safe) {
            cx.write_to_clipboard(ClipboardItem::new_string(slice.to_owned()));
        }
    }

    fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        if safe.is_empty() {
            return;
        }
        let start = safe.start;
        self.text.replace_range(safe, "");
        self.selected_range = start..start;
        self.selection_reversed = false;
        self.marked_range = None;
        self.notify_changed(window, cx);
        cx.notify();
    }

    fn delete_backward(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        if !safe.is_empty() {
            self.delete_selection(window, cx);
            return;
        }
        let cursor = safe.start;
        if cursor == 0 {
            return;
        }
        let prev = prev_char_boundary(&self.text, cursor);
        let del = normalize_byte_range(&self.text, prev..cursor);
        let next_pos = del.start;
        self.text.replace_range(del, "");
        self.selected_range = next_pos..next_pos;
        self.selection_reversed = false;
        self.marked_range = None;
        self.notify_changed(window, cx);
        cx.notify();
    }

    fn delete_forward(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        if !safe.is_empty() {
            self.delete_selection(window, cx);
            return;
        }
        let cursor = safe.start;
        if cursor >= self.text.len() {
            return;
        }
        let next = next_char_boundary(&self.text, cursor);
        let del = normalize_byte_range(&self.text, cursor..next);
        self.text.replace_range(del, "");
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        self.notify_changed(window, cx);
        cx.notify();
    }

    fn move_left(&mut self, extend: SelectionMoveMode, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        match extend {
            SelectionMoveMode::Collapse => {
                let next_pos = if safe.is_empty() {
                    prev_char_boundary(&self.text, safe.start)
                } else {
                    safe.start
                };
                self.selected_range = next_pos..next_pos;
                self.selection_reversed = false;
            }
            SelectionMoveMode::Extend => {
                let anchor = if self.selection_reversed {
                    safe.end
                } else {
                    safe.start
                };
                let caret = if self.selection_reversed {
                    safe.start
                } else {
                    safe.end
                };
                let next_caret = prev_char_boundary(&self.text, caret);
                self.selection_reversed = next_caret < anchor;
                self.selected_range = next_caret.min(anchor)..next_caret.max(anchor);
            }
        }
        cx.notify();
    }

    fn move_right(&mut self, extend: SelectionMoveMode, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        match extend {
            SelectionMoveMode::Collapse => {
                let next_pos = if safe.is_empty() {
                    next_char_boundary(&self.text, safe.end)
                } else {
                    safe.end
                };
                self.selected_range = next_pos..next_pos;
                self.selection_reversed = false;
            }
            SelectionMoveMode::Extend => {
                let anchor = if self.selection_reversed {
                    safe.end
                } else {
                    safe.start
                };
                let caret = if self.selection_reversed {
                    safe.start
                } else {
                    safe.end
                };
                let next_caret = next_char_boundary(&self.text, caret);
                self.selection_reversed = next_caret < anchor;
                self.selected_range = next_caret.min(anchor)..next_caret.max(anchor);
            }
        }
        cx.notify();
    }

    fn move_home(&mut self, extend: SelectionMoveMode, cx: &mut Context<'_, Self>) {
        let safe = self.selected_byte_range();
        match extend {
            SelectionMoveMode::Collapse => {
                self.selected_range = 0..0;
                self.selection_reversed = false;
            }
            SelectionMoveMode::Extend => {
                let anchor = if self.selection_reversed {
                    safe.end
                } else {
                    safe.start
                };
                self.selected_range = 0..anchor;
                self.selection_reversed = anchor > 0;
            }
        }
        cx.notify();
    }

    fn move_end(&mut self, extend: SelectionMoveMode, cx: &mut Context<'_, Self>) {
        let end = self.text.len();
        let safe = self.selected_byte_range();
        match extend {
            SelectionMoveMode::Collapse => {
                self.selected_range = end..end;
                self.selection_reversed = false;
            }
            SelectionMoveMode::Extend => {
                let anchor = if self.selection_reversed {
                    safe.end
                } else {
                    safe.start
                };
                self.selected_range = anchor..end;
                self.selection_reversed = false;
            }
        }
        cx.notify();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectionMoveMode {
    Collapse,
    Extend,
}

pub(super) fn snap_char_boundary(s: &str, idx: usize) -> usize {
    let mut pos = idx.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

pub(super) fn normalize_byte_range(s: &str, range: Range<usize>) -> Range<usize> {
    let a = snap_char_boundary(s, range.start);
    let b = snap_char_boundary(s, range.end);
    a.min(b)..a.max(b)
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let safe_idx = snap_char_boundary(s, idx);
    if safe_idx == 0 {
        return 0;
    }
    snap_char_boundary(s, safe_idx - 1)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let safe_idx = snap_char_boundary(s, idx);
    if safe_idx >= s.len() {
        return s.len();
    }
    let mut pos = safe_idx.saturating_add(1);
    while pos < s.len() && !s.is_char_boundary(pos) {
        pos += 1;
    }
    pos.min(s.len())
}
