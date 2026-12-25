//! Rich inline message bubble media (`Photo`, `Video`, `Voice`, `VideoNote`, `Sticker`,
//! `Document`, `WebPage`) faithfully matching Telegram Desktop (`tdesktop`) geometry & icons.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::STICKER_ROUNDING_SIZE;
use luxurygram_domain::features::{DownloadCategory, MediaAttachmentKind, MediaMeta};
use luxurygram_domain::{CoreCommand, MessageRowSnapshot, MsgFlags, is_unsafe_external_url};

use super::TimelineActions;
use super::bubble::{BubbleRenderCtx, MsgDirection};
use crate::callbacks::ActiveFlag;
use crate::components::widgets::{loading_spinner_ring, pill_badge};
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

/// Returns `true` when media renders framelessly with floating dark translucent timestamp pill.
pub(super) fn has_standalone_media_overlay(msg: &MessageRowSnapshot) -> bool {
    let Some(meta) = &msg.media else {
        return false;
    };
    matches!(
        meta.kind,
        MediaAttachmentKind::Photo
            | MediaAttachmentKind::Video
            | MediaAttachmentKind::Sticker
            | MediaAttachmentKind::VideoNote
    ) && msg.text.trim().is_empty()
        && msg.reply_preview.is_none()
        && !msg.flags.intersects(MsgFlags::DELETED | MsgFlags::EDITED)
        && msg.reactions.is_empty()
}

/// Returns `true` when photo or video renders full-bleed along the top of a captioned bubble.
pub(super) fn has_full_bleed_top_media(msg: &MessageRowSnapshot) -> bool {
    !has_standalone_media_overlay(msg)
        && msg.reply_preview.is_none()
        && msg.media.as_ref().is_some_and(|m| {
            matches!(
                m.kind,
                MediaAttachmentKind::Photo | MediaAttachmentKind::Video
            )
        })
}

