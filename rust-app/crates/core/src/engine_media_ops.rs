//! Outgoing media sends, read acknowledgments (Ghost + Receive-Only gated), and async downloads.

use std::path::Path;
use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    CoreCommand, DownloadCategory, FullMsgId, LuxurySettings, MarkReadMode, MediaAttachmentKind,
    MediaMeta, MessageRecord, MsgFlags, MsgId, PeerId, SendSoundOverride, SpyToggles, ToggleState,
    TopicId,
};
use smallvec::SmallVec;

use crate::engine::EngineState;
use crate::engine_downloads::{handle_export_settings_backup, handle_import_settings_backup};
use crate::engine_features::{
    handle_fetch_funstat, handle_play_voice_or_audio, handle_player_seek, handle_player_toggle_play,
};
use crate::engine_preview::proxy_presence;
use crate::engine_updates::EngineAsyncMsg;
use crate::ghost::{ChatSilenceMandate, GhostScheduleInput, GhostScheduleKind};
use crate::runtime::StorageWriteOp;

pub(crate) fn dispatch_wave5_command(state: &mut EngineState, cmd: CoreCommand) {
    match cmd {
        CoreCommand::SetDialogFilterBar(bar) => {
            state.settings.dialog_filter_bar = bar;
            state.persist_settings();
        }
        CoreCommand::SetDialogSortMode(mode) => {
            state.settings.dialog_sort_mode = mode;
            state.persist_settings();
        }
        CoreCommand::SetHideChat { peer, hidden } => {
            if hidden.is_enabled() {
                if !state.settings.hidden_chats.contains(&peer)
                    && state.settings.hidden_chats.len() < 1024
                {
                    state.settings.hidden_chats.push(peer);
                }
            } else {
                state.settings.hidden_chats.retain(|&p| p != peer);
            }
            state.persist_settings();
        }
        CoreCommand::SetHideAccount { account, hidden } => {
            if hidden.is_enabled() {
                if !state.settings.hidden_accounts.contains(&account) {
                    state.settings.hidden_accounts.push(account);
                }
            } else {
                state.settings.hidden_accounts.retain(|&a| a != account);
            }
            state.persist_settings();
        }
        CoreCommand::ExportSettingsBackup { path } => {
            handle_export_settings_backup(state, path.as_deref());
        }
        CoreCommand::ImportSettingsBackup { path, raw_json } => {
            handle_import_settings_backup(state, path, raw_json);
        }
        CoreCommand::StartDownload { id, category } => handle_start_download(state, id, category),
        CoreCommand::SetDownloadCategory(category) => state.downloads.set_category(category),
        CoreCommand::SetDownloadScope(scope) => state.downloads.set_scope(scope),
        CoreCommand::PlayVoiceOrAudio { id, start_secs } => {
            handle_play_voice_or_audio(state, id, start_secs);
        }
        CoreCommand::PlayerSeek { position_secs } => handle_player_seek(state, position_secs),
        CoreCommand::PlayerTogglePlay => handle_player_toggle_play(state),
        CoreCommand::FetchFunStat { peer } => handle_fetch_funstat(state, peer),
        _ => {}
    }
}

/// Checks if strict `ReceiveOnlyMode` blocks an outgoing action and surfaces an error if so.
pub(crate) fn is_receive_only_blocked(state: &EngineState, action_label: &str) -> bool {
    if state.settings.spy.contains(SpyToggles::RECEIVE_ONLY_MODE) {
        state.emit_error(&format!(
            "Receive-only mode blocked outgoing action: {action_label}"
        ));
        return true;
    }
    false
}

/// Pushes current `SpyToggles::RECEIVE_ONLY_MODE` policy into [`luxurygram_domain::TransportPort`].
pub(crate) fn sync_receive_only_transport(state: &EngineState, settings: &LuxurySettings) {
    let mode = if settings.spy.contains(SpyToggles::RECEIVE_ONLY_MODE) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    if let Err(err) = state.ports.transport.set_receive_only_mode(None, mode) {
        state.emit_error(&err);
    }
}

/// Pushes active proxy and WebSocket transport mode into [`luxurygram_domain::TransportPort`].
pub(crate) fn sync_transport_network(state: &EngineState) {
    let proxy = state.settings.proxy.clone();
    let ws_mode = state.settings.ws_transport_mode;
    if let Err(err) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.configure_network(proxy, ws_mode))
    {
        state.emit_error(&err);
    }
}

