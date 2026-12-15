//! Rich message bubble media cards (all 7 `MediaAttachmentKind` variants) and
//! formatted entity rendering (`Pre` copyable code blocks, interactive `Spoiler`, `Blockquote`, URLs).

use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{SQUIRCLE_CORNER_SMOOTHING, STICKER_ROUNDING_SIZE};
use luxurygram_domain::features::{DownloadCategory, MediaAttachmentKind, MediaMeta};
use luxurygram_domain::{CoreCommand, MessageRowSnapshot, is_unsafe_external_url};

use super::TimelineActions;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::icons::{UiIconRef, common_icons, inline_bytes_preview, render_ui_icon};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_media_attachment(
    ix: usize,
    msg: &MessageRowSnapshot,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<AnyElement> {
    let meta = msg.media.as_ref()?;
    let card = match meta.kind {
        MediaAttachmentKind::Photo | MediaAttachmentKind::Video => {
            render_photo_or_video(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Voice => {
            render_voice_note(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::VideoNote => {
            render_video_note(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Sticker => {
            render_sticker(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Document => {
            render_document(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::WebPage => render_webpage(meta, theme).into_any_element(),
        _ => div().into_any_element(),
    };
    Some(card)
}

fn render_photo_or_video(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let msg_id = msg.id;
    let load_cmd = Rc::clone(&actions.on_command);
    let open_lightbox = Rc::clone(&actions.on_open_overlay);
    let is_video = meta.kind == MediaAttachmentKind::Video;
    let box_bg = theme.rail_bg;
    let text_col = theme.text_secondary;
    let badge_text = match (is_video, meta.duration_secs, meta.width, meta.height) {
        (true, Some(secs), _, _) => format!("▶ Video {secs}s"),
        (true, None, _, _) => "▶ Video".to_owned(),
        (false, _, Some(w), Some(h)) => format!("🖼 Photo {w}×{h}"),
        (false, _, _, _) => "🖼 Photo".to_owned(),
    };
    let label_copy = badge_text.clone();
    let preview = inline_bytes_preview(
        meta.thumbnail_bytes.as_deref(),
        256.0,
        152.0,
        theme.menu_radius,
        move || {
            media_placeholder_box(
                256.0,
                124.0,
                theme_radius(8.0),
                &label_copy,
                box_bg,
                text_col,
            )
        },
    );

    div()
        .id(("media-pv", ix))
        .cursor_pointer()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .on_click(move |_, window, cx| {
            load_cmd(CoreCommand::LoadMediaViewer { id: msg_id });
            open_lightbox(ActiveOverlay::MediaViewer(msg_id), window, cx);
        })
        .when_some(meta.album_group_id, |el, gid| {
            el.child(pill_badge(
                SharedString::from(format!("Album #{gid}")),
                theme.accent_subtle,
                theme.accent,
            ))
        })
        .child(preview)
        .child(pill_badge(
            badge_text,
            theme.surface_elevated,
            theme.text_primary,
        ))
}

fn render_voice_note(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let msg_id = msg.id;
    let play_cmd = Rc::clone(&actions.on_command);
    let duration = meta.duration_secs.unwrap_or(0);
    let mut bars = div().flex().items_end().gap(px(2.0)).h(px(22.0));
    let samples = meta
        .waveform
        .as_deref()
        .unwrap_or(&[8, 16, 24, 14, 22, 10, 18, 12]);
    for sample in samples.iter().take(24) {
        let h_px = f32::from(sample & 0x1F) * 0.55 + 4.0;
        bars = bars.child(
            div()
                .w(px(3.0))
                .h(px(h_px))
                .rounded(px(1.5))
                .bg(theme.accent),
        );
    }

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(with_alpha(theme.surface_elevated, 0.7))
        .child(action_pill(
            ("voice-play", ix),
            "▶ Voice",
            ButtonVariant::Primary,
            theme,
            move |_, _, _| {
                play_cmd(CoreCommand::PlayVoiceOrAudio {
                    id: msg_id,
                    start_secs: 0,
                });
            },
        ))
        .child(bars)
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(11.0))
                .child(format!("{:02}:{:02}", duration / 60, duration % 60)),
        )
}

fn render_video_note(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let msg_id = msg.id;
    let load_cmd = Rc::clone(&actions.on_command);
    let open_lightbox = Rc::clone(&actions.on_open_overlay);
    let secs = meta.duration_secs.unwrap_or(0);
    let note_bg = theme.rail_bg;
    let accent_col = theme.accent;
    let preview = inline_bytes_preview(
        meta.thumbnail_bytes.as_deref(),
        120.0,
        120.0,
        999.0,
        move || media_placeholder_box(120.0, 120.0, 999.0, "◎ VideoNote", note_bg, accent_col),
    );

    div()
        .id(("media-vnote", ix))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .on_click(move |_, window, cx| {
            load_cmd(CoreCommand::LoadMediaViewer { id: msg_id });
            open_lightbox(ActiveOverlay::MediaViewer(msg_id), window, cx);
        })
        .child(preview)
        .child(pill_badge(
            SharedString::from(format!("Circle {secs}s")),
            theme.surface_elevated,
            theme.text_secondary,
        ))
}

fn render_sticker(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let msg_id = msg.id;
    let open_lightbox = Rc::clone(&actions.on_open_overlay);
    let bg = with_alpha(theme.surface_card, 0.65);
    let fg = theme.gold_badge;
    let label = meta.mime_type.as_deref().unwrap_or("Sticker").to_owned();
    let preview = inline_bytes_preview(
        meta.thumbnail_bytes.as_deref(),
        120.0,
        120.0,
        STICKER_ROUNDING_SIZE,
        move || media_placeholder_box(120.0, 108.0, STICKER_ROUNDING_SIZE, &label, bg, fg),
    );

    div()
        .id(("media-sticker", ix))
        .cursor_pointer()
        .rounded(px(STICKER_ROUNDING_SIZE))
        .on_click(move |_, window, cx| {
            open_lightbox(ActiveOverlay::MediaViewer(msg_id), window, cx);
        })
        .child(preview)
}

fn render_document(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let msg_id = msg.id;
    let dl_cmd = Rc::clone(&actions.on_command);
    let name = meta.file_name.as_deref().unwrap_or("attachment.bin");
    let size_text = meta.size_bytes.map_or_else(
        || "Unknown size".to_owned(),
        |b| format!("{} KB", (b / 1024).max(1)),
    );

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .p(px(8.0))
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.0))
                        .child(size_text),
                ),
        )
        .child(action_pill(
            ("doc-dl", ix),
            "Download",
            ButtonVariant::Primary,
            theme,
            move |_, _, _| {
                dl_cmd(CoreCommand::StartDownload {
                    id: msg_id,
                    category: DownloadCategory::Other,
                });
            },
        ))
        .child(render_ui_icon(
            UiIconRef::new(common_icons::DOWNLOAD, "↓", 14.0),
            theme.accent,
        ))
}

fn render_webpage(meta: &MediaMeta, theme: &LuxuryTheme) -> Div {
    let title = meta.webpage_title.as_deref().unwrap_or("Web Preview");
    let desc = meta.webpage_description.as_deref().unwrap_or("");
    let url = meta.webpage_url.as_deref().unwrap_or("");
    let unsafe_url = !url.is_empty() && is_unsafe_external_url(url);

    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .pl(px(8.0))
        .py(px(4.0))
        .border_l_2()
        .border_color(theme.accent)
        .child(
            div()
                .text_color(theme.accent)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .when(!desc.is_empty(), |el| {
            el.child(
                div()
                    .text_color(theme.text_secondary)
                    .text_size(px(11.5))
                    .child(desc.to_owned()),
            )
        })
        .when(!url.is_empty(), |el| {
            el.child(
                div()
                    .text_color(if unsafe_url {
                        theme.danger
                    } else {
                        theme.text_muted
                    })
                    .text_size(px(10.5))
                    .child(if unsafe_url {
                        format!("⚠ Unsafe: {url}")
                    } else {
                        url.to_owned()
                    }),
            )
        })
}

fn media_placeholder_box(
    w: f32,
    h: f32,
    radius: f32,
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label.to_owned())
        .into_any_element()
}

const fn theme_radius(r: f32) -> f32 {
    r
}