pub(super) fn render_media_attachment(
    ix: usize,
    msg: &MessageRowSnapshot,
    ctx: BubbleRenderCtx,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<AnyElement> {
    let meta = msg.media.as_ref()?;
    let stamp_mode = if has_standalone_media_overlay(msg) {
        MediaStampMode::Overlaid
    } else {
        MediaStampMode::Inline
    };
    let dir = MsgDirection::from_flags(msg.flags);

    let card = match meta.kind {
        MediaAttachmentKind::Photo | MediaAttachmentKind::Video => {
            render_photo_or_video(ix, msg, meta, stamp_mode, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Voice => {
            render_voice_note(ix, msg, meta, ctx, dir, theme, actions).into_any_element()
        }
        MediaAttachmentKind::VideoNote => {
            render_video_note(ix, msg, meta, stamp_mode, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Sticker => {
            render_sticker(ix, msg, meta, stamp_mode, theme, actions).into_any_element()
        }
        MediaAttachmentKind::Document => {
            render_document(ix, msg, meta, dir, theme, actions).into_any_element()
        }
        MediaAttachmentKind::WebPage => render_webpage(meta, dir, theme).into_any_element(),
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
    let duration_str = match (is_video, meta.duration_secs) {
        (true, Some(secs)) => format!("{:02}:{:02}", secs / 60, secs % 60),
        (true, None) => "Video".to_owned(),
        (false, _) => String::new(),
    };
    let inline_bytes = msg
        .media_bytes
        .as_deref()
        .or(meta.thumbnail_bytes.as_deref());
    let has_bytes = inline_bytes.is_some();
    let corner_r = theme.bubble_radius.min(12.0);
    let preview = build_media_preview_image(ix, inline_bytes, meta, corner_r, theme);

    let frame = div()
        .relative()
        .overflow_hidden()
        .rounded(px(corner_r))
        .child(preview)
        .when(is_video, |el| el.child(render_video_play_badge(theme)))
        .when(is_video && has_bytes && !duration_str.is_empty(), |el| {
            el.child(render_video_duration_pill(&duration_str, theme))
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

fn build_media_preview_image(
    ix: usize,
    inline_bytes: Option<&[u8]>,
    meta: &MediaMeta,
    corner_r: f32,
    theme: &LuxuryTheme,
) -> AnyElement {
    let is_video = meta.kind == MediaAttachmentKind::Video;
    let placeholder_label = match (is_video, meta.duration_secs, meta.width, meta.height) {
        (true, Some(s), _, _) => format!("Video {:02}:{:02}", s / 60, s % 60),
        (true, None, _, _) => "Loading video…".to_owned(),
        (false, _, Some(w), Some(h)) => format!("Photo {w}×{h}"),
        (false, _, _, _) => "Loading photo…".to_owned(),
    };
    let box_bg = theme.rail_bg;
    let text_col = theme.text_secondary;
    let theme_copy = theme.clone();
    inline_media_image(
        inline_bytes,
        theme.scaled(360.0),
        theme.scaled(360.0),
        corner_r,
        meta.width,
        meta.height,
        move || {
            media_placeholder_box(
                ("media-ph-spin", ix),
                240.0,
                148.0,
                corner_r,
                &placeholder_label,
                box_bg,
                text_col,
                &theme_copy,
            )
        },
    )
}

fn render_video_play_badge(theme: &LuxuryTheme) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(theme.scaled_px(44.0))
                .h(theme.scaled_px(44.0))
                .rounded_full()
                .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.48))
                .child(render_ui_icon(
                    UiIconRef::new(common_icons::PLAY, "▶", theme.scaled(18.0)),
                    gpui::rgba(0xFFFF_FFFF),
                )),
        )
}

fn render_video_duration_pill(duration_str: &str, theme: &LuxuryTheme) -> Div {
    div()
        .absolute()
        .top(px(7.0))
        .left(px(7.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded_full()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.50))
        .text_color(gpui::rgba(0xFFFF_FFFF))
        .text_size(theme.scaled_px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .child(duration_str.to_owned())
}

fn render_media_overlay_stamp(msg: &MessageRowSnapshot, theme: &LuxuryTheme) -> Div {
    let outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let check_icon = if msg.flags.contains(MsgFlags::READ) {
        UiIconRef::new(common_icons::CHECKS, "✓✓", theme.scaled(11.0))
    } else {
        UiIconRef::new(common_icons::CHECK_SENT, "✓", theme.scaled(11.0))
    };

    div()
        .absolute()
        .bottom(px(6.0))
        .right(px(6.0))
        .flex()
        .items_center()
        .gap(px(3.0))
        .px(px(7.0))
        .py(px(2.0))
        .rounded_full()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.50))
        .text_color(gpui::rgba(0xFFFF_FFFF))
        .text_size(theme.scaled_px(10.5))
        .child(msg.time_label.to_string())
        .when(outgoing, |el| {
            el.child(render_ui_icon(check_icon, gpui::rgba(0xFFFF_FFFF)))
        })
}

fn render_voice_note(
    ix: usize,
    msg: &MessageRowSnapshot,
    meta: &MediaMeta,
    ctx: BubbleRenderCtx,
    dir: MsgDirection,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let duration = meta.duration_secs.unwrap_or(0).max(1);
    let active_playing = ActiveFlag::from(
        ctx.is_active_player_track.is_active() && ctx.player_is_playing.is_active(),
    );
    let progress_ratio = if ctx.is_active_player_track.is_active() {
        (f32::from(u16::try_from(ctx.player_pos_secs).unwrap_or(u16::MAX))
            / f32::from(u16::try_from(duration).unwrap_or(u16::MAX)))
        .clamp(0.0, 1.0)
    } else {
        0.0
    };

    let (bar_active, bar_inactive, sub_fg) = if dir.is_outgoing() {
        (
            gpui::rgba(0xFFFF_FFFF),
            with_alpha(gpui::rgba(0xFFFF_FFFF), 0.36),
            gpui::rgba(theme.tokens.msg_out_date_fg),
        )
    } else {
        (
            theme.accent_hover,
            with_alpha(theme.accent_hover, 0.32),
            gpui::rgba(theme.tokens.msg_in_date_fg),
        )
    };

    let play_btn = build_voice_play_button(ix, msg.id, dir, active_playing, theme, actions);
    let bars = render_voice_waveform(meta, progress_ratio, bar_active, bar_inactive, theme);
    let dur_label = if ctx.is_active_player_track.is_active() {
        format!(
            "{:02}:{:02} / {:02}:{:02}",
            ctx.player_pos_secs / 60,
            ctx.player_pos_secs % 60,
            duration / 60,
            duration % 60,
        )
    } else {
        format!("{:02}:{:02}", duration / 60, duration % 60)
    };

    div()
        .flex()
        .items_center()
        .gap(theme.scaled_px(10.0))
        .py(theme.scaled_px(2.0))
        .child(play_btn)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.scaled_px(4.0))
                .child(bars)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_color(sub_fg)
                        .text_size(theme.scaled_px(11.0))
                        .child(dur_label)
                        .when(
                            !dir.is_outgoing() && !ctx.is_active_player_track.is_active(),
                            |el| {
                                el.child(
                                    div()
                                        .w(px(5.0))
                                        .h(px(5.0))
                                        .rounded_full()
                                        .bg(theme.accent_hover),
                                )
                            },
                        ),
                ),
        )
}

fn build_voice_play_button(
    ix: usize,
    msg_id: luxurygram_domain::FullMsgId,
    dir: MsgDirection,
    active_playing: crate::callbacks::ActiveFlag,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let play_cmd = Rc::clone(&actions.on_command);
    let toggle_play_cmd = Rc::clone(&actions.on_command);
    let (circle_bg, icon_fg) = if dir.is_outgoing() {
        (gpui::rgba(0xFFFF_FFFF), theme.accent)
    } else {
        (theme.accent, gpui::rgba(0xFFFF_FFFF))
    };
    let is_playing_now = active_playing.is_active();
    let btn_icon = if is_playing_now {
        UiIconRef::new(common_icons::PAUSE, "⏸", theme.scaled(16.0))
    } else {
        UiIconRef::new(common_icons::PLAY, "▶", theme.scaled(16.0))
    };

    div()
        .id(("voice-play", ix))
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(theme.scaled_px(44.0))
        .h(theme.scaled_px(44.0))
        .rounded_full()
        .bg(circle_bg)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            if is_playing_now {
                toggle_play_cmd(CoreCommand::PlayerTogglePlay);
            } else {
                play_cmd(CoreCommand::PlayVoiceOrAudio {
                    id: msg_id,
                    start_secs: 0,
                });
            }
        })
        .child(render_ui_icon(btn_icon, icon_fg))
}

