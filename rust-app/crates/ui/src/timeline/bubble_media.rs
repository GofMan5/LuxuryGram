//! Rich inline message bubble media (`Photo`, `Video`, `Voice`, `VideoNote`, `Sticker`,
//! `Document`, `WebPage`) rendering decoded image bytes with tdesktop-style time pill overlays.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{SQUIRCLE_CORNER_SMOOTHING, STICKER_ROUNDING_SIZE};
use luxurygram_domain::features::{DownloadCategory, MediaAttachmentKind, MediaMeta};
use luxurygram_domain::{CoreCommand, MessageRowSnapshot, MsgFlags, is_unsafe_external_url};

use super::TimelineActions;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::icons::{
    UiIconRef, common_icons, inline_bytes_preview, inline_media_image, render_ui_icon,
};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Clone, Copy, PartialEq, Eq)]
enum MediaStampMode {
    Overlaid,
    Inline,
}

pub(super) fn has_standalone_media_overlay(msg: &MessageRowSnapshot) -> bool {
    let Some(meta) = &msg.media else {
        return false;
    };
    matches!(
        meta.kind,
        MediaAttachmentKind::Photo | MediaAttachmentKind::Video | MediaAttachmentKind::Sticker
    ) && msg.text.trim().is_empty()
        && !msg.flags.intersects(MsgFlags::DELETED | MsgFlags::EDITED)
        && msg.reactions.is_empty()
}

pub(super) fn render_media_attachment(
    ix: usize,
    msg: &MessageRowSnapshot,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<AnyElement> {
    let meta = msg.media.as_ref()?;
    let stamp_mode = if has_standalone_media_overlay(msg) {
        MediaStampMode::Overlaid
    } else {
        MediaStampMode::Inline
    };
    let card = match meta.kind {
        MediaAttachmentKind::Photo | MediaAttachmentKind::Video => {
            render_photo_or_video(ix, msg, meta, stamp_mode, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Voice => {
            render_voice_note(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::VideoNote => {
            render_video_note(ix, msg, meta, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Sticker => {
            render_sticker(ix, msg, meta, stamp_mode, theme, actions).into_any_element()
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
    stamp_mode: MediaStampMode,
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
        (true, Some(secs), _, _) => format!("▶ {:02}:{:02}", secs / 60, secs % 60),
        (true, None, _, _) => "▶ Video".to_owned(),
        (false, _, Some(w), Some(h)) => format!("Photo {w}×{h}"),
        (false, _, _, _) => "Photo".to_owned(),
    };
    let placeholder_label = badge_text.clone();
    let inline_bytes = msg
        .media_bytes
        .as_deref()
        .or(meta.thumbnail_bytes.as_deref());
    let has_bytes = inline_bytes.is_some();
    let preview = inline_media_image(
        inline_bytes,
        340.0,
        340.0,
        10.0,
        meta.width,
        meta.height,
        move || media_placeholder_box(240.0, 140.0, 10.0, &placeholder_label, box_bg, text_col),
    );

    let frame = div()
        .relative()
        .overflow_hidden()
        .rounded(px(10.0))
        .child(preview)
        .when(is_video && has_bytes, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .left(px(8.0))
                    .px(px(7.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.56))
                    .text_color(gpui::rgba(0xFFFF_FFFF))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(badge_text.clone()),
            )
        })
        .when(stamp_mode == MediaStampMode::Overlaid, |el| {
            el.child(render_media_overlay_stamp(msg, theme))
        });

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
                theme.accent_hover,
            ))
        })
        .child(frame)
}

fn render_media_overlay_stamp(msg: &MessageRowSnapshot, theme: &LuxuryTheme) -> Div {
    let outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    div()
        .absolute()
        .bottom(px(6.0))
        .right(px(6.0))
        .flex()
        .items_center()
        .gap(px(3.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded_full()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.56))
        .text_color(gpui::rgba(0xFFFF_FFFF))
        .text_size(px(10.5))
        .child(msg.time_label.to_string())
        .when(outgoing, |el| {
            el.child(render_ui_icon(
                UiIconRef::new(common_icons::CHECKS, "✓✓", 11.0),
                theme.read_tick,
            ))
        })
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
                .bg(theme.accent_hover),
        );
    }

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(with_alpha(theme.input_bg, 0.65))
        .child(action_pill(
            ("voice-play", ix),
            "▶",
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
    let accent_col = theme.accent_hover;
    let inline_bytes = msg
        .media_bytes
        .as_deref()
        .or(meta.thumbnail_bytes.as_deref());
    let preview = inline_bytes_preview(inline_bytes, 192.0, 192.0, 999.0, move || {
        media_placeholder_box(192.0, 192.0, 999.0, "◎ VideoNote", note_bg, accent_col)
    });

    div()
        .id(("media-vnote", ix))
        .cursor_pointer()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(192.0))
        .h(px(192.0))
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(theme.border_subtle)
        .on_click(move |_, window, cx| {
            load_cmd(CoreCommand::LoadMediaViewer { id: msg_id });
            open_lightbox(ActiveOverlay::MediaViewer(msg_id), window, cx);
        })
        .child(preview)
        .child(
            div()
                .absolute()
                .bottom(px(8.0))
                .left(px(12.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded_full()
                .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.56))
                .text_color(gpui::rgba(0xFFFF_FFFF))
                .text_size(px(10.5))
                .child(format!("{:02}:{:02}", secs / 60, secs % 60)),
        )
}

fn render_sticker(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    stamp_mode: MediaStampMode,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let msg_id = msg.id;
    let open_lightbox = Rc::clone(&actions.on_open_overlay);
    let load_cmd = Rc::clone(&actions.on_command);
    let bg = with_alpha(theme.surface_card, 0.45);
    let fg = theme.text_secondary;
    let label = meta.mime_type.as_deref().unwrap_or("Sticker").to_owned();
    let inline_bytes = msg
        .media_bytes
        .as_deref()
        .or(meta.thumbnail_bytes.as_deref());
    let preview = inline_media_image(
        inline_bytes,
        180.0,
        180.0,
        STICKER_ROUNDING_SIZE,
        meta.width,
        meta.height,
        move || media_placeholder_box(132.0, 120.0, STICKER_ROUNDING_SIZE, &label, bg, fg),
    );

    div()
        .id(("media-sticker", ix))
        .cursor_pointer()
        .relative()
        .rounded(px(STICKER_ROUNDING_SIZE))
        .on_click(move |_, window, cx| {
            load_cmd(CoreCommand::LoadMediaViewer { id: msg_id });
            open_lightbox(ActiveOverlay::MediaViewer(msg_id), window, cx);
        })
        .child(preview)
        .when(stamp_mode == MediaStampMode::Overlaid, |el| {
            el.child(render_media_overlay_stamp(msg, theme))
        })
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
        .bg(with_alpha(theme.input_bg, 0.72))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.0))
                        .truncate()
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
            theme.accent_hover,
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
        .border_color(theme.accent_hover)
        .child(
            div()
                .text_color(theme.accent_hover)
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
