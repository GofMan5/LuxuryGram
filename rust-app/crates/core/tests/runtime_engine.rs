#![forbid(unsafe_code)]
//! Concurrency and integration tests for `ComputeBudget`, `ArcSwap<UiSnapshot>` coherence,
//! `StorageWriterActor` sequential FIFO writes, and `CoreEngine` command dispatch.

mod runtime_infra;

use std::time::Duration;

use compact_str::CompactString;
use luxurygram_core::{
    ComputeBudget, CoreEngine, EngineStartMode, StorageWriteOp, StorageWriterActor, Topology,
    create_engine_buses,
};
use luxurygram_domain::{
    AuthState, CoreCommand, FullMsgId, MessageRecord, MsgFlags, PeerId, SendSoundOverride,
    ThemePreset, ToggleState, TopicId,
};
use smallvec::SmallVec;

use self::runtime_infra::{acc, mock_core_ports, msg};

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
