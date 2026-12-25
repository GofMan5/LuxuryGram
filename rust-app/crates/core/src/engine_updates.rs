//! Live `MTProto` update stream listener, dialog/folder synchronization, and async transfer pump.

use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    AccountId, AccountProfile, AuthState, CoreEvent, DcId, DialogFilterFlags, DialogRowFlags,
    DomainError, FolderIcon, FolderSpec, FullMsgId, MediaDownloadOutput, MessageRecord, MsgFlags,
    MsgId, PeerId, SpyToggles, ToggleState, TopicId, TransportDialog, TransportTransferProgress,
    TransportUpdate, WatcherEventKind,
};
use luxurygram_l10n::format_deleted_count;

use crate::engine::EngineState;
use crate::engine_folders::detect_russian_from_workspace;
use crate::engine_ops::ingest_and_filter_page;
use crate::engine_prefetch::{
    ensure_qr_poller, spawn_avatar_prefetch, spawn_media_prefetch, spawn_rtt_probe, stop_qr_poller,
};
use crate::engine_preview::DialogEntry;
use crate::message_details::format_clock_time;
use crate::runtime::StorageWriteOp;
use crate::watcher::{
    BotPeerKind, PasscodeLockState, SavabilityContext, ServerUserStatus, TrackingPermission,
    is_message_savable,
};

/// Profile, dialogs, and folders fetched asynchronously after restoring a live session.
pub(crate) struct RestoredWorkspaceSync {
    pub(crate) account: AccountId,
    pub(crate) profile: Option<AccountProfile>,
    pub(crate) dialogs: Vec<TransportDialog>,
    pub(crate) folders: Vec<FolderSpec>,
}

/// Internal asynchronous messages delivered from background tasks to the command loop.
pub(crate) enum EngineAsyncMsg {
    Transport(Box<TransportUpdate>),
    WorkspaceSynced(Box<RestoredWorkspaceSync>),
    DownloadProgress(TransportTransferProgress),
    DownloadFinished {
        id: FullMsgId,
        result: Result<MediaDownloadOutput, String>,
    },
    AvatarLoaded {
        peer: PeerId,
        bytes: Option<Bytes>,
    },
    MediaThumbLoaded {
        id: FullMsgId,
        bytes: Option<Bytes>,
    },
    QrLoginResult(Box<Result<AuthState, DomainError>>),
    ProbeRttMs(u32),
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
    let profile = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_account_profile(account))
        .ok();
    let dialogs = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_dialogs(account, 100))
        .unwrap_or_default();
    let folders = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_folders(account))
        .unwrap_or_default();
    apply_fetched_workspace(state, account, profile, dialogs, folders);
}

pub(crate) fn apply_fetched_workspace(
    state: &mut EngineState,
    account: AccountId,
    profile: Option<AccountProfile>,
    fetched_dialogs: Vec<TransportDialog>,
    mut fetched_folders: Vec<FolderSpec>,
) {
    let mut home_dc = DcId::DC1;
    if let Some(p) = profile {
        home_dc = p.home_dc;
        let _ = state.accounts.upsert_account(p);
    }
    let _ = state.accounts.select_account(account);

    if !fetched_dialogs.is_empty() {
        state.dialogs = fetched_dialogs
            .into_iter()
            .map(dialog_entry_from_transport)
            .collect();
    }

    if !fetched_folders.is_empty() {
        if !fetched_folders.iter().any(|f| f.id == 0) {
            fetched_folders.insert(
                0,
                FolderSpec {
                    id: 0,
                    title: CompactString::const_new("All Chats"),
                    icon: FolderIcon::All,
                    unread_count: 0,
                    has_unmuted_unread: false,
                    flags: DialogFilterFlags::empty(),
                    pinned_peers: Vec::new(),
                    include_peers: Vec::new(),
                    exclude_peers: Vec::new(),
                    color_id: None,
                },
            );
        }
        state.folders = fetched_folders;
    }

    if !state.locale_overridden
        && state.settings.locale_code != "ru"
        && detect_russian_from_workspace(&state.dialogs, &state.folders)
    {
        state.settings.locale_code = CompactString::const_new("ru");
    }

    let dialog_peers: Vec<PeerId> = state.dialogs.iter().map(|d| d.peer).collect();
    spawn_avatar_prefetch(state, account, dialog_peers);
    spawn_rtt_probe(state, home_dc);
    spawn_account_update_listener(state, account);
}

fn dialog_entry_from_transport(td: TransportDialog) -> DialogEntry {
    let mut flags = td.dialog_flags;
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
        status_label: td.status_label,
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
                let ready_bytes = Bytes::clone(&output.bytes);
                let ready_mime = output.mime_type.clone();
                state.downloads.mark_completed(
                    id,
                    len,
                    Some(format!("cache://media/{}_{}", id.peer.get(), id.msg.get())),
                    output.file_name,
                    output.mime_type,
                );
                state.publisher.emit(CoreEvent::MediaViewerReady {
                    id,
                    bytes: ready_bytes,
                    mime_type: ready_mime,
                });
                state.emit_toast(CompactString::const_new("Download completed"));
            }
            Err(err) => {
                state.downloads.mark_failed(id);
                state.emit_error(&err);
            }
        },
        EngineAsyncMsg::AvatarLoaded { peer, bytes } => {
            if let Some(raw) = bytes {
                state.avatars.insert(peer, raw);
            }
        }
        EngineAsyncMsg::MediaThumbLoaded { id, bytes } => {
            if let Some(raw) = bytes {
                state.media_thumbs.insert(id, raw);
            }
        }
        EngineAsyncMsg::QrLoginResult(res) => handle_async_qr_result(state, *res),
        EngineAsyncMsg::WorkspaceSynced(sync) => {
            if !matches!(state.auth, AuthState::LoggedOut)
                && state.accounts.active_account() == Some(sync.account)
            {
                apply_fetched_workspace(
                    state,
                    sync.account,
                    sync.profile,
                    sync.dialogs,
                    sync.folders,
                );
            }
        }
        EngineAsyncMsg::ProbeRttMs(rtt) => {
            state.last_rtt_ms = rtt;
        }
    }
}

fn handle_async_qr_result(state: &mut EngineState, res: Result<AuthState, DomainError>) {
    if !matches!(
        state.auth,
        AuthState::LoggedOut | AuthState::QrTokenPending { .. }
    ) {
        stop_qr_poller(&state.qr_poll_running, &state.qr_stop_notify);
        return;
    }
    match res {
        Ok(AuthState::LoggedOut) => {}
        Ok(next_auth) => {
            match &next_auth {
                AuthState::QrTokenPending { .. } => ensure_qr_poller(state),
                AuthState::Authorized { account } => {
                    stop_qr_poller(&state.qr_poll_running, &state.qr_stop_notify);
                    sync_account_workspace(state, *account);
                }
                _ => stop_qr_poller(&state.qr_poll_running, &state.qr_stop_notify),
            }
            state.auth = next_auth.clone();
            state.publisher.emit(CoreEvent::AuthChanged(next_auth));
        }
        Err(err) => {
            stop_qr_poller(&state.qr_poll_running, &state.qr_stop_notify);
            state.emit_error(&err);
        }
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
        if state.start_mode == crate::engine::EngineStartMode::Live {
            spawn_media_prefetch(state, account, std::slice::from_ref(&message));
            spawn_avatar_prefetch(state, account, vec![message.sender]);
        }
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
