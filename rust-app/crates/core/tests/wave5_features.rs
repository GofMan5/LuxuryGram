#![forbid(unsafe_code)]
//! Integration tests covering Wave 5B core wiring: live update pump, BotToken/QR login,
//! Downloads sorting/scoping/progress, Receive-Only guard, Ghost-gated read receipts,
//! `SelectBetweenMessages`, dialog filtering/sorting, settings backup, `FunStat`, and Player.

mod wave5_infra;

use std::sync::Arc;
use std::time::Duration;

use compact_str::CompactString;
use luxurygram_core::EngineStartMode;
use luxurygram_domain::{
    AuthState, CoreCommand, CoreEvent, DialogFilterBar, DialogSortMode, DownloadCategory,
    DownloadScope, DownloadStatus, FullMsgId, GeneralToggles, GhostFlags, MarkReadMode,
    MessageRecord, MsgFlags, PeerId, SendSoundOverride, SpyToggles, TopicId, TransportUpdate,
    UiSnapshot,
};
use smallvec::SmallVec;

use self::wave5_infra::{Wave5State, acc, msg, peer, start_wave5_engine};

fn wait_until(
    engine: &luxurygram_core::CoreEngine,
    pred: impl Fn(&UiSnapshot) -> bool,
) -> Arc<UiSnapshot> {
    let handles = engine.handles();
    let mut snap = engine.load_snapshot();
    if pred(&snap) {
        return snap;
    }
    for _ in 0..50 {
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(30));
        snap = engine.load_snapshot();
        if pred(&snap) {
            return snap;
        }
    }
    snap
}

fn push_live_chat_sequence(state: &Wave5State, chat_peer: PeerId) {
    let live_msg = MessageRecord {
        id: FullMsgId::new(chat_peer, msg(301)),
        topic: TopicId::NONE,
        sender: chat_peer,
        sender_name: CompactString::const_new("Alice"),
        reply_to: None,
        date_unix: 1_765_000_250,
        edit_date_unix: None,
        flags: MsgFlags::empty(),
        text: CompactString::const_new("Live message v1"),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: None,
    };
    state
        .updates_tx
        .send(TransportUpdate::NewMessage {
            account: acc(700_001),
            message: live_msg.clone(),
        })
        .expect("send live new message");

    let mut edited = live_msg;
    edited.edit_date_unix = Some(1_765_000_260);
    edited.text = CompactString::const_new("Live message v2");
    state
        .updates_tx
        .send(TransportUpdate::MessageEdited {
            account: acc(700_001),
            message: edited,
        })
        .expect("send edit update");
    state
        .updates_tx
        .send(TransportUpdate::MessagesDeleted {
            account: acc(700_001),
            peer: Some(chat_peer),
            msg_ids: vec![msg(301)],
        })
        .expect("send delete update");
    state
        .updates_tx
        .send(TransportUpdate::UserStatus {
            account: acc(700_001),
            peer: chat_peer,
            is_online: false,
            status_unix: 1_765_000_270,
        })
        .expect("send user status");
    state
        .updates_tx
        .send(TransportUpdate::UserTyping {
            account: acc(700_001),
            peer: chat_peer,
            topic: TopicId::NONE,
            action_label: Some(CompactString::const_new("recording voice...")),
        })
        .expect("send typing");
}

#[test]
fn bot_token_syncs_workspace_and_live_updates_feed_anti_recall_and_watcher() {
    let (engine, state) = start_wave5_engine(EngineStartMode::Live);
    engine
        .try_send(CoreCommand::SubmitBotToken {
            token: CompactString::const_new("123456:ABCDEF-SECRET"),
        })
        .expect("bot token");

    let snap = wait_until(&engine, |s| {
        matches!(s.auth, AuthState::Authorized { .. }) && s.dialogs.len() >= 2
    });
    assert!(
        matches!(snap.auth, AuthState::Authorized { .. }),
        "Bot token authorizes session"
    );
    assert!(
        snap.folders.iter().any(|f| f.id == 0) && snap.folders.iter().any(|f| f.id == 5),
        "folders synced with synthetic All Chats + remote Admin folder"
    );

    let chat_peer = peer(501);
    engine
        .try_send(CoreCommand::SelectChat {
            peer: chat_peer,
            topic: TopicId::NONE,
        })
        .expect("select chat");
    push_live_chat_sequence(&state, chat_peer);

    let updated = wait_until(&engine, |s| {
        s.messages.iter().any(|m| {
            m.id.msg == msg(301)
                && m.flags.contains(MsgFlags::DELETED)
                && m.flags.contains(MsgFlags::EDITED)
                && m.revision_count == 1
        }) && !s.inspector.online_sessions.is_empty()
    });
    assert!(
        updated.messages.iter().any(|m| m.text == "Live message v2"),
        "live edit applied to SoA timeline"
    );
    assert!(
        !updated.inspector.deleted_history.is_empty(),
        "live deletion preserved in Anti-Recall"
    );
    assert!(
        updated
            .inspector
            .watcher_events
            .iter()
            .any(|e| e.old_value == "Live message v1"),
        "edit history logged to Watcher"
    );
    engine.shutdown();
}

