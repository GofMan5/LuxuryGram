//! Formatted entity rendering (`Pre` monospace code blocks without duplication,
//! inline `Spoiler` masks, `Url`/`TextUrl`, `Mention`, inline `Code`, `Bold`/`Italic`/`Strike`,
//! `Blockquote`, and external scheme guards) matching Telegram Desktop (`tdesktop`).

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Div, FontWeight, InteractiveElement as _, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_domain::models::{EntityKind, EntitySpan};
use luxurygram_domain::settings::LuxurySettings;
use luxurygram_domain::{MessageRowSnapshot, MsgFlags, is_unsafe_external_url};

use super::TimelineActions;
use super::bubble::MsgDirection;
use crate::callbacks::ActiveFlag;
use crate::components::widgets::pill_badge;
use crate::fonts::luxury_mono_font;
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Clone, Copy)]
struct StyledChunk<'a> {
    text: &'a str,
    kind: Option<EntityKind>,
}

/// Returns `true` when `msg` qualifies for compact single-line inline body + footer layout.
pub(super) fn supports_inline_compact_footer(msg: &MessageRowSnapshot) -> bool {
    msg.media.is_none()
        && msg.reply_preview.is_none()
        && msg.translated_text.is_none()
        && msg.reactions.is_empty()
        && msg.entities.is_empty()
        && !msg.flags.contains(MsgFlags::DELETED)
        && !msg.text.is_empty()
        && !msg.text.contains('\n')
        && msg.text.chars().count() <= 44
}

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
    let dir = MsgDirection::from_flags(msg.flags);
    let mut col = div().flex().flex_col().gap(theme.scaled_px(4.0));

    let pre_spans = collect_sorted_pre_spans(text, entities);
    let mut cursor = 0usize;

    for (pre_ix, span) in pre_spans.iter().enumerate() {
        if let Some(before) = text.get(cursor..span.start)
            && !before.trim_matches('\n').is_empty()
        {
            col = append_text_paragraphs(
                col,
                before.trim_end_matches('\n'),
                cursor,
                entities,
                spoiler_revealed,
                dir,
                ix,
                settings,
                theme,
                actions,
            );
        }
        let code_slice = text.get(span.start..span.end).unwrap_or("");
        col = col.child(render_pre_code_card(
            ix, pre_ix, text, code_slice, span, settings, theme, actions,
        ));
        cursor = span.end;
    }

    if let Some(tail) = text.get(cursor..)
        && !tail.trim_matches('\n').is_empty()
    {
        let trimmed = if cursor > 0 {
            tail.trim_start_matches('\n')
        } else {
            tail
        };
        if !trimmed.is_empty() {
            col = append_text_paragraphs(
                col,
                trimmed,
                cursor + (tail.len().saturating_sub(trimmed.len())),
                entities,
                spoiler_revealed,
                dir,
                ix,
                settings,
                theme,
                actions,
            );
        }
    }

    append_blockquotes_and_mentions(text, entities, dir, theme, col)
}

fn collect_sorted_pre_spans<'a>(text: &str, entities: &'a [EntitySpan]) -> Vec<&'a EntitySpan> {
    let mut list: Vec<&EntitySpan> = entities
        .iter()
        .filter(|span| {
            span.kind == EntityKind::Pre
                && span.start < span.end
                && span.end <= text.len()
                && text.is_char_boundary(span.start)
                && text.is_char_boundary(span.end)
        })
        .collect();
    list.sort_by_key(|span| span.start);

    let mut deduped = Vec::with_capacity(list.len());
    let mut last_end = 0usize;
    for span in list {
        if span.start >= last_end {
            last_end = span.end;
            deduped.push(span);
        }
    }
    deduped
}

