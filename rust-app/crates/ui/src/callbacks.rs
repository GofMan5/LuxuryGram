//! Shared callback type aliases and two-variant semantic UI state enums.

use std::rc::Rc;

use gpui::{App, MouseDownEvent, Window};
use luxurygram_domain::CoreCommand;

/// Closure invoked with window and GPUI app context without extra arguments.
pub type UiVoidCallback = Rc<dyn Fn(&mut Window, &mut App)>;

/// Closure invoked with a typed payload plus window and GPUI app context.
pub type UiValueCallback<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// Closure invoked with a GPUI mouse-down event, window, and app context.
pub type UiMouseCallback = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// Closure dispatching a domain [`CoreCommand`] to `crates/core`.
pub type CommandCallback = Rc<dyn Fn(CoreCommand)>;

/// Closure invoked when string text changes or submits inside [`LuxuryTextInput`](crate::components::LuxuryTextInput).
pub type TextCallback = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Closed two-variant indicator replacing raw `bool` parameters for active/inactive UI states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant active selection state replacing raw bool params"
)]
pub enum ActiveFlag {
    /// Row, chip, or button is not selected/active.
    #[default]
    Inactive,
    /// Row, chip, or button is currently active.
    Active,
}

impl ActiveFlag {
    /// Returns `true` when active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

impl From<bool> for ActiveFlag {
    fn from(active: bool) -> Self {
        if active { Self::Active } else { Self::Inactive }
    }
}
