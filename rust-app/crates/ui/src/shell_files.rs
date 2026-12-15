//! Native GPUI file pickers, save-as dialogs, and OS system-viewer bridges.

use std::path::PathBuf;

use gpui::{App, PathPromptOptions, WeakEntity};
use luxurygram_l10n::format_cache_size;

use crate::LuxuryGramShell;
use crate::state::ToastSeverity;

pub(crate) fn open_attachment_picker(weak: WeakEntity<LuxuryGramShell>, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some("Attach files".into()),
    });
    cx.spawn(async move |async_cx| match rx.await {
        Ok(Ok(Some(paths))) if !paths.is_empty() => {
            let prepared = async_cx
                .background_executor()
                .spawn(async move { prepare_staged_files(paths) })
                .await;
            let _ = weak.update(async_cx, |shell, cx| {
                let locale = shell.state.locale;
                for (path, file_name, size_bytes) in prepared {
                    let size_label = format_cache_size(locale, size_bytes);
                    shell
                        .state
                        .stage_attachment_path(Some(path), file_name, size_label);
                }
                cx.notify();
            });
        }
        Ok(Err(err)) => {
            let msg = format!("File picker unavailable: {err}");
            let _ = weak.update(async_cx, |shell, cx| {
                shell.state.push_toast(msg, ToastSeverity::Error);
                cx.notify();
            });
        }
        _ => {}
    })
    .detach();
}

pub(crate) fn save_bytes_via_dialog(
    weak: WeakEntity<LuxuryGramShell>,
    suggested_name: &'static str,
    bytes: Vec<u8>,
    cx: &mut App,
) {
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let rx = cx.prompt_for_new_path(&dir, Some(suggested_name));
    cx.spawn(async move |async_cx| {
        let Ok(Ok(Some(path))) = rx.await else {
            return;
        };
        let label = path.display().to_string();
        let write_res = async_cx
            .background_executor()
            .spawn(async move { std::fs::write(&path, bytes) })
            .await;
        let _ = weak.update(async_cx, |shell, cx| {
            match write_res {
                Ok(()) => shell
                    .state
                    .push_toast(format!("Saved to {label}"), ToastSeverity::Info),
                Err(err) => shell
                    .state
                    .push_toast(format!("Save failed: {err}"), ToastSeverity::Error),
            }
            cx.notify();
        });
    })
    .detach();
}

pub(crate) fn open_bytes_with_system(
    weak: WeakEntity<LuxuryGramShell>,
    file_name: &'static str,
    bytes: Vec<u8>,
    cx: &mut App,
) {
    cx.spawn(async move |async_cx| {
        let temp_path = std::env::temp_dir().join(file_name);
        let written_path = temp_path.clone();
        let write_res = async_cx
            .background_executor()
            .spawn(async move { std::fs::write(&written_path, bytes) })
            .await;
        let _ = weak.update(async_cx, |shell, cx| match write_res {
            Ok(()) => cx.open_with_system(&temp_path),
            Err(err) => {
                shell.state.push_toast(
                    format!("Failed to open preview: {err}"),
                    ToastSeverity::Error,
                );
                cx.notify();
            }
        });
    })
    .detach();
}

fn prepare_staged_files(paths: Vec<PathBuf>) -> Vec<(PathBuf, String, u64)> {
    paths
        .into_iter()
        .map(|path| {
            let file_name = path.file_name().map_or_else(
                || String::from("attachment"),
                |name| name.to_string_lossy().into_owned(),
            );
            let size_bytes = std::fs::metadata(&path).map_or(0, |meta| meta.len());
            (path, file_name, size_bytes)
        })
        .collect()
}