#[expect(
    clippy::too_many_arguments,
    reason = "maps paragraph line slices with active entity spans onto GPUI styled runs"
)]
fn append_text_paragraphs(
    mut col: Div,
    segment: &str,
    base_offset: usize,
    entities: &[EntitySpan],
    spoiler_revealed: ActiveFlag,
    dir: MsgDirection,
    ix: usize,
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let seg_end = base_offset + segment.len();
    let has_inline_entities = entities.iter().any(|span| {
        !matches!(
            span.kind,
            EntityKind::Pre | EntityKind::Blockquote | EntityKind::CollapsibleBlockquote
        ) && span.start < seg_end
            && span.end > base_offset
    });

    if !has_inline_entities {
        for line in segment.split('\n') {
            let content = if line.is_empty() { " " } else { line };
            col = col.child(
                div()
                    .text_color(theme.text_primary)
                    .text_size(theme.scaled_px(13.5))
                    .whitespace_normal()
                    .child(content.to_owned()),
            );
        }
        return col;
    }

    let mut line_offset = base_offset;
    for (line_ix, line) in segment.split('\n').enumerate() {
        let line_end = line_offset + line.len();
        if line.is_empty() {
            col = col.child(div().h(theme.scaled_px(6.0)));
        } else {
            col = col.child(render_inline_entity_line(
                ix * 1000 + line_ix,
                line,
                line_offset,
                line_end,
                entities,
                spoiler_revealed,
                dir,
                settings,
                theme,
                actions,
            ));
        }
        line_offset = line_end + 1;
    }
    col
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders single line of mixed plain text and inline spans with word-level wrap"
)]
fn render_inline_entity_line(
    line_key: usize,
    line: &str,
    line_start: usize,
    line_end: usize,
    entities: &[EntitySpan],
    spoiler_revealed: ActiveFlag,
    dir: MsgDirection,
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let mut active: Vec<&EntitySpan> = entities
        .iter()
        .filter(|span| {
            !matches!(
                span.kind,
                EntityKind::Pre
                    | EntityKind::Blockquote
                    | EntityKind::CollapsibleBlockquote
                    | EntityKind::MentionName
            ) && span.start < line_end
                && span.end > line_start
        })
        .collect();
    active.sort_by_key(|span| span.start);

    let mut chunks: Vec<StyledChunk<'_>> = Vec::new();
    let mut rel_pos = 0usize;
    for span in active {
        let s_rel = span.start.saturating_sub(line_start).min(line.len());
        let e_rel = span.end.saturating_sub(line_start).min(line.len());
        if s_rel < e_rel && line.is_char_boundary(s_rel) && line.is_char_boundary(e_rel) {
            if s_rel > rel_pos
                && let Some(plain) = line.get(rel_pos..s_rel)
            {
                chunks.push(StyledChunk {
                    text: plain,
                    kind: None,
                });
            }
            if s_rel >= rel_pos {
                if let Some(styled) = line.get(s_rel..e_rel) {
                    chunks.push(StyledChunk {
                        text: styled,
                        kind: Some(span.kind),
                    });
                }
                rel_pos = e_rel;
            }
        }
    }
    if rel_pos < line.len()
        && let Some(tail) = line.get(rel_pos..)
    {
        chunks.push(StyledChunk {
            text: tail,
            kind: None,
        });
    }

    let line_h = theme.scaled_px(20.0);
    let space_gap = theme.scaled_px(4.0);
    let mut row = div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap_y(theme.scaled_px(2.0))
        .w_full()
        .min_w_0();
    for (chunk_ix, chunk) in chunks.into_iter().enumerate() {
        row = append_styled_chunk_words(
            row,
            line_key * 100 + chunk_ix,
            chunk,
            spoiler_revealed,
            dir,
            line_h,
            space_gap,
            settings,
            theme,
            actions,
        );
    }
    row
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders word-level inline fragments on a uniform baseline inside flex_wrap rows"
)]
fn append_styled_chunk_words(
    row: Div,
    chunk_key: usize,
    chunk: StyledChunk<'_>,
    spoiler_revealed: ActiveFlag,
    dir: MsgDirection,
    line_h: gpui::Pixels,
    space_gap: gpui::Pixels,
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let font_px = theme.scaled_px(13.5);
    match chunk.kind {
        Some(EntityKind::Spoiler) => {
            let revealed = spoiler_revealed.is_active();
            let display = if revealed {
                chunk.text.to_owned()
            } else {
                "•".repeat(chunk.text.chars().count().clamp(4, 14))
            };
            let spoiler_bg = if revealed {
                with_alpha(theme.text_primary, 0.08)
            } else {
                with_alpha(theme.text_secondary, 0.34)
            };
            row.child(
                div()
                    .h(line_h)
                    .flex()
                    .items_center()
                    .line_height(line_h)
                    .px(px(5.0))
                    .rounded(px(4.0))
                    .bg(spoiler_bg)
                    .text_color(if revealed {
                        theme.text_primary
                    } else {
                        theme.text_secondary
                    })
                    .text_size(font_px)
                    .whitespace_nowrap()
                    .child(display),
            )
        }
        Some(EntityKind::Url | EntityKind::TextUrl | EntityKind::Mention) => {
            let link_color = if dir.is_outgoing() {
                gpui::rgba(0x9FD2_FFFF)
            } else {
                theme.active_text
            };
            let copy_val = chunk.text.to_owned();
            let on_copy = Rc::clone(&actions.on_copy_clean_text);
            row.child(
                div()
                    .id(("entity-link", chunk_key))
                    .h(line_h)
                    .flex()
                    .items_center()
                    .line_height(line_h)
                    .max_w_full()
                    .overflow_hidden()
                    .cursor_pointer()
                    .text_color(link_color)
                    .text_size(font_px)
                    .whitespace_nowrap()
                    .hover(Styled::underline)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on_copy(copy_val.clone(), window, cx);
                    })
                    .child(chunk.text.to_owned()),
            )
        }
        Some(EntityKind::Code) => row.child(
            div()
                .h(line_h)
                .flex()
                .items_center()
                .line_height(line_h)
                .px(px(4.0))
                .rounded(px(4.0))
                .bg(with_alpha(theme.window_bg, 0.45))
                .font(luxury_mono_font(&settings.mono_font))
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(12.5))
                .whitespace_nowrap()
                .child(chunk.text.to_owned()),
        ),
        _ => append_plain_word_runs(row, chunk, line_h, space_gap, theme),
    }
}

