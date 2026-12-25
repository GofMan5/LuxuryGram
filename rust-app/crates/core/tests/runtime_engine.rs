#![forbid(unsafe_code)]
//! Concurrency and integration tests for `ComputeBudget`, `ArcSwap<UiSnapshot>` coherence,
//! `StorageWriterActor` sequential FIFO writes, and `CoreEngine` command dispatch.

mod runtime_infra;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use compact_str::CompactString;
use luxurygram_core::{
    ComputeBudget, CoreEngine, EngineStartMode, StorageWriteOp, StorageWriterActor, Topology,
    create_engine_buses,
};
use luxurygram_domain::{
    AuthState, CoreCommand, DcId, DialogRowFlags, FullMsgId, MessageRecord, MsgFlags, PeerId,
    RestoredSessionInfo, SendSoundOverride, SessionKeyId, ThemePreset, ToggleState, TopicId,
    TransportDialog, WsTransportMode,
};
use smallvec::SmallVec;

use self::runtime_infra::{MockStorageState, acc, mock_core_ports, msg};

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).unwrap_or_else(|e| panic!("valid peer id {raw}: {e}"))
}

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

#[test]
fn compute_budget_reserves_one_ui_core() {
    let budget = ComputeBudget::from_topology(Topology {
        logical: 12,
        physical: 10,
        performance_logical: 8,
        efficiency_logical: 4,
        groups: 1,
    });
    assert_eq!(
        budget.workers, 9,
        "reserves 1 UI core and weights E-cores at 0.5"
    );
}

#[test]
fn storage_writer_actor_executes_sequentially_and_flushes() {
    let (ports, state) = mock_core_ports();
    let (_cmd_tx, _cmd_rx, evt_tx, _evt_rx) = create_engine_buses();
    let actor = unwrap_ok(
        StorageWriterActor::spawn(ports.storage, evt_tx),
        "spawn actor",
    );
    let rec = MessageRecord {
        id: FullMsgId::new(peer(10), msg(1)),
        topic: TopicId::NONE,
        sender: peer(10),
        sender_name: CompactString::from("Bob"),
        reply_to: None,
        date_unix: 1_765_000_001,
        edit_date_unix: None,
        flags: MsgFlags::DELETED,
        text: CompactString::from("x"),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: None,
    };
    unwrap_ok(
        actor.enqueue(StorageWriteOp::SaveSettings(Box::default())),
        "settings",
    );
    unwrap_ok(
        actor.enqueue(StorageWriteOp::SaveFilters(Vec::new())),
        "filters",
    );
    unwrap_ok(
        actor.enqueue(StorageWriteOp::SaveDeletedMessages {
            account: acc(1),
            messages: vec![rec],
        }),
        "deleted",
    );
    unwrap_ok(actor.flush(), "flush ack");
    assert_eq!(
        *state.writes.lock(),
        vec!["save_settings", "save_filters", "save_deleted"],
        "FIFO write order"
    );
    actor.shutdown();
}

