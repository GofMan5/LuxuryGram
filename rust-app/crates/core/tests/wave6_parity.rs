#![forbid(unsafe_code)]
//! Integration tests verifying Wave 6B live-client fixes: auto-QR + honest `ConnectionPhase`,
//! Telegram `DialogFilterFlags` folder filtering & unread totals, colored folder tags,
//! bounded async avatar/media prefetch, single-line previews, and Russian locale detection.

mod wave6_infra;

use std::sync::Arc;
use std::time::Duration;

use luxurygram_domain::{AuthState, ConnectionPhase, CoreCommand, TopicId, UiSnapshot};

use self::wave6_infra::{peer, start_wave6_live_engine};

fn wait_until(
    engine: &luxurygram_core::CoreEngine,
    pred: impl Fn(&UiSnapshot) -> bool,
) -> Arc<UiSnapshot> {
    let handles = engine.handles();
    let mut snap = engine.load_snapshot();
    if pred(&snap) {
        return snap;
    }
    for _ in 0..80 {
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(60));
        snap = engine.load_snapshot();
        if pred(&snap) {
            return snap;
        }
    }
    snap
}

#[test]
fn auto_qr_login_honest_connection_folder_matching_and_async_prefetch() {
    let (engine, state) = start_wave6_live_engine();

    let snap = wait_until(&engine, |s| {
        matches!(s.auth, AuthState::Authorized { .. })
            && !s.dialogs.is_empty()
            && matches!(s.connection, ConnectionPhase::Connected { rtt_ms, .. } if rtt_ms >= 27)
            && s.dialogs.iter().all(|d| d.avatar_bytes.is_some())
    });

    assert!(
        matches!(snap.auth, AuthState::Authorized { .. }),
        "auto-QR + 2s poller completed login cleanly"
    );
    assert!(
        matches!(snap.connection, ConnectionPhase::Connected { rtt_ms, .. } if rtt_ms >= 27),
        "ConnectionPhase uses measured DC RTT instead of fake 42ms: {:?}",
        snap.connection
    );
    assert_eq!(
        snap.control_center.settings.locale_code, "ru",
        "Russian Cyrillic dialogs auto-select ru locale when unconfigured"
    );

    assert_eq!(
        snap.dialogs.len(),
        2,
        "All Chats folder excludes archived dialog"
    );
    let ivan = snap
        .dialogs
        .iter()
        .find(|d| d.peer == peer(101))
        .expect("Ivan dialog visible");
    assert_eq!(
        ivan.preview, "Привет! Вторая строка третья",
        "dialog preview sanitized to single line"
    );
    assert_eq!(ivan.status_label, "в сети", "real status_label propagated");
    assert_eq!(
        ivan.folder_tags.as_slice(),
        &[(compact_str::CompactString::const_new("Личные"), Some(3))],
        "dialog carries matching colored custom folder tag"
    );

    let all_folder = snap.folders.iter().find(|f| f.id == 0).expect("All Chats");
    assert_eq!(
        all_folder.unread_count, 7,
        "All Chats sums non-archived unread"
    );
    assert!(all_folder.has_unmuted_unread, "unmuted unread flagged");

    let personal = snap.folders.iter().find(|f| f.id == 10).expect("Личные");
    assert_eq!(
        personal.unread_count, 2,
        "Личные excludes muted (5) and archived (9)"
    );
    assert!(personal.has_unmuted_unread, "Личные unmuted unread flagged");

    engine
        .try_send(CoreCommand::SelectFolder { folder_id: 10 })
        .expect("select custom folder");
    let folder_snap = wait_until(&engine, |s| {
        s.active_folder_id == 10 && s.dialogs.len() == 1
    });
    assert_eq!(
        folder_snap.dialogs[0].peer,
        peer(101),
        "custom folder shows matching contact only"
    );

    engine
        .try_send(CoreCommand::SelectChat {
            peer: peer(101),
            topic: TopicId::NONE,
        })
        .expect("select chat");
    let chat_snap = wait_until(&engine, |s| {
        s.messages.len() == 2
            && s.messages[0].media_bytes.is_some()
            && s.messages[0].avatar_bytes.is_some()
    });
    assert!(
        chat_snap.messages[0].media_bytes.is_some(),
        "inline photo prefetched into MessageRowSnapshot.media_bytes"
    );
    assert!(
        chat_snap.messages[0].avatar_bytes.is_some(),
        "sender avatar populated into MessageRowSnapshot.avatar_bytes"
    );
    assert!(
        chat_snap.messages[1].media_bytes.is_none(),
        "Document attachment is not aggressively auto-prefetched"
    );

    let calls = state.calls.lock().clone();
    assert!(
        calls.iter().any(|c| c == "export_qr_login") && calls.iter().any(|c| c == "poll_qr_login"),
        "startup auto-QR + poll ran: {calls:?}"
    );
    assert!(
        calls.iter().any(|c| c == "download_media_file:11")
            && !calls.iter().any(|c| c == "download_media_file:12"),
        "only Photo downloaded inline, Document skipped: {calls:?}"
    );

    engine.shutdown();
}
