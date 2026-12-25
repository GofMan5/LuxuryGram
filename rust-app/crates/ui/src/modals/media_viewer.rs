//! Full-screen Media Viewer lightbox modal (`zoom`, `Save`, `Copy`, `Clear Cache`, `Esc`).

use core::fmt;
use std::rc::Rc;

use gpui::{
    AnyElement, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString, Styled,
    StyledImage as _, div, img, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::{CoreCommand, FullMsgId, MessageRowSnapshot, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, format_cache_size, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{
    ButtonVariant, action_pill, glass_card, loading_spinner_ring, pill_badge,
};
use crate::icons::{UiIconRef, common_icons, decode_inline_image};
use crate::modal_state::MediaViewerState;
use crate::theme::LuxuryTheme;

use super::modal_backdrop;

/// Callbacks wired from [`render_media_viewer`].
#[derive(Clone)]
pub struct MediaViewerActions {
    /// Emits `CoreCommand::ClearMessageMediaCache` or download commands.
    pub on_command: CommandCallback,
    /// Cycles zoom (`Fit -> 1.5x -> 2.0x -> Fit`).
    pub on_cycle_zoom: UiVoidCallback,
    /// Saves loaded media payload via native save prompt.
    pub on_save_media: UiValueCallback<FullMsgId>,
    /// Copies media caption/summary or triggers toast.
    pub on_copy_media: UiValueCallback<FullMsgId>,
    /// Closes the Media Viewer lightbox.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for MediaViewerActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaViewerActions").finish_non_exhaustive()
    }
}

/// Renders the full-screen Lightbox Media Viewer overlay.
#[must_use]
pub fn render_media_viewer(
    snapshot: &UiSnapshot,
    msg_id: FullMsgId,
    viewer: &MediaViewerState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MediaViewerActions,
) -> impl IntoElement {
    let msg = snapshot
        .messages
        .iter()
        .find(|m| m.id == msg_id)
        .or_else(|| {
            snapshot
                .inspector
                .deleted_history
                .iter()
                .find(|m| m.id == msg_id)
        });

    let header = render_viewer_header(msg, msg_id, viewer, locale, theme, actions);
    let stage = render_viewer_stage(msg, viewer, theme);
    let footer = render_viewer_footer(msg, msg_id, theme, actions);

    let modal = glass_card(theme)
        .w(px(760.0))
        .h(px(580.0))
        .p(px(16.0))
        .gap(px(12.0))
        .bg(theme.surface_glass)
        .child(header)
        .child(stage)
        .child(footer);

    modal_backdrop("media-viewer-backdrop", modal, &actions.on_close)
}

fn render_viewer_header(
    msg: Option<&MessageRowSnapshot>,
    msg_id: FullMsgId,
    viewer: &MediaViewerState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MediaViewerActions,
) -> gpui::Div {
    let title = msg
        .and_then(|m| m.media.as_ref())
        .and_then(|meta| meta.file_name.as_deref())
        .unwrap_or("Media Viewer");
    let zoom_label = match viewer.zoom {
        crate::modal_state::MediaZoomLevel::Fit => "1.0x",
        crate::modal_state::MediaZoomLevel::Zoom150 => "1.5x",
        crate::modal_state::MediaZoomLevel::Zoom200 => "2.0x",
    };

    let on_zoom = Rc::clone(&actions.on_cycle_zoom);
    let on_save = Rc::clone(&actions.on_save_media);
    let on_copy = Rc::clone(&actions.on_copy_media);
    let on_close = Rc::clone(&actions.on_close);
    let emit_clear = Rc::clone(&actions.on_command);

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(14.5))
                        .font_weight(FontWeight::BOLD)
                        .child(title.to_owned()),
                )
                .child(pill_badge(zoom_label, theme.surface_elevated, theme.accent)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(action_pill(
                    "mv-zoom-btn",
                    format!("Zoom {zoom_label}"),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| on_zoom(window, cx),
                ))
                .child(icon_tool_button(
                    "mv-save-btn",
                    UiIconRef::new(common_icons::DOWNLOAD, "⬇", 16.0),
                    "Save Media",
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| on_save(msg_id, window, cx),
                ))
                .child(icon_tool_button(
                    "mv-copy-btn",
                    UiIconRef::new(common_icons::COPY, "⧉", 16.0),
                    lookup(locale, LangKey::ActionCopy),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| on_copy(msg_id, window, cx),
                ))
                .child(icon_tool_button(
                    "mv-clear-cache-btn",
                    UiIconRef::new(common_icons::DELETE, "🧹", 16.0),
                    "Clear Local Media Cache",
                    ButtonVariant::Danger,
                    theme,
                    move |_, _, _| emit_clear(CoreCommand::ClearMessageMediaCache { id: msg_id }),
                ))
                .child(super::modal_close_icon_button(
                    "mv-close-btn",
                    theme,
                    on_close,
                )),
        )
}

