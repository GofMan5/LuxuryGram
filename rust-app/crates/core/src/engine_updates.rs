//! Live `MTProto` update stream listener, dialog/folder synchronization, and async transfer pump.

use std::sync::Arc;

use compact_str::CompactString;
use luxurygram_domain::{
    AccountId, AuthState, CoreEvent, DialogRowFlags, FolderIcon, FolderSpec, FullMsgId,
    MediaDownloadOutput, MessageRecord, MsgFlags, MsgId, PeerId, SpyToggles, ToggleState, TopicId,
    TransportDialog, TransportTransferProgress, TransportUpdate, WatcherEventKind,
};
use luxurygram_l10n::format_deleted_count;

use crate::engine::EngineState;
use crate::engine_ops::ingest_and_filter_page;
use crate::engine_preview::DialogEntry;
use crate::message_details::format_clock_time;
use crate::runtime::StorageWriteOp;
use crate::watcher::{
    BotPeerKind, PasscodeLockState, SavabilityContext, ServerUserStatus, TrackingPermission,
    is_message_savable,
};

/// Internal asynchronous messages delivered from background tasks to the command loop.
pub(crate) enum EngineAsyncMsg {
    Transport(Box<TransportUpdate>),
    DownloadProgress(TransportTransferProgress),
    DownloadFinished {
        id: FullMsgId,
        result: Result<MediaDownloadOutput, String>,
    },
}

/// Ensures one background `subscribe_updates` listener is active for `account`.
pub(crate) fn spawn_account_update_listener(state: &mut EngineState, account: AccountId) {
    if !state.subscribed_accounts.insert(account) {
        return;
    }
    let transport = Arc::clone(&state.ports.transport);
    let async_tx = state.async_tx.clone();
    state.pools.tokio_handle().spawn(async move {
        let Ok(rx) = transport.subscribe_updates(account).await else {
            return;
        };
        while let Ok(update) = rx.recv_async().await {
            if async_tx
                .send_async(EngineAsyncMsg::Transport(Box::new(update)))
                .await
                .is_err()
            {
                break;
            }
        }
    });
}

/// Synchronizes account profile, dialogs, and folder tabs after authorization or account switch.
pub(crate) fn sync_account_workspace(state: &mut EngineState, account: AccountId) {
    if let Ok(profile) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_account_profile(account))
    {
        let _ = state.accounts.upsert_account(profile);
    }
    let _ = state.accounts.select_account(account);

    if let Ok(fetched_dialogs) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_dialogs(account, 100))
        && !fetched_dialogs.is_empty()
    {
        state.dialogs = fetched_dialogs
            .into_iter()
            .map(dialog_entry_from_transport)
            .collect();
    }

    if let Ok(mut fetched_folders) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_folders(account))
        && !fetched_folders.is_empty()
    {
        if !fetched_folders.iter().any(|f| f.id == 0) {
            fetched_folders.insert(
                0,
                FolderSpec {
                    id: 0,
                    title: CompactString::const_new("All Chats"),
                    icon: FolderIcon::All,
                    unread_count: 0,
                    include_peers: Vec::new(),
                    exclude_peers: Vec::new(),
                },
            );
        }
        state.folders = fetched_folders;
    }

    spawn_account_update_listener(state, account);
}

fn dialog_entry_from_transport(td: TransportDialog) -> DialogEntry {
    let mut flags = DialogRowFlags::empty();
    flags.set(DialogRowFlags::PINNED, td.is_pinned);
    flags.set(DialogRowFlags::MUTED, td.is_muted);
    flags.set(DialogRowFlags::ONLINE, td.is_online);
    DialogEntry {
        peer: td.peer,
        topic: td.topic,
        title: td.title,
        username: td.username,
        bio: CompactString::default(),
        preview: td.preview,
        time_label: format_clock_time(
            td.last_message_unix,
            0,
            crate::timeline::TimestampPrecision::Minutes,
        ),
        last_message_unix: td.last_message_unix,
        unread_count: td.unread_count,
        unread_mentions: td.unread_mentions,
        flags,
        is_admin: td.admin,
        action_label: None,
        folder_ids: td.folder_ids,
    }
}

/// Applies one async notification and updates snapshots/events cleanly.
pub(crate) fn apply_async_msg(state: &mut EngineState, msg: EngineAsyncMsg) {
    match msg {
        EngineAsyncMsg::Transport(upd) => apply_transport_update(state, *upd),
        EngineAsyncMsg::DownloadProgress(prog) => {
            state.downloads.apply_progress(prog);
            state.publisher.emit(CoreEvent::TransferProgress {
                id: prog.id,
                bytes_done: prog.bytes_done,
                bytes_total: prog.bytes_total,
            });
        }
        EngineAsyncMsg::DownloadFinished { id, result } => match result {
            Ok(output) => {
                let len = u64::try_from(output.bytes.len()).unwrap_or(0);
                state.downloads.mark_completed(
                    id,
                    len,
                    Some(format!("cache://media/{}_{}", id.peer.get(), id.msg.get())),
                    output.file_name,
                    output.mime_type,
                );
                state.emit_toast(CompactString::const_new("Download completed"));
            }
            Err(err) => {
                state.downloads.mark_failed(id);
                state.emit_error(&err);
            }
        },
    }
}