fn render_voice_waveform(
    meta: &MediaMeta,
    progress_ratio: f32,
    bar_active: gpui::Rgba,
    bar_inactive: gpui::Rgba,
    theme: &LuxuryTheme,
) -> Div {
    let raw_samples = meta
        .waveform
        .as_deref()
        .unwrap_or(&[6, 14, 22, 18, 28, 12, 24, 16, 10, 20]);
    let bar_count: usize = 32;
    let mut bars = div()
        .flex()
        .items_end()
        .gap(px(1.5))
        .h(theme.scaled_px(22.0));
    for slot in 0..bar_count {
        let src_ix = (slot * raw_samples.len()) / bar_count;
        let sample = raw_samples.get(src_ix).copied().unwrap_or(10);
        let h_px = theme
            .scaled(f32::from(sample & 0x1F) * 0.55 + 3.5)
            .clamp(3.0, 22.0);
        let played = f32::from(u16::try_from(slot).unwrap_or(0)) < progress_ratio * 32.0;
        bars = bars.child(div().w(px(2.0)).h(px(h_px)).rounded(px(1.0)).bg(if played {
            bar_active
        } else {
            bar_inactive
        }));
    }
    bars
}

fn render_video_note(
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
    let secs = meta.duration_secs.unwrap_or(0);
    let diameter = theme.scaled(208.0);
    let note_bg = theme.sidebar_bg;
    let inline_bytes = msg
        .media_bytes
        .as_deref()
        .or(meta.thumbnail_bytes.as_deref());
    let preview = inline_bytes_preview(inline_bytes, diameter, diameter, 999.0, move || {
        div()
            .w(px(diameter))
            .h(px(diameter))
            .rounded_full()
            .bg(note_bg)
            .into_any_element()
    });

    let circle = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(diameter))
        .h(px(diameter))
        .rounded_full()
        .overflow_hidden()
        .border_2()
        .border_color(with_alpha(gpui::rgba(0xFFFF_FFFF), 0.14))
        .child(preview)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(theme.scaled_px(48.0))
                        .h(theme.scaled_px(48.0))
                        .rounded_full()
                        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.48))
                        .child(render_ui_icon(
                            UiIconRef::new(common_icons::PLAY, "▶", theme.scaled(20.0)),
                            gpui::rgba(0xFFFF_FFFF),
                        )),
                ),
        );

    let mut wrapper = div()
        .id(("media-vnote", ix))
        .cursor_pointer()
        .relative()
        .w(px(diameter))
        .h(px(diameter))
        .on_click(move |_, window, cx| {
            load_cmd(CoreCommand::LoadMediaViewer { id: msg_id });
            open_lightbox(ActiveOverlay::MediaViewer(msg_id), window, cx);
        })
        .child(circle)
        .child(
            div()
                .absolute()
                .bottom(px(4.0))
                .left(px(4.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(7.0))
                .py(px(2.0))
                .rounded_full()
                .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.50))
                .text_color(gpui::rgba(0xFFFF_FFFF))
                .text_size(theme.scaled_px(10.5))
                .child(format!("{:02}:{:02}", secs / 60, secs % 60)),
        );

    if stamp_mode == MediaStampMode::Overlaid {
        wrapper = wrapper.child(
            div()
                .absolute()
                .bottom(px(4.0))
                .right(px(0.0))
                .child(render_video_note_inline_stamp(msg, theme)),
        );
    }
    wrapper
}

