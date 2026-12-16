//! Timeline stage callback builder for [`LuxuryGramShell`](crate::LuxuryGramShell).

use std::rc::Rc;
use std::sync::Arc;

use gpui::{ClipboardItem, Context, Focusable as _};
use luxurygram_domain::settings::GeneralToggles;
use luxurygram_domain::{CoreCommand, FullMsgId, ToggleState, strip_tracking_in_text};

use crate::LuxuryGramShell;
use crate::modal_state::{select_range_between, toggle_with_range_extension};
use crate::state::{ActiveOverlay, InspectorVisibility, ToastSeverity};
use crate::timeline::TimelineActions;

impl LuxuryGramShell {
    pub(super) fn build_timeline_actions(&self, cx: &mut Context<'_, Self>) -> TimelineActions {
        let b = Arc::clone(&self.bridge);
        let w_reply = cx.entity().downgrade();
        let w_edit = cx.entity().downgrade();
        let w_insp = cx.entity().downgrade();
        let w_copy = cx.entity().downgrade();
        let w_ghost = cx.entity().downgrade();
        let live_rows = Rc::clone(&self.live_rendered_rows);
        let sel = build_selection_callbacks(cx);

        TimelineActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_reply: Rc::new(move |id, preview, window, cx| {
                let _ = w_reply.update(cx, |shell, cx| {
                    shell.state.composer.editing = None;
                    shell.state.composer.reply_to = Some((id, preview));
                    let fh = shell.composer_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                });
            }),
            on_edit: Rc::new(move |id, existing, window, cx| {
                let _ = w_edit.update(cx, |shell, cx| {
                    shell.state.composer.reply_to = None;
                    shell.state.composer.editing = Some(id);
                    shell
                        .composer_input
                        .update(cx, |inp, cx| inp.set_text(&existing, cx));
                    let fh = shell.composer_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                });
            }),
            on_open_inspector: Rc::new(move |tab, msg_id, _, cx| {
                let _ = w_insp.update(cx, |shell, cx| {
                    shell.state.inspector_visibility = InspectorVisibility::Expanded;
                    shell.state.inspector_tab = tab;
                    shell.state.inspected_message_id = msg_id;
                    cx.notify();
                });
            }),
            on_toggle_select: sel.toggle_select,
            on_clear_selection: sel.clear_selection,
            on_open_forward: sel.open_forward,
            on_toggle_reveal_filtered: sel.toggle_reveal_filtered,
            on_copy_clean_text: Rc::new(move |text, _, cx| {
                let cleaned = strip_tracking_in_text(&text);
                cx.write_to_clipboard(ClipboardItem::new_string(cleaned));
                let _ = w_copy.update(cx, |shell, cx| {
                    shell
                        .state
                        .push_toast("Copied clean link/text", ToastSeverity::Info);
                    cx.notify();
                });
            }),
            on_open_overlay: sel.open_overlay,
            on_open_context_menu: sel.open_context_menu,
            on_toggle_spoiler: sel.toggle_spoiler,
            on_select_between: sel.select_between,
            on_toggle_ghost: Rc::new(move |_, cx| {
                let _ = w_ghost.update(cx, |shell, _| {
                    let snap = shell.bridge.snapshot();
                    shell.toggle_master_ghost(&snap);
                });
            }),
            on_report_visible_count: Rc::new(move |row_ix| {
                let mut frame = live_rows.get();
                frame.record_row(row_ix);
                live_rows.set(frame);
            }),
        }
    }
}

struct SelectionCallbacks {
    toggle_select: crate::callbacks::UiValueCallback<FullMsgId>,
    clear_selection: crate::callbacks::UiVoidCallback,
    open_forward: crate::callbacks::UiValueCallback<Vec<FullMsgId>>,
    toggle_reveal_filtered: crate::callbacks::UiVoidCallback,
    open_overlay: crate::callbacks::UiValueCallback<ActiveOverlay>,
    open_context_menu: crate::callbacks::UiValueCallback<crate::modal_state::ContextMenuState>,
    toggle_spoiler: crate::callbacks::UiValueCallback<FullMsgId>,
    select_between: crate::callbacks::UiVoidCallback,
}

