//! Formatted entity rendering (`Pre` copyable code blocks, interactive `Spoiler`, `Blockquote`,
//! `MentionName`, and external scheme guards) for timeline message bubbles.

use std::rc::Rc;

use gpui::{
    Div, InteractiveElement as _, MouseButton, ParentElement, SharedString, Styled, div, px,
};
use luxurygram_domain::models::{EntityKind, EntitySpan};
use luxurygram_domain::settings::LuxurySettings;
use luxurygram_domain::{MessageRowSnapshot, is_unsafe_external_url};

use super::TimelineActions;
use crate::callbacks::ActiveFlag;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::fonts::luxury_mono_font;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_rich_entities_and_body(
    ix: usize,
    msg: &MessageRowSnapshot,
    spoiler_revealed: ActiveFlag,
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let text = msg.text.as_str();
    let entities = &msg.entities;
    let has_spoiler = entities.iter().any(|s| s.kind == EntityKind::Spoiler);
    let mut col = div().flex().flex_col().gap(px(4.0));

    if has_spoiler && !spoiler_revealed.is_active() {
        let msg_id = msg.id;
        let toggle = Rc::clone(&actions.on_toggle_spoiler);
        col = col.child(action_pill(
            ("msg-spoiler-reveal", ix),
            "••• Spoiler (Click to Reveal) •••",
            ButtonVariant::Secondary,
            theme,
            move |_, window, cx| toggle(msg_id, window, cx),
        ));
    } else if !text.is_empty() {
        for line in text.split('\n') {
            let content = if line.is_empty() { " " } else { line };
            col = col.child(
                div()
                    .text_color(theme.text_primary)
                    .text_size(theme.scaled_px(13.5))
                    .whitespace_normal()
                    .child(content.to_owned()),
            );
        }
        if has_spoiler {
            let msg_id = msg.id;
            let toggle = Rc::clone(&actions.on_toggle_spoiler);
            col = col.child(action_pill(
                ("msg-spoiler-hide", ix),
                "Hide Spoiler",
                ButtonVariant::Ghost,
                theme,
                move |_, window, cx| toggle(msg_id, window, cx),
            ));
        }
    }

    col = append_entity_cards(ix, text, entities, settings, theme, actions, col);
    col
}

fn append_entity_cards(
    ix: usize,
    text: &str,
    entities: &[EntitySpan],
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
    mut col: Div,
) -> Div {
    for (span_ix, span) in entities.iter().enumerate() {
        let slice = text.get(span.start..span.end).unwrap_or("");
        match span.kind {
            EntityKind::Pre => {
                col = col.child(render_pre_code_card(
                    ix, span_ix, text, slice, span, settings, theme, actions,
                ));
            }
            EntityKind::Blockquote | EntityKind::CollapsibleBlockquote if !slice.is_empty() => {
                col = col.child(
                    div()
                        .pl(px(8.0))
                        .py(px(3.0))
                        .border_l_2()
                        .border_color(theme.gold_badge)
                        .text_color(theme.text_secondary)
                        .text_size(px(12.0))
                        .child(slice.to_owned()),
                );
            }
            EntityKind::MentionName => {
                let id_tag = span.payload.as_deref().unwrap_or(slice);
                col = col.child(pill_badge(
                    SharedString::from(format!("Mention ID: {id_tag}")),
                    theme.accent_subtle,
                    theme.accent,
                ));
            }
            _ => {}
        }
    }

    if let Some(url) = entities.iter().find_map(|span| {
        if matches!(span.kind, EntityKind::Url | EntityKind::TextUrl) {
            let candidate = span
                .payload
                .as_deref()
                .or_else(|| text.get(span.start..span.end))?;
            if is_unsafe_external_url(candidate) {
                return Some(candidate);
            }
        }
        None
    }) {
        col = col.child(pill_badge(
            SharedString::from(format!("⚠ Unsafe scheme: {url}")),
            with_alpha(theme.danger, 0.18),
            theme.danger,
        ));
    }
    col
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders formatted monospace code block with interactive Copy trigger"
)]
fn render_pre_code_card(
    ix: usize,
    span_ix: usize,
    text: &str,
    slice: &str,
    span: &EntitySpan,
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let lang = span.payload.as_deref().unwrap_or("code");
    let code_copy = if !slice.is_empty() {
        slice.to_owned()
    } else if !text.is_empty() {
        text.to_owned()
    } else {
        span.payload.as_deref().unwrap_or("").to_owned()
    };
    let on_copy = Rc::clone(&actions.on_copy_clean_text);
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(8.0))
        .rounded(px(8.0))
        .bg(theme.rail_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(pill_badge(lang, theme.surface_elevated, theme.accent))
                .child(
                    action_pill(
                        ("pre-copy", ix * 100 + span_ix),
                        "Copy",
                        ButtonVariant::Ghost,
                        theme,
                        move |_, window, cx| {
                            cx.stop_propagation();
                            on_copy(code_copy.clone(), window, cx);
                        },
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    }),
                ),
        )
        .child(
            div()
                .font(luxury_mono_font(&settings.mono_font))
                .text_color(theme.text_secondary)
                .text_size(px(11.5))
                .child(if slice.is_empty() {
                    format!("mono: {}", settings.mono_font)
                } else {
                    slice.to_owned()
                }),
        )
}