fn append_plain_word_runs(
    mut row: Div,
    chunk: StyledChunk<'_>,
    line_h: gpui::Pixels,
    space_gap: gpui::Pixels,
    theme: &LuxuryTheme,
) -> Div {
    let font_px = theme.scaled_px(13.5);
    let parts: Vec<&str> = chunk.text.split(' ').collect();
    let last_ix = parts.len().saturating_sub(1);
    for (part_ix, word) in parts.iter().enumerate() {
        if word.is_empty() {
            continue;
        }
        let has_leading_space = part_ix > 0 && parts.get(part_ix - 1).is_some_and(|p| p.is_empty());
        let has_trailing_space = part_ix < last_ix;
        let mut el = div()
            .h(line_h)
            .flex()
            .items_center()
            .line_height(line_h)
            .whitespace_nowrap()
            .text_size(font_px)
            .text_color(if chunk.kind == Some(EntityKind::Strike) {
                theme.text_secondary
            } else {
                theme.text_primary
            })
            .when(has_leading_space, |d| d.ml(space_gap))
            .when(has_trailing_space, |d| d.mr(space_gap));
        if chunk.kind == Some(EntityKind::Bold) {
            el = el.font_weight(FontWeight::BOLD);
        } else if chunk.kind == Some(EntityKind::Underline) {
            el = el.underline();
        } else if chunk.kind == Some(EntityKind::Strike) {
            el = el.line_through();
        }
        row = row.child(el.child((*word).to_owned()));
    }
    row
}

fn append_blockquotes_and_mentions(
    text: &str,
    entities: &[EntitySpan],
    dir: MsgDirection,
    theme: &LuxuryTheme,
    mut col: Div,
) -> Div {
    let quote_accent = if dir.is_outgoing() {
        gpui::rgba(0x9FD2_FFFF)
    } else {
        theme.accent_hover
    };
    let quote_bg = if dir.is_outgoing() {
        with_alpha(gpui::rgba(0xFFFF_FFFF), 0.10)
    } else {
        with_alpha(theme.accent, 0.11)
    };

    for span in entities {
        let slice = text.get(span.start..span.end).unwrap_or("");
        match span.kind {
            EntityKind::Blockquote | EntityKind::CollapsibleBlockquote if !slice.is_empty() => {
                col = col.child(
                    div()
                        .w_full()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .border_l_2()
                        .border_color(quote_accent)
                        .bg(quote_bg)
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(12.5))
                        .child(slice.to_owned()),
                );
            }
            EntityKind::MentionName => {
                let id_tag = span.payload.as_deref().unwrap_or(slice);
                col = col.child(pill_badge(
                    SharedString::from(format!("ID: {id_tag}")),
                    theme.accent_subtle,
                    theme.accent_hover,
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

/// Interactive click-to-reveal bar for messages containing spoiler entities.
pub(super) fn render_spoiler_reveal_chip(
    ix: usize,
    msg: &MessageRowSnapshot,
    spoiler_revealed: ActiveFlag,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<gpui::Stateful<Div>> {
    let has_spoiler = msg.entities.iter().any(|s| s.kind == EntityKind::Spoiler);
    if !has_spoiler {
        return None;
    }
    let msg_id = msg.id;
    let toggle = Rc::clone(&actions.on_toggle_spoiler);
    let label = if spoiler_revealed.is_active() {
        "Hide spoiler"
    } else {
        "Reveal spoiler"
    };
    let hover_bg = with_alpha(theme.accent, 0.20);

    Some(
        div()
            .id(("msg-spoiler-toggle", ix))
            .cursor_pointer()
            .self_start()
            .px(px(7.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .bg(with_alpha(theme.accent, 0.12))
            .hover(move |s| s.bg(hover_bg))
            .text_color(theme.active_text)
            .text_size(theme.scaled_px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                toggle(msg_id, window, cx);
            })
            .child(label),
    )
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
    let hover_bg = with_alpha(theme.text_primary, 0.10);

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .w_full()
        .p(theme.scaled_px(8.0))
        .rounded(px(6.0))
        .border_l_2()
        .border_color(theme.accent_hover)
        .bg(with_alpha(theme.window_bg, 0.56))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .pb(px(2.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_color(theme.accent_hover)
                        .text_size(theme.scaled_px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(lang.to_owned()),
                )
                .child(
                    div()
                        .id(("pre-copy", ix * 100 + span_ix))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(5.0))
                        .py(px(1.5))
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_bg))
                        .text_color(theme.text_secondary)
                        .text_size(theme.scaled_px(10.5))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_copy(code_copy.clone(), window, cx);
                        })
                        .child(render_ui_icon(
                            UiIconRef::new(common_icons::COPY, "⧉", theme.scaled(11.0)),
                            theme.text_secondary,
                        ))
                        .child("Copy"),
                ),
        )
        .child(
            div()
                .font(luxury_mono_font(&settings.mono_font))
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(12.0))
                .whitespace_normal()
                .child(if slice.is_empty() {
                    format!("mono: {}", settings.mono_font)
                } else {
                    slice.to_owned()
                }),
        )
}