pub(crate) fn handle_send_media(
    state: &mut EngineState,
    peer: PeerId,
    topic: TopicId,
    path: &str,
    caption: Option<&str>,
    sound: SendSoundOverride,
) {
    if is_receive_only_blocked(state, "send_media_file") {
        return;
    }
    let Some(acc) = state.accounts.active_account() else {
        return;
    };
    let meta = infer_media_meta_from_path(path);
    let now = state.ports.clock.now_unix_secs();
    let silent = state
        .ghost
        .should_send_without_sound(acc, sound, ChatSilenceMandate::Normal);
    let scheduled_at = state.ghost.apply_ghost_scheduling(
        acc,
        GhostScheduleInput {
            kind: GhostScheduleKind::Regular,
            existing_schedule_date: None,
            total_file_bytes: meta.size_bytes.unwrap_or(0),
            proxy: proxy_presence(&state.settings.proxy),
        },
        now,
    );
    let local_id =
        MsgId::try_new(state.pending_msg_seq).unwrap_or(MsgId::try_new(-1).expect("-1 != 0"));
    state.pending_msg_seq = state.pending_msg_seq.saturating_sub(1);
    let mut flags = MsgFlags::OUTGOING | MsgFlags::HAS_MEDIA;
    flags.set(MsgFlags::SILENT, silent);
    flags.set(MsgFlags::SCHEDULED, scheduled_at.is_some());
    let sender_peer = PeerId::try_new(acc.get()).unwrap_or(peer);
    let sender_name = state.accounts.get(acc).map_or_else(
        || CompactString::const_new("Me"),
        |p| p.display_name.clone(),
    );
    let local_key = FullMsgId::new(peer, local_id);
    let record = MessageRecord {
        id: local_key,
        topic,
        sender: sender_peer,
        sender_name,
        reply_to: None,
        date_unix: scheduled_at.unwrap_or(now),
        edit_date_unix: None,
        flags,
        text: CompactString::from(caption.unwrap_or("")),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: Some(meta),
    };
    state
        .timeline
        .ingest_messages(peer, topic, vec![record.clone()], 0);

    let effective_sound = if sound == SendSoundOverride::UseDefault && silent {
        SendSoundOverride::ForceSilent
    } else {
        sound
    };
    let send_res = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.send_media_file(
            acc,
            peer,
            topic,
            path,
            caption,
            effective_sound,
            scheduled_at,
        ));
    let final_record = match send_res {
        Ok(server_id) => {
            let new_key = FullMsgId::new(peer, server_id);
            let _ = state
                .timeline
                .apply_rekey(peer, topic, local_key, new_key, None);
            MessageRecord {
                id: new_key,
                ..record
            }
        }
        Err(err) => {
            state.emit_error(&err);
            record
        }
    };
    if let Some(actor) = &state.storage_actor {
        let _ = actor.enqueue(StorageWriteOp::IndexMessages {
            account: acc,
            messages: vec![final_record],
        });
    }
}

pub(crate) fn handle_mark_read(
    state: &mut EngineState,
    peer: PeerId,
    max_id: MsgId,
    mode: MarkReadMode,
) {
    if let Some(dialog) = state.dialogs.iter_mut().find(|d| d.peer == peer) {
        dialog.unread_count = 0;
        dialog.unread_mentions = 0;
    }
    if mode != MarkReadMode::SendServerRead {
        state.emit_toast(CompactString::const_new("Marked read locally"));
        return;
    }
    if is_receive_only_blocked(state, "mark_history_read") {
        return;
    }
    let Some(acc) = state.accounts.active_account() else {
        return;
    };
    if state.ghost.suppress_read_messages(acc) {
        state.emit_toast(CompactString::const_new(
            "Ghost Mode blocked server read receipt",
        ));
        return;
    }
    if let Err(err) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.mark_history_read(acc, peer, max_id))
    {
        state.emit_error(&err);
    }
}

pub(crate) fn handle_start_download(
    state: &mut EngineState,
    id: FullMsgId,
    category: DownloadCategory,
) {
    let Some(acc) = state.accounts.active_account() else {
        state.emit_error(&"no active account for download");
        return;
    };
    let rec = state.timeline.get_record(id.peer, state.active_topic, id);
    let now = state.ports.clock.now_unix_secs();
    state.downloads.enqueue_start(
        id,
        acc,
        category,
        rec.as_ref().and_then(|r| r.media.as_ref()),
        now,
    );

    let transport = Arc::clone(&state.ports.transport);
    let media_cache = Arc::clone(&state.ports.media_cache);
    let async_tx = state.async_tx.clone();
    state.pools.tokio_handle().spawn(async move {
        let (prog_tx, prog_rx) = flume::bounded(32);
        let fwd_tx = async_tx.clone();
        let prog_task = tokio::spawn(async move {
            while let Ok(progress) = prog_rx.recv_async().await {
                if fwd_tx
                    .send_async(EngineAsyncMsg::DownloadProgress(progress))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });

        let dl_res = transport.download_media_file(acc, id, Some(prog_tx)).await;
        let _ = prog_task.await;
        let mapped = match dl_res {
            Ok(out) => {
                let _ = media_cache.put_media(id, Bytes::clone(&out.bytes)).await;
                Ok(out)
            }
            Err(err) => Err(err.to_string()),
        };
        let _ = async_tx
            .send_async(EngineAsyncMsg::DownloadFinished { id, result: mapped })
            .await;
    });
}

#[must_use]
fn infer_media_meta_from_path(raw_path: &str) -> MediaMeta {
    let path = Path::new(raw_path);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(CompactString::from);
    let size_bytes = std::fs::metadata(path).ok().map(|m| m.len());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let (kind, mime_type) = match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif") => (
            MediaAttachmentKind::Photo,
            Some(CompactString::const_new("image/png")),
        ),
        Some("mp4" | "mov" | "mkv" | "webm") => (
            MediaAttachmentKind::Video,
            Some(CompactString::const_new("video/mp4")),
        ),
        Some("ogg" | "opus" | "mp3" | "wav" | "flac") => (
            MediaAttachmentKind::Voice,
            Some(CompactString::const_new("audio/ogg")),
        ),
        Some("webp" | "tgs") => (
            MediaAttachmentKind::Sticker,
            Some(CompactString::const_new("image/webp")),
        ),
        _ => (
            MediaAttachmentKind::Document,
            Some(CompactString::const_new("application/octet-stream")),
        ),
    };
    MediaMeta {
        kind,
        file_name,
        size_bytes,
        mime_type,
        ..MediaMeta::default()
    }
}