fn build_selection_callbacks(cx: &mut Context<'_, LuxuryGramShell>) -> SelectionCallbacks {
    let w_sel = cx.entity().downgrade();
    let w_clr = cx.entity().downgrade();
    let w_fwd = cx.entity().downgrade();
    let w_filt = cx.entity().downgrade();
    let w_ov = cx.entity().downgrade();
    let w_ctx = cx.entity().downgrade();
    let w_spoiler = cx.entity().downgrade();
    let w_bet = cx.entity().downgrade();

    SelectionCallbacks {
        toggle_select: Rc::new(move |id, _, cx| {
            let _ = w_sel.update(cx, |shell, cx| {
                let snap = shell.bridge.snapshot();
                let limit = selection_limit(&snap);
                toggle_with_range_extension(
                    &mut shell.state.composer.selected_messages,
                    &mut shell.state.composer.selection_range_active,
                    id,
                    &snap.messages,
                    limit,
                );
                cx.notify();
            });
        }),
        clear_selection: Rc::new(move |_, cx| {
            let _ = w_clr.update(cx, |shell, cx| {
                shell.state.composer.selected_messages.clear();
                shell.state.composer.selection_range_active = ToggleState::Disabled;
                cx.notify();
            });
        }),
        open_forward: Rc::new(move |ids, _, cx| {
            let _ = w_fwd.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::ForwardPicker(ids.clone());
                cx.notify();
            });
        }),
        toggle_reveal_filtered: Rc::new(move |_, cx| {
            let _ = w_filt.update(cx, |shell, cx| {
                shell.state.reveal_filtered = if shell.state.reveal_filtered.is_enabled() {
                    ToggleState::Disabled
                } else {
                    ToggleState::Enabled
                };
                cx.notify();
            });
        }),
        open_overlay: Rc::new(move |overlay, _, cx| {
            let _ = w_ov.update(cx, |shell, cx| {
                if let ActiveOverlay::MediaViewer(id) = &overlay
                    && shell.state.media_viewer.msg_id != Some(*id)
                {
                    shell.state.media_viewer.msg_id = Some(*id);
                    shell.state.media_viewer.payload = None;
                    shell.state.media_viewer.mime_type = None;
                }
                if let ActiveOverlay::FunStatModal(peer) = &overlay {
                    shell
                        .bridge
                        .dispatch(CoreCommand::FetchFunStat { peer: *peer });
                }
                shell.state.overlay = overlay.clone();
                cx.notify();
            });
        }),
        open_context_menu: Rc::new(move |menu, _, cx| {
            let _ = w_ctx.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::ContextMenu(menu.clone());
                cx.notify();
            });
        }),
        toggle_spoiler: Rc::new(move |id, _, cx| {
            let _ = w_spoiler.update(cx, |shell, cx| {
                shell.state.toggle_spoiler(id);
                cx.notify();
            });
        }),
        select_between: Rc::new(move |_, cx| {
            let _ = w_bet.update(cx, |shell, cx| {
                let snap = shell.bridge.snapshot();
                let limit = selection_limit(&snap);
                if let Some((start_id, end_id)) = select_range_between(
                    &mut shell.state.composer.selected_messages,
                    &mut shell.state.composer.selection_range_active,
                    &snap.messages,
                    limit,
                ) {
                    shell.bridge.dispatch(CoreCommand::SelectBetweenMessages {
                        peer: start_id.peer,
                        topic: snap.active_topic,
                        start_msg: start_id.msg,
                        end_msg: end_id.msg,
                    });
                }
                cx.notify();
            });
        }),
    }
}

pub(crate) fn selection_limit(snap: &luxurygram_domain::UiSnapshot) -> usize {
    if snap
        .control_center
        .settings
        .general
        .contains(GeneralToggles::DISABLE_CHAT_SELECTION_LIMIT)
    {
        usize::MAX
    } else {
        100
    }
}