fn apply_transport_update(state: &mut EngineState, upd: TransportUpdate) {
    match upd {
        TransportUpdate::NewMessage { account, message } => {
            handle_new_message_update(state, account, message);
        }
        TransportUpdate::MessageEdited { account, message } => {
            handle_edited_message_update(state, account, message);
        }
        TransportUpdate::MessagesDeleted {
            account,
            peer,
            msg_ids,
        } => {
            handle_deleted_messages_update(state, account, peer, &msg_ids);
        }
        TransportUpdate::UserStatus {
            account,
            peer,
            is_online,
            status_unix,
        } => {
            let online = if is_online {
                ToggleState::Enabled
            } else {
                ToggleState::Disabled
            };
            handle_user_status_update(state, account, peer, online, status_unix);
        }
        TransportUpdate::UserTyping {
            account: _,
            peer,
            topic,
            action_label,
        } => {
            if let Some(dialog) = state
                .dialogs
                .iter_mut()
                .find(|d| d.peer == peer && (d.topic == topic || d.topic == TopicId::NONE))
            {
                dialog.action_label = action_label;
            }
        }
        _ => {}
    }
}

fn handle_new_message_update(state: &mut EngineState, account: AccountId, message: MessageRecord) {
    let peer = message.id.peer;
    let topic = message.topic;
    let is_outgoing = message.flags.contains(MsgFlags::OUTGOING);
    let preview = message.text.clone();
    let date_unix = message.date_unix;

    if state.accounts.active_account().is_none_or(|a| a == account) {
        ingest_and_filter_page(state, account, peer, topic, vec![message]);
    }

    if let Some(dialog) = state.dialogs.iter_mut().find(|d| d.peer == peer) {
        dialog.preview = preview;
        dialog.last_message_unix = date_unix;
        dialog.time_label =
            format_clock_time(date_unix, 0, crate::timeline::TimestampPrecision::Minutes);
        dialog.action_label = None;
        if !is_outgoing && state.active_chat != Some(peer) {
            dialog.unread_count = dialog.unread_count.saturating_add(1);
        }
    }
}

fn handle_edited_message_update(
    state: &mut EngineState,
    account: AccountId,
    message: MessageRecord,
) {
    let edit_ts = message.edit_date_unix.unwrap_or(message.date_unix);
    let new_text = message.text.clone();
    if let Some(prior) = state.timeline.apply_edit(
        message.id.peer,
        message.topic,
        message.id,
        message.text,
        message.entities,
        edit_ts,
    ) && state.settings.spy.contains(SpyToggles::SAVE_EDIT_HISTORY)
    {
        state.watcher.record_edit_revision(account, prior.clone());
        state.watcher.record_watch_event(
            account,
            message.id.peer,
            WatcherEventKind::MessageEdited,
            edit_ts,
            prior.text.clone(),
            new_text,
        );
        let count = state.revision_counts.entry(message.id).or_insert(0);
        *count = count.saturating_add(1);
        if let Some(actor) = &state.storage_actor {
            let _ = actor.enqueue(StorageWriteOp::SaveEditedRevision {
                account,
                revision: Box::new(prior),
            });
        }
    }
}

fn handle_deleted_messages_update(
    state: &mut EngineState,
    account: AccountId,
    peer: Option<PeerId>,
    msg_ids: &[MsgId],
) {
    let lock_state = if matches!(state.auth, AuthState::Locked) {
        PasscodeLockState::Locked
    } else {
        PasscodeLockState::Unlocked
    };
    let mut retained = Vec::new();
    for &raw_msg_id in msg_ids {
        let Some((msg_peer, topic, rec)) = state.timeline.find_by_msg_id(peer, raw_msg_id) else {
            continue;
        };
        let watched = state.watcher.is_watched(account, msg_peer);
        let text_copy = rec.text.clone();
        let ctx = SavabilityContext {
            lock_state,
            spy: state.settings.spy,
            watched,
            bot_kind: BotPeerKind::HumanOrGroup,
            original_text: &text_copy,
            notification_text: "",
        };
        let full_id = rec.id;
        if is_message_savable(ctx)
            && let Some(entry) = state.watcher.retain_deleted(account, rec, ctx, None)
        {
            let _ = state.timeline.mark_deleted(msg_peer, topic, full_id);
            retained.push(entry.record);
        }
    }
    if !retained.is_empty() {
        let toast =
            format_deleted_count(state.locale(), u64::try_from(retained.len()).unwrap_or(0));
        state.emit_toast(toast);
        if let Some(actor) = &state.storage_actor {
            let _ = actor.enqueue(StorageWriteOp::SaveDeletedMessages {
                account,
                messages: retained,
            });
        }
    }
}

fn handle_user_status_update(
    state: &mut EngineState,
    account: AccountId,
    peer: PeerId,
    online: ToggleState,
    status_unix: i64,
) {
    let perm = if state
        .settings
        .spy
        .contains(SpyToggles::TRACK_ONLINE_HISTORY)
    {
        TrackingPermission::Allowed
    } else {
        TrackingPermission::Blocked
    };
    let status = if online.is_enabled() {
        ServerUserStatus::Online {
            expires_unix: status_unix,
        }
    } else {
        ServerUserStatus::Offline {
            was_online_unix: status_unix,
        }
    };
    let now = state.ports.clock.now_unix_secs();
    let _ = state
        .watcher
        .observe_server_presence(account, peer, status, perm, now);

    if let Some(dialog) = state.dialogs.iter_mut().find(|d| d.peer == peer) {
        dialog
            .flags
            .set(DialogRowFlags::ONLINE, online.is_enabled());
    }
}
