//! Floating right-click Context Menus for dialogs (`Pin`, `Mute`, `Local Read`, `Server Read`,
//! `Watch`, `Hide Chat`, `Watcher`) and messages (`Reply`, `Edit`, `Repeat`, `Translate`,
//! `Copy Clean Text`, `Edits History`, `Message Details`, `Forward Options` + `To Saved Messages`
//! submenu, `Message Shot`, `Read Until`, `Clear Cache`, `Select Between`, `Hide`, `Delete`).

use core::fmt;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, InteractiveElement, IntoElement, MouseButton, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::{
    CoreCommand, ForwardAttribution, FullMsgId, MarkReadMode, MsgId, PeerId, SendSoundOverride,
    ToggleState, TopicId, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::context_menu_dialog::{build_dialog_menu, menu_item, menu_item_close, menu_surface};
use crate::icons::{UiIconRef, common_icons, luxury_icons};
use crate::modal_state::{ContextMenuState, ContextMenuTarget};
use crate::state::{ActiveOverlay, InspectorTab};
use crate::theme::LuxuryTheme;

/// Starts replying to `(msg_id, preview)`.
pub type ContextReplyCallback = Rc<dyn Fn(MsgId, CompactString, &mut Window, &mut gpui::App)>;
/// Starts editing an outgoing message `(msg_id, existing_text)`.
pub type ContextEditCallback = Rc<dyn Fn(FullMsgId, String, &mut Window, &mut gpui::App)>;
/// Opens an inspector drawer tab (`EditsHistory`, `Watcher`, `DeletedHistory`).
pub type ContextInspectorCallback =
    Rc<dyn Fn(InspectorTab, Option<FullMsgId>, &mut Window, &mut gpui::App)>;

/// Interactive callbacks dispatched from the floating Dialog/Message right-click context menu.
#[derive(Clone)]
pub struct ContextMenuActions {
    /// Emits `CoreCommand` actions directly to `crates/core`.
    pub on_command: CommandCallback,
    /// Starts replying to `(msg_id, preview)`.
    pub on_reply: ContextReplyCallback,
    /// Starts editing an outgoing message `(msg_id, existing_text)`.
    pub on_edit: ContextEditCallback,
    /// Copies sanitized text via `strip_tracking_in_text`.
    pub on_copy_clean_text: UiValueCallback<String>,
    /// Opens an inspector drawer tab (`EditsHistory`, `Watcher`, `DeletedHistory`).
    pub on_open_inspector: ContextInspectorCallback,
    /// Opens another modal overlay (`ForwardPicker`, `MessageShot`, `MessageDetails`, `WatcherModal`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Invokes persistent `Issue #6` `Select Between` range expansion around `msg_id`.
    pub on_select_between: UiValueCallback<FullMsgId>,
    /// Toggles the `Forward to Saved Messages` nested attribution submenu.
    pub on_toggle_saved_submenu: UiVoidCallback,
    /// Dismisses the context menu overlay.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for ContextMenuActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextMenuActions").finish_non_exhaustive()
    }
}