#[test]
fn core_engine_preview_workspace_and_command_roundtrip() {
    let (ports, _state) = mock_core_ports();
    let engine = unwrap_ok(
        CoreEngine::start(ports, EngineStartMode::PreviewWorkspace),
        "start engine",
    );

    let initial = engine.load_snapshot();
    assert!(
        matches!(initial.auth, AuthState::Authorized { .. }),
        "preview workspace boots directly authorized into chat workspace"
    );
    assert!(
        !initial.accounts.is_empty() && !initial.dialogs.is_empty() && !initial.messages.is_empty(),
        "preview seeded"
    );
    assert!(
        initial.dialogs.len() >= 6 && initial.folders.len() >= 4,
        "rich Wave 5 preview dialogs and folders seeded"
    );
    assert!(
        initial.player.track_id.is_some() && !initial.downloads.items.is_empty(),
        "rich Wave 5 preview player and downloads seeded"
    );
    let target_peer = initial.dialogs[0].peer;
    let first_msg = initial.messages[0].id;
    let init_count = initial.messages.len();

    unwrap_ok(
        engine.try_send(CoreCommand::SelectChat {
            peer: target_peer,
            topic: TopicId::NONE,
        }),
        "select",
    );
    unwrap_ok(
        engine.try_send(CoreCommand::SendTextMessage {
            peer: target_peer,
            topic: TopicId::NONE,
            text: "smoke message".to_owned(),
            reply_to: None,
            sound: SendSoundOverride::ForceSilent,
        }),
        "send",
    );
    unwrap_ok(
        engine.try_send(CoreCommand::SetThemePreset(ThemePreset::Daylight)),
        "theme",
    );
    unwrap_ok(
        engine.try_send(CoreCommand::SetWatchChat {
            peer: target_peer,
            state: ToggleState::Enabled,
        }),
        "watch",
    );
    unwrap_ok(
        engine.try_send(CoreCommand::DeleteMessages {
            ids: vec![first_msg],
            peer: target_peer,
        }),
        "delete",
    );
    unwrap_ok(engine.try_send(CoreCommand::StartQrLogin), "qr login");

    let handles = engine.handles();
    let mut observed = engine.load_snapshot();
    for _ in 0..40 {
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(50));
        observed = engine.load_snapshot();
        if observed.messages.len() > init_count
            && observed.control_center.settings.theme_preset == ThemePreset::Daylight
            && matches!(observed.auth, AuthState::QrTokenPending { .. })
        {
            break;
        }
    }
    assert!(
        observed.messages.len() > init_count,
        "message appended to snapshot"
    );
    assert_eq!(
        observed.control_center.settings.theme_preset,
        ThemePreset::Daylight,
        "theme applied"
    );
    assert!(
        matches!(observed.auth, AuthState::QrTokenPending { .. }),
        "QR auth transitioned"
    );
    engine.shutdown();
}

#[test]
fn preview_avatars_use_initials_and_all_chats_folder_tracks_locale() {
    let (ports, _state) = mock_core_ports();
    let engine = unwrap_ok(
        CoreEngine::start(ports, EngineStartMode::PreviewWorkspace),
        "start preview engine",
    );
    let initial = engine.load_snapshot();
    assert_eq!(
        initial.dialogs.len(),
        6,
        "All Chats keeps exactly 6 active preview chats and excludes archived sample"
    );

    let alice = initial
        .dialogs
        .iter()
        .find(|d| d.peer == peer(100_042))
        .expect("Elena Voronova present");
    assert!(
        alice.avatar_bytes.is_some(),
        "portrait preview dialog keeps avatar bytes"
    );
    assert!(
        initial
            .dialogs
            .iter()
            .filter(|d| d.peer != peer(100_042))
            .all(|d| d.avatar_bytes.is_none()),
        "synthetic group/channel/music/bot/saved rows use initials without avatar bytes"
    );

    let handles = engine.handles();
    let mut ru_settings = initial.control_center.settings.clone();
    ru_settings.locale_code = CompactString::const_new("ru");
    unwrap_ok(
        engine.try_send(CoreCommand::UpdateSettings(ru_settings)),
        "apply ru locale",
    );
    let mut snap_ru = engine.load_snapshot();
    for _ in 0..40 {
        if snap_ru
            .folders
            .first()
            .is_some_and(|f| f.id == 0 && f.title == "Все чаты")
        {
            break;
        }
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(50));
        snap_ru = engine.load_snapshot();
    }
    assert_eq!(
        snap_ru.folders.first().map(|f| f.title.as_str()),
        Some("Все чаты"),
        "Russian locale uses Все чаты folder label"
    );

    let mut en_settings = snap_ru.control_center.settings.clone();
    en_settings.locale_code = CompactString::const_new("en");
    unwrap_ok(
        engine.try_send(CoreCommand::UpdateSettings(en_settings)),
        "apply en locale",
    );
    let mut snap_en = engine.load_snapshot();
    for _ in 0..40 {
        if snap_en
            .folders
            .first()
            .is_some_and(|f| f.id == 0 && f.title == "All Chats")
        {
            break;
        }
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(50));
        snap_en = engine.load_snapshot();
    }
    assert_eq!(
        snap_en.folders.first().map(|f| f.title.as_str()),
        Some("All Chats"),
        "English locale uses All Chats folder label"
    );
    engine.shutdown();
}

