//! Account-scoped Downloads Manager modal (`Issue #2`):
//! defaults to `DownloadScope::ActiveAccount` with an `All Users` toggle
//! (`DownloadScope::AllAccounts`) and category filter tabs.

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_domain::features::{
    DownloadCategory, DownloadItemSnapshot, DownloadScope, DownloadStatus,
};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{Locale, format_cache_size};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::icons::{UiIconRef, common_icons};
use crate::theme::{LuxuryTheme, with_alpha};

use super::modal_backdrop;

/// Callbacks wired from [`render_downloads_modal`].
#[derive(Clone)]
pub struct DownloadsActions {
    /// Emits `SetDownloadScope`, `SetDownloadCategory`, `StartDownload`, or `ClearMessageMediaCache`.
    pub on_command: CommandCallback,
    /// Opens a completed download path with the host operating system.
    pub on_open_local_path: UiValueCallback<String>,
    /// Dismisses the Downloads Manager modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for DownloadsActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DownloadsActions").finish_non_exhaustive()
    }
}

/// Renders the Issue #2 Account-Scoped Downloads Manager modal.
#[must_use]
pub fn render_downloads_modal(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &DownloadsActions,
) -> impl IntoElement {
    let dl = &snapshot.downloads;
    let header = render_downloads_header(dl.scope, locale, theme, actions);
    let categories = render_category_tabs(dl.category, theme, &actions.on_command);

    let mut list_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .gap(px(8.0))
        .overflow_hidden();
    if dl.items.is_empty() {
        list_col = list_col.child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(theme.text_muted)
                .text_size(px(13.0))
                .child("No active or completed media downloads in this filter"),
        );
    } else {
        for (ix, item) in dl.items.iter().take(24).enumerate() {
            list_col = list_col.child(render_download_row(ix, item, locale, theme, actions));
        }
    }

    let modal = glass_card(theme)
        .w(px(640.0))
        .h(px(500.0))
        .p(px(18.0))
        .gap(px(12.0))
        .bg(theme.surface_glass)
        .child(header)
        .child(categories)
        .child(list_col);

    modal_backdrop("downloads-modal-backdrop", modal, &actions.on_close)
}

fn render_downloads_header(
    scope: DownloadScope,
    _locale: Locale,
    theme: &LuxuryTheme,
    actions: &DownloadsActions,
) -> Div {
    let emit_scope = Rc::clone(&actions.on_command);
    let next_scope = match scope {
        DownloadScope::ActiveAccount => DownloadScope::AllAccounts,
        _ => DownloadScope::ActiveAccount,
    };
    let scope_label = match scope {
        DownloadScope::ActiveAccount => "Active Account",
        _ => "All Users",
    };
    let close_cb = Rc::clone(&actions.on_close);

    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(15.5))
                        .font_weight(FontWeight::BOLD)
                        .child("Downloads Manager"),
                )
                .child(action_pill(
                    "dl-scope-toggle",
                    format!("Scope: {scope_label}"),
                    if matches!(scope, DownloadScope::AllAccounts) {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    },
                    theme,
                    move |_, _, _| emit_scope(CoreCommand::SetDownloadScope(next_scope)),
                )),
        )
        .child(icon_tool_button(
            "dl-close-btn",
            UiIconRef::new(common_icons::CLOSE_SVG, "✕", 14.0),
            "Close",
            ButtonVariant::Ghost,
            theme,
            move |_, window, cx| close_cb(window, cx),
        ))
}

fn render_category_tabs(
    active: DownloadCategory,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let cats = [
        (DownloadCategory::All, "All"),
        (DownloadCategory::Compressed, "Compressed"),
        (DownloadCategory::Music, "Music"),
        (DownloadCategory::Video, "Video"),
        (DownloadCategory::Other, "Other"),
    ];
    let mut row = div().flex().items_center().gap(px(6.0)).flex_wrap();
    for (ix, (cat, label)) in cats.into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        row = row.child(action_pill(
            ("dl-cat", ix),
            label,
            if cat == active {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, _, _| emit(CoreCommand::SetDownloadCategory(cat)),
        ));
    }
    row
}

fn render_download_row(
    ix: usize,
    item: &DownloadItemSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &DownloadsActions,
) -> Div {
    let progress_pct: u16 = if item.total_bytes == 0 {
        0
    } else {
        u16::try_from(
            item.downloaded_bytes
                .saturating_mul(100)
                .checked_div(item.total_bytes)
                .unwrap_or(0)
                .min(100),
        )
        .unwrap_or(100)
    };
    let bar_w = 180.0 * (f32::from(progress_pct) / 100.0);
    let size_text = format!(
        "{} / {}",
        format_cache_size(locale, item.downloaded_bytes),
        format_cache_size(locale, item.total_bytes),
    );
    let status_badge = match item.status {
        DownloadStatus::Queued => ("Queued", theme.text_muted),
        DownloadStatus::Downloading => ("Active", theme.accent),
        DownloadStatus::Completed => ("Done", theme.success),
        DownloadStatus::Paused => ("Paused", theme.warning),
        DownloadStatus::Failed => ("Failed", theme.danger),
        _ => ("Pending", theme.text_secondary),
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .flex_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(item.file_name.to_string()),
                        )
                        .child(pill_badge(
                            SharedString::from(status_badge.0),
                            with_alpha(status_badge.1, 0.16),
                            status_badge.1,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(180.0))
                                .h(px(5.0))
                                .rounded_full()
                                .bg(theme.surface_card)
                                .overflow_hidden()
                                .child(div().w(px(bar_w)).h_full().bg(status_badge.1)),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .text_size(px(11.0))
                                .child(size_text),
                        ),
                ),
        )
        .child(render_download_row_actions(ix, item, theme, actions))
}

fn render_download_row_actions(
    ix: usize,
    item: &DownloadItemSnapshot,
    theme: &LuxuryTheme,
    actions: &DownloadsActions,
) -> Div {
    let msg_id = item.id;
    let cat = item.category;
    let emit_retry = Rc::clone(&actions.on_command);
    let emit_clear = Rc::clone(&actions.on_command);
    let open_path = Rc::clone(&actions.on_open_local_path);
    let local_path = item.local_path.clone();

    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .when(
            !matches!(
                item.status,
                DownloadStatus::Completed | DownloadStatus::Downloading
            ),
            |el| {
                el.child(action_pill(
                    ("dl-start", ix),
                    "Start",
                    ButtonVariant::Primary,
                    theme,
                    move |_, _, _| {
                        emit_retry(CoreCommand::StartDownload {
                            id: msg_id,
                            category: cat,
                        });
                    },
                ))
            },
        )
        .when_some(local_path, |el, path| {
            el.child(action_pill(
                ("dl-open", ix),
                "Open",
                ButtonVariant::Secondary,
                theme,
                move |_, window, cx| open_path(path.clone(), window, cx),
            ))
        })
        .child(icon_tool_button(
            ("dl-clear-cache", ix),
            UiIconRef::new(common_icons::DELETE, "🧹", 14.0),
            "Clear Cache",
            ButtonVariant::Ghost,
            theme,
            move |_, _, _| emit_clear(CoreCommand::ClearMessageMediaCache { id: msg_id }),
        ))
}