/// Renders the positioned floating right-click context menu for dialogs or messages.
#[must_use]
pub fn render_context_menu(
    snapshot: &UiSnapshot,
    menu: &ContextMenuState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ContextMenuActions,
) -> impl IntoElement {
    let left_px = menu.position_x.clamp(8.0, 740.0);
    let top_px = menu.position_y.clamp(42.0, 360.0);

    let card = match &menu.target {
        ContextMenuTarget::Dialog {
            peer,
            topic,
            is_pinned,
            is_muted,
            is_watched,
            is_hidden,
        } => build_dialog_menu(
            *peer,
            *topic,
            *is_pinned,
            *is_muted,
            *is_watched,
            *is_hidden,
            locale,
            theme,
            actions,
        ),
        ContextMenuTarget::Message {
            msg_id,
            peer,
            text,
            is_outgoing,
            is_saved_messages,
            can_copy,
        } => build_message_menu(
            snapshot,
            *msg_id,
            *peer,
            text,
            *is_outgoing,
            *is_saved_messages,
            *can_copy,
            menu.show_saved_submenu,
            locale,
            theme,
            actions,
        ),
    };

    let close_bg = Rc::clone(&actions.on_close);
    div()
        .id("context-menu-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .on_click(move |_, window, cx| close_bg(window, cx))
        .child(
            div()
                .absolute()
                .left(px(left_px))
                .top(px(top_px))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(card),
        )
}

#[expect(
    clippy::too_many_arguments,
    reason = "message context menu collects parity actions and submenu flags cleanly"
)]
fn build_message_menu(
    snapshot: &UiSnapshot,
    msg_id: FullMsgId,
    peer: PeerId,
    text: &str,
    is_outgoing: ToggleState,
    is_saved_messages: ToggleState,
    can_copy: ToggleState,
    show_saved_submenu: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ContextMenuActions,
) -> Div {
    let reply_snip = CompactString::from(text.chars().take(64).collect::<String>());
    let edit_text = text.to_owned();
    let repeat_text = text.to_owned();
    let copy_body = text.to_owned();
    let topic = snapshot.active_topic;
    let saved_peer = snapshot
        .active_account
        .and_then(|acct| PeerId::try_new(acct.get()).ok())
        .unwrap_or(peer);

    let on_reply = Rc::clone(&actions.on_reply);
    let on_edit = Rc::clone(&actions.on_edit);
    let emit_repeat = Rc::clone(&actions.on_command);
    let on_copy = Rc::clone(&actions.on_copy_clean_text);
    let on_edits = Rc::clone(&actions.on_open_inspector);
    let on_details = Rc::clone(&actions.on_open_overlay);

    let mut card = menu_surface(theme)
        .child(menu_item_close(
            "ctx-msg-reply",
            UiIconRef::new(common_icons::REPLY, "↩", 14.0),
            "Reply",
            theme,
            &actions.on_close,
            move |window, cx| on_reply(msg_id.msg, reply_snip.clone(), window, cx),
        ))
        .when(is_outgoing.is_enabled(), |el| {
            el.child(menu_item_close(
                "ctx-msg-edit",
                UiIconRef::new(luxury_icons::EDITED, "✎", 14.0),
                "Edit",
                theme,
                &actions.on_close,
                move |window, cx| on_edit(msg_id, edit_text.clone(), window, cx),
            ))
        })
        .child(menu_item_close(
            "ctx-msg-repeat",
            UiIconRef::new(luxury_icons::REPEAT, "↻", 14.0),
            "Repeat Message",
            theme,
            &actions.on_close,
            move |_, _| {
                if !repeat_text.trim().is_empty() {
                    emit_repeat(CoreCommand::SendTextMessage {
                        peer,
                        topic,
                        text: repeat_text.clone(),
                        reply_to: None,
                        sound: SendSoundOverride::UseDefault,
                    });
                }
            },
        ))
        .when(can_copy.is_enabled(), |el| {
            el.child(menu_item_close(
                "ctx-msg-copy",
                UiIconRef::new(common_icons::COPY, "⧉", 14.0),
                lookup(locale, LangKey::ActionCopy),
                theme,
                &actions.on_close,
                move |window, cx| on_copy(copy_body.clone(), window, cx),
            ))
        })
        .child(menu_item_close(
            "ctx-msg-edits",
            UiIconRef::new(luxury_icons::EDITS_HISTORY, "🕒", 14.0),
            "Edits History",
            theme,
            &actions.on_close,
            move |window, cx| on_edits(InspectorTab::EditsHistory, Some(msg_id), window, cx),
        ))
        .child(menu_item(
            "ctx-msg-details",
            UiIconRef::new(common_icons::PROFILE, "ℹ", 14.0),
            "Message Details",
            theme,
            move |_, window, cx| on_details(ActiveOverlay::MessageDetails(msg_id), window, cx),
        ));

    if !is_saved_messages.is_enabled() {
        let toggle_sub = Rc::clone(&actions.on_toggle_saved_submenu);
        card = card.child(menu_item(
            "ctx-msg-saved-sub",
            UiIconRef::new(common_icons::ARCHIVE, "⭐", 14.0),
            "Forward to Saved Messages ▸",
            theme,
            move |_, window, cx| toggle_sub(window, cx),
        ));
        if show_saved_submenu.is_enabled() {
            card = card.child(render_saved_submenu(
                msg_id, saved_peer, locale, theme, actions,
            ));
        }
    }

    append_message_tail_actions(card, msg_id, peer, locale, theme, actions)
}