fn seed_restored_live_mock(state: &MockStorageState, restored_acc: luxurygram_domain::AccountId) {
    {
        let mut settings = state.settings.lock();
        settings.theme_preset = ThemePreset::Daylight;
        settings.accent_override_rgb = Some(0x00D4_A853);
        settings.locale_code = CompactString::const_new("ru");
        settings.ui_scale_percent = 125;
    }
    state.restored_sessions.lock().push(RestoredSessionInfo {
        session_key: SessionKeyId::default_profile(),
        account_id: Some(restored_acc),
        home_dc: unwrap_ok(DcId::try_new(2), "dc2"),
    });
    state.dialogs.lock().push(TransportDialog {
        peer: peer(100_077),
        topic: TopicId::NONE,
        title: CompactString::const_new("Restored Peer"),
        username: None,
        preview: CompactString::const_new("Persisted tdata ready"),
        last_message_unix: 1_765_000_010,
        top_message_id: Some(msg(99)),
        unread_count: 1,
        unread_mentions: 0,
        is_pinned: false,
        is_muted: false,
        is_online: true,
        admin: ToggleState::Disabled,
        folder_ids: vec![0],
        status_label: CompactString::const_new("online"),
        dialog_flags: DialogRowFlags::IS_CONTACT,
    });
}

fn assert_restored_boot(
    snap: &luxurygram_domain::UiSnapshot,
    expected_acc: luxurygram_domain::AccountId,
    expected_theme: ThemePreset,
    expected_accent: Option<u32>,
    state: &MockStorageState,
) {
    assert_eq!(
        snap.auth,
        AuthState::Authorized {
            account: expected_acc,
        },
        "Live boot with restored session starts Authorized"
    );
    assert_eq!(
        snap.active_account,
        Some(expected_acc),
        "restored account selected immediately"
    );
    assert_eq!(
        snap.control_center.settings.accent_override_rgb, expected_accent,
        "persisted accent_override_rgb matches"
    );
    assert_eq!(
        snap.control_center.settings.theme_preset, expected_theme,
        "persisted theme_preset matches"
    );
    assert_eq!(
        state.qr_exports.load(Ordering::Relaxed),
        0,
        "restored authorized boot must never trigger auto QR export"
    );
}

#[test]
fn live_engine_restores_persisted_session_without_qr_and_persists_settings() {
    let (ports, state) = mock_core_ports();
    let restored_acc = acc(888_001);
    seed_restored_live_mock(&state, restored_acc);

    let engine = unwrap_ok(
        CoreEngine::start(ports.clone(), EngineStartMode::Live),
        "start live engine with restored session",
    );
    let initial = engine.load_snapshot();
    assert_restored_boot(
        &initial,
        restored_acc,
        ThemePreset::Daylight,
        Some(0x00D4_A853),
        &state,
    );
    assert_eq!(
        initial.control_center.settings.locale_code, "ru",
        "persisted locale"
    );
    assert_eq!(
        initial.control_center.settings.ui_scale_percent, 125,
        "persisted scale"
    );

    let handles = engine.handles();
    let mut synced = engine.load_snapshot();
    for _ in 0..40 {
        if synced.dialogs.len() == 1
            && synced
                .accounts
                .first()
                .is_some_and(|a| a.display_name == "Tester")
        {
            break;
        }
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(50));
        synced = engine.load_snapshot();
    }
    assert_eq!(
        synced.dialogs.len(),
        1,
        "async workspace sync loaded dialogs"
    );

    let mut updated = synced.control_center.settings.clone();
    updated.accent_override_rgb = Some(0x0012_3456);
    updated.theme_preset = ThemePreset::TintedBlue;
    unwrap_ok(
        engine.try_send(CoreCommand::UpdateSettings(updated)),
        "update settings",
    );
    unwrap_ok(
        engine.try_send(CoreCommand::SetWsTransportMode(WsTransportMode::Always)),
        "update ws transport",
    );
    engine.shutdown();

    let restarted = unwrap_ok(
        CoreEngine::start(ports, EngineStartMode::Live),
        "restart live",
    );
    let snap2 = restarted.load_snapshot();
    assert_restored_boot(
        &snap2,
        restored_acc,
        ThemePreset::TintedBlue,
        Some(0x0012_3456),
        &state,
    );
    assert_eq!(
        snap2.control_center.settings.ws_transport_mode,
        WsTransportMode::Always,
        "updated ws_transport_mode persists across restart"
    );
    restarted.shutdown();
}