fn render_video_note_inline_stamp(msg: &MessageRowSnapshot, theme: &LuxuryTheme) -> Div {
    let outgoing = msg.flags.contains(MsgFlags::OUTGOING);
    let check_icon = if msg.flags.contains(MsgFlags::READ) {
        UiIconRef::new(common_icons::CHECKS, "✓✓", theme.scaled(11.0))
    } else {
        UiIconRef::new(common_icons::CHECK_SENT, "✓", theme.scaled(11.0))
    };

    div()
        .flex()
        .items_center()
        .gap(px(3.0))
        .px(px(7.0))
        .py(px(2.0))
        .rounded_full()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.50))
        .text_color(gpui::rgba(0xFFFF_FFFF))
        .text_size(theme.scaled_px(10.5))
        .child(msg.time_label.to_string())
        .when(outgoing, |el| {
            el.child(render_ui_icon(check_icon, gpui::rgba(0xFFFF_FFFF)))
        })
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
    let max_sticker = theme.scaled(176.0);
    let theme_copy = theme.clone();
    let preview = inline_media_image(
        inline_bytes,
        max_sticker,
        max_sticker,
        STICKER_ROUNDING_SIZE,
        meta.width,
        meta.height,
        move || {
            media_placeholder_box(
                ("sticker-ph-spin", ix),
                132.0,
                120.0,
                STICKER_ROUNDING_SIZE,
                &label,
                bg,
                fg,
                &theme_copy,
            )
        },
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
    dir: MsgDirection,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> gpui::Stateful<Div> {
    let msg_id = msg.id;
    let dl_cmd = Rc::clone(&actions.on_command);
    let name = meta.file_name.as_deref().unwrap_or("attachment.bin");
    let size_text = meta
        .size_bytes
        .map_or_else(|| "Unknown size".to_owned(), format_human_file_size);

    let (circle_bg, icon_fg, sub_fg) = if dir.is_outgoing() {
        (
            gpui::rgba(0xFFFF_FFFF),
            theme.accent,
            gpui::rgba(theme.tokens.msg_out_date_fg),
        )
    } else {
        (
            theme.accent,
            gpui::rgba(0xFFFF_FFFF),
            gpui::rgba(theme.tokens.msg_in_date_fg),
        )
    };

    div()
        .id(("doc-row", ix))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(theme.scaled_px(10.0))
        .py(theme.scaled_px(2.0))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            dl_cmd(CoreCommand::StartDownload {
                id: msg_id,
                category: DownloadCategory::Other,
            });
        })
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(theme.scaled_px(44.0))
                .h(theme.scaled_px(44.0))
                .rounded_full()
                .bg(circle_bg)
                .child(render_ui_icon(
                    UiIconRef::new(common_icons::DOWNLOAD, "↓", theme.scaled(18.0)),
                    icon_fg,
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(1.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .text_color(sub_fg)
                        .text_size(theme.scaled_px(12.0))
                        .truncate()
                        .child(size_text),
                ),
        )
}

fn format_human_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        let mb_tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb_tenths / 10, mb_tenths % 10)
    }
}

fn render_webpage(meta: &MediaMeta, dir: MsgDirection, theme: &LuxuryTheme) -> Div {
    let title = meta.webpage_title.as_deref().unwrap_or("Web Preview");
    let desc = meta.webpage_description.as_deref().unwrap_or("");
    let url = meta.webpage_url.as_deref().unwrap_or("");
    let unsafe_url = !url.is_empty() && is_unsafe_external_url(url);
    let site_host = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .filter(|h| !h.is_empty());

    let accent = if dir.is_outgoing() {
        gpui::rgba(0x9FD2_FFFF)
    } else {
        theme.active_text
    };
    let card_bg = if dir.is_outgoing() {
        with_alpha(gpui::rgba(0xFFFF_FFFF), 0.11)
    } else {
        with_alpha(theme.accent, 0.12)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w_full()
        .px(theme.scaled_px(9.0))
        .py(theme.scaled_px(6.0))
        .rounded(px(5.0))
        .border_l_2()
        .border_color(accent)
        .bg(card_bg)
        .when_some(site_host, |el, host| {
            el.child(
                div()
                    .text_color(accent)
                    .text_size(theme.scaled_px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(host.to_owned()),
            )
        })
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .when(!desc.is_empty(), |el| {
            el.child(
                div()
                    .text_color(theme.text_secondary)
                    .text_size(theme.scaled_px(12.0))
                    .child(desc.to_owned()),
            )
        })
        .when(unsafe_url, |el| {
            el.child(
                div()
                    .text_color(theme.danger)
                    .text_size(theme.scaled_px(11.0))
                    .child(format!("⚠ Unsafe: {url}")),
            )
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "animated pending media placeholder box combining spinner, size, and label"
)]
fn media_placeholder_box(
    spinner_id: impl Into<gpui::ElementId>,
    w: f32,
    h: f32,
    radius: f32,
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    theme: &LuxuryTheme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .child(loading_spinner_ring(
            spinner_id,
            24.0,
            theme.accent_hover,
            theme,
        ))
        .child(label.to_owned())
        .into_any_element()
}