/// Returns whether the lightbox stage should display `loading_spinner_ring` for `msg`.
#[must_use]
pub(crate) fn viewer_shows_spinner(
    viewer: &MediaViewerState,
    msg: Option<&MessageRowSnapshot>,
) -> bool {
    let has_full = msg.is_some_and(|m| viewer.msg_id == Some(m.id) && viewer.payload.is_some());
    let has_inline = has_full
        || msg.is_some_and(|m| {
            m.media_bytes.is_some()
                || m.media
                    .as_ref()
                    .is_some_and(|meta| meta.thumbnail_bytes.is_some())
        });
    if has_inline {
        return false;
    }
    !(viewer.unavailable && msg.is_none_or(|m| viewer.msg_id == Some(m.id)))
}

fn render_viewer_stage(
    msg: Option<&MessageRowSnapshot>,
    viewer: &MediaViewerState,
    theme: &LuxuryTheme,
) -> gpui::Div {
    let scale = viewer.zoom.scale_factor();
    let max_w = (680.0 * scale).min(1360.0);
    let max_h = (420.0 * scale).min(840.0);

    let full_bytes = viewer.payload.as_deref().filter(|_| {
        viewer.msg_id
            == Some(msg.map_or(
                FullMsgId::new(
                    luxurygram_domain::PeerId::try_new(1).expect("p"),
                    luxurygram_domain::MsgId::try_new(1).expect("m"),
                ),
                |m| m.id,
            ))
    });
    let inline_bytes = full_bytes
        .or(msg.and_then(|m| m.media_bytes.as_deref()))
        .or_else(|| {
            msg.and_then(|m| m.media.as_ref())
                .and_then(|meta| meta.thumbnail_bytes.as_deref())
        });

    let visual: AnyElement = if let Some(decoded) = inline_bytes.and_then(decode_inline_image) {
        img(gpui::ImageSource::Image(decoded))
            .w(px(max_w.min(680.0)))
            .h(px(max_h.min(420.0)))
            .rounded(px(10.0))
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else {
        let show_spinner = viewer_shows_spinner(viewer, msg);
        let load_unavailable = !show_spinner;
        let label = msg.and_then(|m| m.media.as_ref()).map_or_else(
            || String::from("Preview unavailable offline"),
            |meta| {
                format!(
                    "{:?} • {}",
                    meta.kind,
                    meta.file_name.as_deref().unwrap_or("attachment")
                )
            },
        );
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .text_color(theme.text_secondary)
            .text_size(px(13.5))
            .when(show_spinner, |el| {
                el.child(loading_spinner_ring(
                    "mv-loading-spinner",
                    32.0,
                    theme.accent_hover,
                    theme,
                ))
            })
            .when(load_unavailable, |el| {
                el.child(crate::icons::render_ui_icon(
                    UiIconRef::new(common_icons::MEDIA, "⊘", 28.0),
                    theme.text_muted,
                ))
            })
            .child(label)
            .when(load_unavailable, |el| {
                el.child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(12.0))
                        .child("Media payload unavailable offline"),
                )
            })
            .into_any_element()
    };

    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(px(12.0))
        .bg(theme.window_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .child(visual)
}

fn render_viewer_footer(
    msg: Option<&MessageRowSnapshot>,
    msg_id: FullMsgId,
    theme: &LuxuryTheme,
    actions: &MediaViewerActions,
) -> gpui::Div {
    let size_label: SharedString = msg
        .and_then(|m| m.media.as_ref())
        .and_then(|meta| meta.size_bytes)
        .map_or_else(
            || SharedString::from("Streamable"),
            |b| SharedString::from(format_cache_size(Locale::En, b).to_string()),
        );
    let caption = msg.map(|m| m.text.to_string()).unwrap_or_default();
    let emit_dl = Rc::clone(&actions.on_command);
    let cat = msg.and_then(|m| m.media.as_ref()).map_or(
        luxurygram_domain::DownloadCategory::All,
        |meta| match meta.kind {
            luxurygram_domain::MediaAttachmentKind::Photo => {
                luxurygram_domain::DownloadCategory::Compressed
            }
            luxurygram_domain::MediaAttachmentKind::Voice => {
                luxurygram_domain::DownloadCategory::Music
            }
            luxurygram_domain::MediaAttachmentKind::Video
            | luxurygram_domain::MediaAttachmentKind::VideoNote => {
                luxurygram_domain::DownloadCategory::Video
            }
            _ => luxurygram_domain::DownloadCategory::Other,
        },
    );

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .text_color(theme.text_secondary)
                .text_size(px(12.5))
                .when(!caption.is_empty(), |el| el.child(caption.clone()))
                .when(caption.is_empty(), |el| el.child("No caption")),
        )
        .child(pill_badge(
            size_label,
            theme.surface_elevated,
            theme.text_muted,
        ))
        .child(action_pill(
            "mv-download-full",
            "Fetch Full Media",
            ButtonVariant::Primary,
            theme,
            move |_, _, _| {
                emit_dl(CoreCommand::StartDownload {
                    id: msg_id,
                    category: cat,
                });
            },
        ))
}