#[test]
fn preview_send_and_edit_route_through_transport_without_error() {
    let (ports, state) = mock_core_ports();
    let engine = unwrap_ok(
        CoreEngine::start(ports, EngineStartMode::PreviewWorkspace),
        "start preview engine",
    );
    let initial = engine.load_snapshot();
    let target_peer = initial.dialogs[0].peer;
    let first_msg = initial.messages[0].id;
    let init_count = initial.messages.len();

    unwrap_ok(
        engine.try_send(CoreCommand::SendTextMessage {
            peer: target_peer,
            topic: TopicId::NONE,
            text: "local preview text".to_owned(),
            reply_to: None,
            sound: SendSoundOverride::ForceSilent,
        }),
        "send preview text",
    );
    unwrap_ok(
        engine.try_send(CoreCommand::EditMessage {
            id: first_msg,
            new_text: "edited preview text".to_owned(),
        }),
        "edit preview text",
    );

    let handles = engine.handles();
    let mut errors = Vec::new();
    let mut observed = engine.load_snapshot();
    for _ in 0..40 {
        while let Ok(ev) = handles.event_rx.try_recv() {
            if let luxurygram_domain::CoreEvent::RecoverableError { summary } = ev {
                errors.push(summary);
            }
        }
        observed = engine.load_snapshot();
        if observed.messages.len() > init_count
            && observed
                .messages
                .iter()
                .any(|m| m.id == first_msg && m.text == "edited preview text")
        {
            break;
        }
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(50));
    }

    assert!(
        errors.is_empty(),
        "preview send/edit must not emit RecoverableError: {errors:?}"
    );
    assert_eq!(
        state.send_text_calls.load(Ordering::Relaxed),
        1,
        "CoreEngine keeps routing SendTextMessage through TransportPort"
    );
    assert_eq!(
        state.edit_calls.load(Ordering::Relaxed),
        1,
        "CoreEngine keeps routing EditMessage through TransportPort"
    );
    assert!(
        observed
            .messages
            .iter()
            .any(|m| m.text == "local preview text"),
        "sent preview message appears locally in timeline"
    );
    engine.shutdown();
}

#[test]
fn wave18_3_load_media_viewer_videonote_without_thumb_emits_empty_ready() {
    let (mut ports, _state) = mock_core_ports();
    ports.transport = Arc::new(luxurygram_core::PreviewLocalTransport::new(ports.transport));
    let engine = unwrap_ok(
        CoreEngine::start(ports, EngineStartMode::PreviewWorkspace),
        "start preview engine",
    );
    let snap = engine.load_snapshot();
    let vnote = snap
        .messages
        .iter()
        .find(|m| {
            m.media.as_ref().is_some_and(|meta| {
                meta.kind == luxurygram_domain::MediaAttachmentKind::VideoNote
                    && meta.thumbnail_bytes.is_none()
            })
        })
        .unwrap_or_else(|| panic!("seeded VideoNote without thumbnail missing"));
    let vnote_id = vnote.id;

    unwrap_ok(
        engine.try_send(CoreCommand::LoadMediaViewer { id: vnote_id }),
        "load videonote viewer",
    );

    let handles = engine.handles();
    let mut saw_error = false;
    let mut saw_empty_ready = false;
    for _ in 0..40 {
        if let Ok(ev) = handles.event_rx.recv_timeout(Duration::from_millis(50)) {
            match ev {
                luxurygram_domain::CoreEvent::RecoverableError { summary }
                    if summary.contains("media payload unavailable offline") =>
                {
                    saw_error = true;
                }
                luxurygram_domain::CoreEvent::MediaViewerReady {
                    id,
                    bytes,
                    mime_type,
                } if id == vnote_id && bytes.is_empty() && mime_type.is_none() => {
                    saw_empty_ready = true;
                }
                _ => {}
            }
        }
        if saw_error && saw_empty_ready {
            break;
        }
    }

    assert!(saw_error, "expected offline unavailable error");
    assert!(
        saw_empty_ready,
        "expected empty MediaViewerReady to stop spinner"
    );
    engine.shutdown();
}