#[test]
fn downloads_sort_scope_and_async_progress_work() {
    let (engine, _state) = start_wave5_engine(EngineStartMode::PreviewWorkspace);
    let snap0 = engine.load_snapshot();
    assert_eq!(
        snap0.downloads.items.len(),
        3,
        "ActiveAccount scope filters out secondary account download"
    );

    engine
        .try_send(CoreCommand::SetDownloadScope(DownloadScope::AllAccounts))
        .expect("all accounts scope");
    let all_snap = wait_until(&engine, |s| s.downloads.items.len() == 4);
    assert_eq!(
        all_snap.downloads.items.len(),
        4,
        "AllAccounts reveals 4 items"
    );

    engine
        .try_send(CoreCommand::SetDownloadCategory(DownloadCategory::Video))
        .expect("video category");
    let video_snap = wait_until(&engine, |s| {
        s.downloads.category == DownloadCategory::Video && s.downloads.items.len() == 1
    });
    assert_eq!(
        video_snap.downloads.items[0].file_name, "gpui_scroll_120fps.mp4",
        "Video category filters properly"
    );

    let target_id = FullMsgId::new(snap0.dialogs[0].peer, msg(104));
    engine
        .try_send(CoreCommand::SetDownloadCategory(DownloadCategory::All))
        .expect("reset category");
    engine
        .try_send(CoreCommand::StartDownload {
            id: target_id,
            category: DownloadCategory::Video,
        })
        .expect("start download");

    let done_snap = wait_until(&engine, |s| {
        s.downloads
            .items
            .iter()
            .any(|i| i.id == target_id && i.status == DownloadStatus::Completed)
    });
    let completed = done_snap
        .downloads
        .items
        .iter()
        .find(|i| i.id == target_id)
        .expect("downloaded item present");
    assert_eq!(
        completed.downloaded_bytes, 11,
        "downloaded byte count tracked"
    );
    engine.shutdown();
}

fn verify_receive_only_blocking(
    engine: &luxurygram_core::CoreEngine,
    state: &Wave5State,
    chat_peer: PeerId,
    mut settings: luxurygram_domain::LuxurySettings,
) -> Arc<UiSnapshot> {
    settings.spy.insert(SpyToggles::RECEIVE_ONLY_MODE);
    engine
        .try_send(CoreCommand::UpdateSettings(settings))
        .expect("enable receive only");
    engine
        .try_send(CoreCommand::SendTextMessage {
            peer: chat_peer,
            topic: TopicId::NONE,
            text: "should be blocked".to_owned(),
            reply_to: None,
            sound: SendSoundOverride::UseDefault,
        })
        .expect("blocked send");
    engine
        .try_send(CoreCommand::MarkReadLocalOrServer {
            peer: chat_peer,
            max_id: msg(105),
            mode: MarkReadMode::LocalOnly,
        })
        .expect("local read allowed");

    let read_snap = wait_until(engine, |s| {
        s.dialogs
            .iter()
            .find(|d| d.peer == chat_peer)
            .is_some_and(|d| d.unread_count == 0)
    });
    assert_eq!(
        read_snap.dialogs[0].unread_count, 0,
        "LocalOnly clears unread"
    );
    let calls = state.calls.lock().clone();
    assert!(
        calls.iter().any(|c| c == "set_receive_only_mode:Enabled"),
        "ReceiveOnly synced to TransportPort: {calls:?}"
    );
    assert!(
        !calls.iter().any(|c| c.starts_with("send_text:")),
        "ReceiveOnly blocks send_text_message: {calls:?}"
    );
    read_snap
}

#[test]
fn receive_only_mode_and_ghost_read_gate_block_outgoing_rpcs() {
    let (engine, state) = start_wave5_engine(EngineStartMode::PreviewWorkspace);
    let snap0 = engine.load_snapshot();
    let chat_peer = snap0.dialogs[0].peer;
    let read_snap = verify_receive_only_blocking(
        &engine,
        &state,
        chat_peer,
        snap0.control_center.settings.clone(),
    );

    let mut next_cfg = read_snap.control_center.settings.clone();
    next_cfg.spy.remove(SpyToggles::RECEIVE_ONLY_MODE);
    engine
        .try_send(CoreCommand::UpdateSettings(next_cfg))
        .expect("disable receive only");
    engine
        .try_send(CoreCommand::SetGhostMode {
            account: None,
            flags: GhostFlags::SUPPRESS_READ_MESSAGES,
        })
        .expect("ghost suppress read");
    engine
        .try_send(CoreCommand::MarkReadLocalOrServer {
            peer: chat_peer,
            max_id: msg(109),
            mode: MarkReadMode::SendServerRead,
        })
        .expect("ghost gated read");

    let _ = wait_until(&engine, |s| {
        s.control_center
            .effective_ghost
            .contains(GhostFlags::SUPPRESS_READ_MESSAGES)
    });
    assert!(
        !state
            .calls
            .lock()
            .iter()
            .any(|c| c.starts_with("mark_history_read:")),
        "Ghost SUPPRESS_READ_MESSAGES blocks server mark_history_read"
    );

    engine
        .try_send(CoreCommand::SetGhostMode {
            account: None,
            flags: GhostFlags::empty(),
        })
        .expect("clear ghost");
    engine
        .try_send(CoreCommand::MarkReadLocalOrServer {
            peer: chat_peer,
            max_id: msg(110),
            mode: MarkReadMode::SendServerRead,
        })
        .expect("server read allowed");

    let handles = engine.handles();
    for _ in 0..30 {
        if state
            .calls
            .lock()
            .iter()
            .any(|c| c.starts_with("mark_history_read:"))
        {
            break;
        }
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(25));
    }
    assert!(
        state
            .calls
            .lock()
            .iter()
            .any(|c| c == &format!("mark_history_read:{}:110", chat_peer.get())),
        "mark_history_read transmitted once Ghost & ReceiveOnly allow"
    );
    engine.shutdown();
}