fn append_message_tail_actions(
    card: Div,
    msg_id: FullMsgId,
    peer: PeerId,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ContextMenuActions,
) -> Div {
    let open_fwd = Rc::clone(&actions.on_open_overlay);
    let open_shot = Rc::clone(&actions.on_open_overlay);
    card.child(menu_item(
        "ctx-msg-fwd",
        UiIconRef::new(common_icons::FORWARD, "⤴", 14.0),
        lookup(locale, LangKey::ForwardOptions),
        theme,
        move |_, window, cx| open_fwd(ActiveOverlay::ForwardPicker(vec![msg_id]), window, cx),
    ))
    .child(menu_item(
        "ctx-msg-shot",
        UiIconRef::new(common_icons::MEDIA, "🖼", 14.0),
        "Message Shot",
        theme,
        move |_, window, cx| open_shot(ActiveOverlay::MessageShot(msg_id), window, cx),
    ))
    .child(menu_item_close(
        "ctx-msg-read-until",
        UiIconRef::new(luxury_icons::LOCAL_READ, "✓", 14.0),
        "Read Until Here",
        theme,
        &actions.on_close,
        {
            let emit = Rc::clone(&actions.on_command);
            move |_, _| {
                emit(CoreCommand::MarkReadLocalOrServer {
                    peer,
                    max_id: msg_id.msg,
                    mode: MarkReadMode::LocalOnly,
                });
            }
        },
    ))
    .child(menu_item_close(
        "ctx-msg-clear-cache",
        UiIconRef::new(luxury_icons::TRASH_BIN, "🧹", 14.0),
        "Clear Cache",
        theme,
        &actions.on_close,
        {
            let emit = Rc::clone(&actions.on_command);
            move |_, _| emit(CoreCommand::ClearMessageMediaCache { id: msg_id })
        },
    ))
    .child(menu_item_close(
        "ctx-msg-select-between",
        UiIconRef::new(common_icons::SELECT, "☑", 14.0),
        "Select Between",
        theme,
        &actions.on_close,
        {
            let cb = Rc::clone(&actions.on_select_between);
            move |window, cx| cb(msg_id, window, cx)
        },
    ))
    .child(menu_item_close(
        "ctx-msg-delete",
        UiIconRef::new(common_icons::DELETE, "🗑", 14.0),
        "Delete",
        theme,
        &actions.on_close,
        {
            let emit = Rc::clone(&actions.on_command);
            move |_, _| {
                emit(CoreCommand::DeleteMessages {
                    ids: vec![msg_id],
                    peer,
                });
            }
        },
    ))
}

fn render_saved_submenu(
    msg_id: FullMsgId,
    saved_peer: PeerId,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ContextMenuActions,
) -> Div {
    let options = [
        (ForwardAttribution::PreserveAuthor, "Forward to Saved"),
        (
            ForwardAttribution::HideAuthor,
            lookup(locale, LangKey::ForwardWithoutAuthor),
        ),
        (
            ForwardAttribution::HideCaptions,
            lookup(locale, LangKey::ForwardWithoutCaption),
        ),
    ];
    let mut sub = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .pl(px(14.0))
        .py(px(4.0))
        .border_l_2()
        .border_color(theme.accent);
    for (ix, (attribution, label)) in options.into_iter().enumerate() {
        let emit = Rc::clone(&actions.on_command);
        sub = sub.child(menu_item_close(
            ("ctx-saved-opt", ix),
            UiIconRef::new(common_icons::FORWARD, "⤴", 12.0),
            label,
            theme,
            &actions.on_close,
            move |_, _| {
                emit(CoreCommand::ForwardMessages {
                    ids: vec![msg_id],
                    to_peer: saved_peer,
                    to_topic: TopicId::NONE,
                    attribution,
                });
            },
        ));
    }
    sub
}
