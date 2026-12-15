//! Auxiliary composer drawers (`Formatting` / `EmojiStickers`) and staged attachment strip.

use std::rc::Rc;

use gpui::{Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;

use crate::callbacks::UiValueCallback;
use crate::components::widgets::{ButtonVariant, action_pill};
use crate::state::{ComposerDraftState, ComposerDrawer};
use crate::theme::LuxuryTheme;

const QUICK_EMOJIS: [&str; 12] = [
    "✨", "🔥", "💎", "👑", "👻", "🛡️", "⚡", "❤️", "👍", "😂", "👀", "🧹",
];

const FORMATTING_CHIPS: [(&str, &str); 5] = [
    ("B", "**bold**"),
    ("I", "_italic_"),
    ("</>", "`code`"),
    ("||", "||spoiler||"),
    ("❞", "> quote"),
];

pub(crate) fn render_attachments_strip(
    draft: &ComposerDraftState,
    theme: &LuxuryTheme,
    on_remove: &UiValueCallback<u64>,
) -> Option<Div> {
    if draft.attachments.is_empty() {
        return None;
    }

    let mut row = div().flex().items_center().gap(px(6.0)).flex_wrap();
    for item in &draft.attachments {
        let client_id = item.client_id;
        let remove = Rc::clone(on_remove);
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(theme.menu_radius))
                .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
                .bg(theme.surface_elevated)
                .border_1()
                .border_color(theme.border_subtle)
                .text_color(theme.text_primary)
                .text_size(px(11.5))
                .child(format!("{} ({})", item.file_name, item.size_label))
                .child(
                    div()
                        .id(("remove-attachment", client_id))
                        .cursor_pointer()
                        .text_color(theme.danger)
                        .on_click(move |_, window, cx| remove(client_id, window, cx))
                        .child("×"),
                ),
        );
    }
    Some(row)
}

pub(crate) fn render_auxiliary_drawer(
    drawer: ComposerDrawer,
    theme: &LuxuryTheme,
    on_insert: &UiValueCallback<&'static str>,
) -> Option<Div> {
    match drawer {
        ComposerDrawer::Closed => None,
        ComposerDrawer::Formatting => {
            let mut row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .p(px(6.0))
                .rounded(px(theme.menu_radius))
                .bg(theme.surface_card);
            for (ix, (label, snippet)) in FORMATTING_CHIPS.iter().enumerate() {
                let insert = Rc::clone(on_insert);
                let snip = *snippet;
                row = row.child(action_pill(
                    ("fmt-chip", ix),
                    *label,
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| insert(snip, window, cx),
                ));
            }
            Some(row)
        }
        ComposerDrawer::EmojiStickers => {
            let mut grid = div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_wrap()
                .p(px(6.0))
                .rounded(px(theme.menu_radius))
                .bg(theme.surface_card);
            for (ix, emoji) in QUICK_EMOJIS.iter().enumerate() {
                let insert = Rc::clone(on_insert);
                let em = *emoji;
                grid = grid.child(action_pill(
                    ("emoji-chip", ix),
                    em,
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| insert(em, window, cx),
                ));
            }
            Some(grid)
        }
    }
}
