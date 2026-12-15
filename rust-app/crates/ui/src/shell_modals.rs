//! Wave 5B modal overlay and floating context-menu builders for [`LuxuryGramShell`](crate::LuxuryGramShell).

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, ClipboardItem, Context, Focusable as _, IntoElement as _};
use luxurygram_domain::{FullMsgId, PeerId, ToggleState, UiSnapshot, strip_tracking_in_text};

use crate::LuxuryGramShell;
use crate::context_menus::{ContextMenuActions, render_context_menu};
use crate::modal_state::{ContextMenuState, select_range_between};
use crate::modals::message_shot::encode_message_shot_png;
use crate::modals::{
    DownloadsActions, ExpandedPlayerActions, FunStatActions, MediaViewerActions,
    MessageShotActions, WatcherActions, render_downloads_modal, render_expanded_player,
    render_funstat_modal, render_hidden_vault_modal, render_media_viewer,
    render_message_details_modal, render_message_shot_modal, render_watcher_modal,
};
use crate::shell_files::{open_bytes_with_system, save_bytes_via_dialog};
use crate::shell_timeline_actions::selection_limit;
use crate::state::{ActiveOverlay, InspectorVisibility, ToastSeverity};
use crate::theme::LuxuryTheme;

impl LuxuryGramShell {
    pub(super) fn build_media_viewer_overlay(
        &self,
        snap: &UiSnapshot,
        msg_id: FullMsgId,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_zoom = cx.entity().downgrade();
        let w_save = cx.entity().downgrade();
        let w_copy = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();

        let actions = MediaViewerActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_cycle_zoom: Rc::new(move |_, cx| {
                let _ = w_zoom.update(cx, |shell, cx| {
                    shell.state.media_viewer.zoom = shell.state.media_viewer.zoom.next();
                    cx.notify();
                });
            }),
            on_save_media: Rc::new(move |id, _, cx| {
                let payload = w_save
                    .upgrade()
                    .and_then(|e| e.read(cx).state.media_viewer.payload.clone());
                if let Some(bytes) = payload {
                    let _ = id;
                    save_bytes_via_dialog(
                        w_save.clone(),
                        "luxurygram_media.bin",
                        bytes.to_vec(),
                        cx,
                    );
                }
            }),
            on_copy_media: Rc::new(move |id, _, cx| {
                let _ = w_copy.update(cx, |shell, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(format!(
                        "media:{}:{}",
                        id.peer.get(),
                        id.msg.get()
                    )));
                    shell
                        .state
                        .push_toast("Copied media reference", ToastSeverity::Info);
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_media_viewer(
            snap,
            msg_id,
            &self.state.media_viewer,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_message_shot_overlay(
        &self,
        snap: &UiSnapshot,
        msg_id: FullMsgId,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let w_opt = cx.entity().downgrade();
        let w_save = cx.entity().downgrade();
        let w_copy = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();

        let actions = MessageShotActions {
            on_update_options: Rc::new(move |next, _, cx| {
                let _ = w_opt.update(cx, |shell, cx| {
                    shell.state.message_shot = next;
                    cx.notify();
                });
            }),
            on_save_png: Rc::new(move |_, _, cx| {
                let opts = w_save.upgrade().map(|e| e.read(cx).state.message_shot);
                if let Some(Some(png)) = opts.map(encode_message_shot_png) {
                    save_bytes_via_dialog(w_save.clone(), "luxurygram_shot.png", png, cx);
                }
            }),
            on_copy_shot: Rc::new(move |id, _, cx| {
                let _ = w_copy.update(cx, |shell, cx| {
                    let s = shell.bridge.snapshot();
                    let body = s
                        .messages
                        .iter()
                        .find(|m| m.id == id)
                        .map_or_else(String::new, |m| m.text.to_string());
                    cx.write_to_clipboard(ClipboardItem::new_string(strip_tracking_in_text(&body)));
                    shell
                        .state
                        .push_toast("Copied Message Shot text", ToastSeverity::Info);
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_message_shot_modal(
            snap,
            msg_id,
            self.state.message_shot,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_message_details_overlay(
        &self,
        snap: &UiSnapshot,
        msg_id: FullMsgId,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let w_close = cx.entity().downgrade();
        let on_close: crate::callbacks::UiVoidCallback = Rc::new(move |_, cx| {
            let _ = w_close.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::None;
                cx.notify();
            });
        });
        render_message_details_modal(snap, msg_id, self.state.locale, theme, &on_close)
            .into_any_element()
    }

    pub(super) fn build_expanded_player_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_open = cx.entity().downgrade();
        let w_save = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();
        let cover = snap.player.cover_bytes.clone();
        let cover_for_save = snap.player.cover_bytes.clone();

        let actions = ExpandedPlayerActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_open_cover: Rc::new(move |_, cx| {
                if let Some(bytes) = &cover {
                    open_bytes_with_system(
                        w_open.clone(),
                        "luxurygram_cover.jpg",
                        bytes.to_vec(),
                        cx,
                    );
                }
            }),
            on_save_cover: Rc::new(move |_, cx| {
                if let Some(bytes) = &cover_for_save {
                    save_bytes_via_dialog(
                        w_save.clone(),
                        "luxurygram_cover.jpg",
                        bytes.to_vec(),
                        cx,
                    );
                }
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_expanded_player(snap, self.state.locale, theme, &actions).into_any_element()
    }

    pub(super) fn build_watcher_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_state = cx.entity().downgrade();
        let w_clear = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();

        let actions = WatcherActions {
            on_update_state: Rc::new(move |next, _, cx| {
                let _ = w_state.update(cx, |shell, cx| {
                    shell.state.watcher_modal = next;
                    cx.notify();
                });
            }),
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_confirm_clear: Rc::new(move |clear_media, _, cx| {
                let _ = w_clear.update(cx, |shell, cx| {
                    shell.state.watcher_modal.confirming_clear = ToggleState::Disabled;
                    let note = if clear_media.is_enabled() {
                        "Cleared Watcher logs & cached media"
                    } else {
                        "Cleared Watcher logs (kept media)"
                    };
                    shell.state.push_toast(note, ToastSeverity::Info);
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_watcher_modal(
            snap,
            self.state.watcher_modal,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_funstat_overlay(
        &self,
        snap: &UiSnapshot,
        peer: PeerId,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_state = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();
        let live_query = self.funstat_filter_input.read(cx).text().to_owned();

        let actions = FunStatActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_update_state: Rc::new(move |next, _, cx| {
                let _ = w_state.update(cx, |shell, cx| {
                    shell.state.funstat_modal = next.clone();
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_funstat_modal(
            snap,
            peer,
            &self.state.funstat_modal,
            &self.funstat_filter_input,
            &live_query,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_downloads_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_close = cx.entity().downgrade();
        let actions = DownloadsActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_open_local_path: Rc::new(move |path, _, cx| {
                cx.open_with_system(Path::new(&path));
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_downloads_modal(snap, self.state.locale, theme, &actions).into_any_element()
    }

    pub(super) fn build_hidden_vault_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_close = cx.entity().downgrade();
        let on_cmd: crate::callbacks::CommandCallback = Rc::new(move |cmd| b.dispatch(cmd));
        let on_close: crate::callbacks::UiVoidCallback = Rc::new(move |_, cx| {
            let _ = w_close.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::None;
                cx.notify();
            });
        });
        render_hidden_vault_modal(snap, theme, &on_cmd, &on_close).into_any_element()
    }

    pub(super) fn build_context_menu_overlay(
        &self,
        snap: &UiSnapshot,
        menu: &ContextMenuState,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_rep = cx.entity().downgrade();
        let w_ed = cx.entity().downgrade();
        let w_cp = cx.entity().downgrade();
        let w_ins = cx.entity().downgrade();
        let w_ov = cx.entity().downgrade();
        let w_sel = cx.entity().downgrade();
        let w_sub = cx.entity().downgrade();
        let w_cls = cx.entity().downgrade();

        let actions = ContextMenuActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_reply: Rc::new(move |id, preview, window, cx| {
                let _ = w_rep.update(cx, |shell, cx| {
                    shell.state.composer.editing = None;
                    shell.state.composer.reply_to = Some((id, preview));
                    let fh = shell.composer_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                });
            }),
            on_edit: Rc::new(move |id, existing, window, cx| {
                let _ = w_ed.update(cx, |shell, cx| {
                    shell.state.composer.reply_to = None;
                    shell.state.composer.editing = Some(id);
                    shell
                        .composer_input
                        .update(cx, |i, cx| i.set_text(&existing, cx));
                    let fh = shell.composer_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                });
            }),
            on_copy_clean_text: Rc::new(move |text, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(strip_tracking_in_text(&text)));
                let _ = w_cp.update(cx, |shell, cx| {
                    shell
                        .state
                        .push_toast("Copied clean link/text", ToastSeverity::Info);
                    cx.notify();
                });
            }),
            on_open_inspector: Rc::new(move |tab, msg_id, _, cx| {
                let _ = w_ins.update(cx, |shell, cx| {
                    shell.state.inspector_visibility = InspectorVisibility::Expanded;
                    shell.state.inspector_tab = tab;
                    shell.state.inspected_message_id = msg_id;
                    cx.notify();
                });
            }),
            on_open_overlay: Rc::new(move |ov, _, cx| {
                let _ = w_ov.update(cx, |shell, cx| {
                    shell.state.overlay = ov.clone();
                    cx.notify();
                });
            }),
            on_select_between: Rc::new(move |msg_id, _, cx| {
                let _ = w_sel.update(cx, |shell, cx| {
                    let s = shell.bridge.snapshot();
                    let _ = shell.state.composer.selected_messages.insert(msg_id);
                    let limit = selection_limit(&s);
                    let _ = select_range_between(
                        &mut shell.state.composer.selected_messages,
                        &mut shell.state.composer.selection_range_active,
                        &s.messages,
                        limit,
                    );
                    cx.notify();
                });
            }),
            on_toggle_saved_submenu: Rc::new(move |_, cx| {
                let _ = w_sub.update(cx, |shell, cx| {
                    if let ActiveOverlay::ContextMenu(ref mut cm) = shell.state.overlay {
                        cm.show_saved_submenu = if cm.show_saved_submenu.is_enabled() {
                            ToggleState::Disabled
                        } else {
                            ToggleState::Enabled
                        };
                    }
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_cls.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        };
        render_context_menu(snap, menu, self.state.locale, theme, &actions).into_any_element()
    }
}