#[test]
fn select_between_dialog_filters_player_and_settings_backup_work() {
    let (engine, _state) = start_wave5_engine(EngineStartMode::PreviewWorkspace);
    let snap0 = engine.load_snapshot();
    let chat_peer = snap0.dialogs[0].peer;

    engine
        .try_send(CoreCommand::SelectBetweenMessages {
            peer: chat_peer,
            topic: TopicId::NONE,
            start_msg: msg(108),
            end_msg: msg(103),
        })
        .expect("reversed select between");
    engine
        .try_send(CoreCommand::SetDialogFilterBar(DialogFilterBar::AdminsOnly))
        .expect("admins only");
    engine
        .try_send(CoreCommand::SetDialogSortMode(
            DialogSortMode::DateOldestFirst,
        ))
        .expect("oldest first");
    engine
        .try_send(CoreCommand::PlayVoiceOrAudio {
            id: FullMsgId::new(chat_peer, msg(105)),
            start_secs: 15,
        })
        .expect("play voice");
    engine
        .try_send(CoreCommand::PlayerSeek { position_secs: 45 })
        .expect("seek");
    engine
        .try_send(CoreCommand::ExportSettingsBackup { path: None })
        .expect("export backup");

    let (got_selected_toast, _) = drain_selection_and_backup(&engine);
    let final_snap = engine.load_snapshot();
    assert!(
        got_selected_toast,
        "reversed SelectBetween counts 103..=108 (6 items)"
    );
    assert_eq!(
        final_snap.dialog_filter_bar,
        DialogFilterBar::AdminsOnly,
        "AdminsOnly filter bar reflected in snapshot"
    );
    assert_eq!(final_snap.dialogs.len(), 3, "3 admin showcase dialogs");
    assert_eq!(
        final_snap.dialogs[0].title, "Luxury Music Studio",
        "DateOldestFirst places oldest admin chat first"
    );
    assert_eq!(
        final_snap.player.position_secs, 45,
        "player seek updated snapshot"
    );

    let mut custom_cfg = final_snap.control_center.settings.clone();
    custom_cfg
        .general
        .insert(GeneralToggles::FIT_ALL_FOLDER_TABS);
    let custom_json = serde_json::to_string_pretty(&custom_cfg).expect("serialize settings");
    engine
        .try_send(CoreCommand::ImportSettingsBackup {
            path: None,
            raw_json: Some(custom_json),
        })
        .expect("import backup");
    let imported = wait_until(&engine, |s| {
        s.control_center
            .settings
            .general
            .contains(GeneralToggles::FIT_ALL_FOLDER_TABS)
    });
    assert!(
        imported
            .control_center
            .settings
            .general
            .contains(GeneralToggles::FIT_ALL_FOLDER_TABS),
        "ImportSettingsBackup restores general flags cleanly"
    );
    engine.shutdown();
}

fn drain_selection_and_backup(engine: &luxurygram_core::CoreEngine) -> (bool, Option<String>) {
    let handles = engine.handles();
    let mut got_selected_toast = false;
    let mut got_backup_json = None;
    for _ in 0..40 {
        if let Ok(evt) = handles.event_rx.recv_timeout(Duration::from_millis(30)) {
            match evt {
                CoreEvent::Toast { message } if message == "Selected 6 messages" => {
                    got_selected_toast = true;
                }
                CoreEvent::SettingsBackupReady { json } => {
                    got_backup_json = Some(json);
                }
                _ => {}
            }
        }
        let s = engine.load_snapshot();
        if got_selected_toast
            && got_backup_json.is_some()
            && s.dialog_filter_bar == DialogFilterBar::AdminsOnly
            && s.dialog_sort_mode == DialogSortMode::DateOldestFirst
            && s.player.position_secs == 45
        {
            break;
        }
    }
    (got_selected_toast, got_backup_json)
}
