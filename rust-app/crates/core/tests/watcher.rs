#![forbid(unsafe_code)]
//! Integration tests for `AntiRecallAndWatcher`, view-once TTL clearing, Shared Media exclusion,
//! forum topic legacy fallback, `PresenceTracker` sleep/disconnect/stale guards, and 200-cap logs.

use std::sync::Arc;
use std::thread;

use compact_str::CompactString;
use luxurygram_core::{
    AntiRecallAndWatcher, BotPeerKind, MAX_WATCHED_FILE_BYTES, MAX_WATCHER_RECORDS_PER_PEER,
    PasscodeLockState, PresenceTracker, SLEEP_GAP_THRESHOLD_SECS, SavabilityContext,
    ServerUserStatus, SnapshotPublisher, TrackingPermission, WatchedDialogState,
    create_engine_buses, is_message_savable, is_shared_media_visible,
};
use luxurygram_domain::{
    AccountId, ArchiveTopicScope, CoreEvent, FullMsgId, MessageRecord, MsgFlags, MsgId, PeerId,
    SpyToggles, TopicId, UiSnapshot, WatcherEventKind,
};
use smallvec::SmallVec;

fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).unwrap_or_else(|e| panic!("valid account id {raw}: {e}"))
}

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).unwrap_or_else(|e| panic!("valid peer id {raw}: {e}"))
}

fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).unwrap_or_else(|e| panic!("valid msg id {raw}: {e}"))
}

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn sample_msg(chat: i64, id: i64, topic: TopicId, flags: MsgFlags, text: &str) -> MessageRecord {
    MessageRecord {
        id: FullMsgId::new(peer(chat), msg(id)),
        topic,
        sender: peer(901),
        sender_name: CompactString::from("Bob"),
        reply_to: None,
        date_unix: 1_765_000_000 + id,
        edit_date_unix: None,
        flags,
        text: CompactString::from(text),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: None,
    }
}

#[test]
fn anti_recall_savability_view_once_ttl_clear_and_shared_media() {
    let base_ctx = SavabilityContext {
        lock_state: PasscodeLockState::Locked,
        spy: SpyToggles::SAVE_DELETED_MESSAGES,
        watched: WatchedDialogState::NotWatched,
        bot_kind: BotPeerKind::HumanOrGroup,
        original_text: "hello",
        notification_text: "",
    };
    assert!(
        !is_message_savable(base_ctx),
        "locked without opt-in rejects saving"
    );
    assert!(
        is_message_savable(SavabilityContext {
            spy: SpyToggles::SAVE_DELETED_MESSAGES | SpyToggles::SAVE_DELETED_EVEN_WHEN_LOCKED,
            ..base_ctx
        }),
        "SAVE_DELETED_EVEN_WHEN_LOCKED permits saving while locked"
    );
    assert!(
        !is_message_savable(SavabilityContext {
            lock_state: PasscodeLockState::Unlocked,
            original_text: "",
            notification_text: "",
            ..base_ctx
        }),
        "empty original and notification text rejected"
    );
    assert!(
        is_message_savable(SavabilityContext {
            lock_state: PasscodeLockState::Unlocked,
            spy: SpyToggles::empty(),
            watched: WatchedDialogState::Watched,
            ..base_ctx
        }),
        "WatchedDialogState::Watched overrides disabled global switches"
    );
    assert!(
        !is_message_savable(SavabilityContext {
            lock_state: PasscodeLockState::Unlocked,
            bot_kind: BotPeerKind::Bot,
            ..base_ctx
        }),
        "bot dialogs obey SAVE_FOR_BOTS toggle"
    );

    let mut watcher = AntiRecallAndWatcher::new();
    let ttl_msg = sample_msg(
        555,
        12,
        TopicId::NONE,
        MsgFlags::VIEW_ONCE | MsgFlags::HAS_MEDIA,
        "self-destruct photo",
    );
    let retained = watcher
        .retain_deleted(
            acc(1),
            ttl_msg,
            SavabilityContext {
                lock_state: PasscodeLockState::Unlocked,
                ..base_ctx
            },
            Some(1_765_000_050),
        )
        .unwrap_or_else(|| panic!("view-once message retained"));
    assert!(
        retained.ttl_cleared
            && retained.ttl_destroy_at.is_none()
            && retained.record.flags.contains(MsgFlags::DELETED),
        "Anti-Recall clears local ttl_destroy_at and sets DELETED"
    );
    assert!(
        !is_shared_media_visible(retained.record.flags),
        "DELETED excluded from Shared Media"
    );
    assert!(
        is_shared_media_visible(MsgFlags::HAS_MEDIA),
        "active media visible in Shared Media"
    );
}

#[test]
fn forum_topic_legacy_fallback_query_and_clear() {
    let mut watcher = AntiRecallAndWatcher::new();
    let a = acc(1);
    let forum = peer(-1_001_555_000_111);
    let ctx = SavabilityContext {
        lock_state: PasscodeLockState::Unlocked,
        spy: SpyToggles::SAVE_DELETED_MESSAGES,
        watched: WatchedDialogState::NotWatched,
        bot_kind: BotPeerKind::HumanOrGroup,
        original_text: "saved",
        notification_text: "",
    };

    let topic42 = TopicId::try_new(42).unwrap_or(TopicId::GENERAL);
    let topic99 = TopicId::try_new(99).unwrap_or(TopicId::GENERAL);
    watcher.retain_deleted(
        a,
        sample_msg(forum.get(), 1, TopicId::NONE, MsgFlags::empty(), "legacy"),
        ctx,
        None,
    );
    watcher.retain_deleted(
        a,
        sample_msg(forum.get(), 2, topic42, MsgFlags::empty(), "t42"),
        ctx,
        None,
    );
    watcher.retain_deleted(
        a,
        sample_msg(forum.get(), 3, topic99, MsgFlags::empty(), "t99"),
        ctx,
        None,
    );

    let scoped = watcher.query_deleted(
        a,
        forum,
        ArchiveTopicScope::TopicWithLegacyFallback(topic42),
    );
    assert_eq!(
        scoped.len(),
        2,
        "topic 42 query includes topic 42 + legacy topic 0 rows"
    );

    watcher.clear_deleted_topic(a, forum, topic42);
    let after = watcher.query_deleted(a, forum, ArchiveTopicScope::AllTopics);
    assert_eq!(
        after.len(),
        2,
        "clear_deleted_topic keeps legacy 0 and topic 99 intact"
    );
}

#[test]
fn watcher_presence_continuity_sleep_gap_stale_and_200_cap() {
    let mut tracker = PresenceTracker::new();
    let online = tracker.observe(
        ServerUserStatus::Online { expires_unix: 1000 },
        TrackingPermission::Allowed,
        900,
    );
    assert!(
        matches!(
            online,
            Some(luxurygram_core::watcher::PresenceTransition::CameOnline { at_unix: 900 })
        ),
        "Online transition opens session"
    );
    let stale = tracker.observe(
        ServerUserStatus::Offline {
            was_online_unix: 850,
        },
        TrackingPermission::Allowed,
        910,
    );
    assert!(
        stale.is_none(),
        "stale was_online < start_unix must be ignored"
    );

    let mut watcher = AntiRecallAndWatcher::new();
    let a = acc(1);
    let bob = peer(333);
    let open = watcher
        .observe_server_presence(
            a,
            bob,
            ServerUserStatus::Online {
                expires_unix: 1_200,
            },
            TrackingPermission::Allowed,
            1_000,
        )
        .unwrap_or_else(|| panic!("initial session"));
    assert!(open.end_unix.is_none(), "open session has no end timestamp");

    let jumped = watcher.check_clock_continuity(1_000 + SLEEP_GAP_THRESHOLD_SECS + 5);
    assert!(jumped, "clock jump > 60s breaks continuity");

    let next = watcher
        .observe_server_presence(
            a,
            bob,
            ServerUserStatus::Online {
                expires_unix: 1_500,
            },
            TrackingPermission::Allowed,
            1_000 + SLEEP_GAP_THRESHOLD_SECS + 6,
        )
        .unwrap_or_else(|| panic!("post-sleep session"));
    let sessions = watcher.online_sessions(a, bob);
    assert_eq!(
        sessions.len(),
        2,
        "sleep creates distinct session without bridging"
    );
    assert!(
        sessions[1].end_unix.is_none() && !sessions[1].end_known,
        "severed session clears end_known"
    );
    assert_ne!(
        next.sequence_id, sessions[1].sequence_id,
        "sequence IDs strictly distinct"
    );

    for i in 0_i64..220_i64 {
        watcher.record_watch_event(
            a,
            bob,
            WatcherEventKind::NameChanged,
            2_000 + i,
            CompactString::from("old"),
            CompactString::from(format!("new-{i}")),
        );
    }
    assert_eq!(
        watcher.watch_events(a, bob).len(),
        MAX_WATCHER_RECORDS_PER_PEER,
        "200-cap enforced"
    );

    unwrap_ok(
        watcher.set_watched_dialog(a, bob, WatchedDialogState::Watched),
        "watch bob",
    );
    assert!(
        !watcher.admit_watched_media(a, bob, MAX_WATCHED_FILE_BYTES + 1),
        "64 MiB cap enforced"
    );
    assert!(
        watcher.admit_watched_media(a, bob, 1024),
        "small Watched Media admitted"
    );
}

#[test]
fn arcswap_multi_reader_snapshot_coherence() {
    let (_cmd_tx, _cmd_rx, evt_tx, evt_rx) = create_engine_buses();
    let publisher = Arc::new(SnapshotPublisher::new(UiSnapshot::default(), evt_tx));
    let snapshot_arc = publisher.snapshot_arc();

    let readers: Vec<_> = (0..4)
        .map(|_| {
            let arc = Arc::clone(&snapshot_arc);
            thread::spawn(move || {
                let mut prev = 0_u64;
                for _ in 0..400 {
                    let snap = arc.load_full();
                    assert!(snap.generation >= prev, "generations monotonic");
                    let gen_i32 = i32::try_from(snap.generation).unwrap_or(0);
                    assert_eq!(snap.active_folder_id, gen_i32, "snapshot fields coherent");
                    prev = snap.generation;
                    thread::yield_now();
                }
            })
        })
        .collect();

    for step in 1_u64..=120_u64 {
        let next = UiSnapshot {
            active_folder_id: i32::try_from(step).unwrap_or(0),
            ..UiSnapshot::default()
        };
        publisher.publish(next);
    }
    for handle in readers {
        if let Err(err) = handle.join() {
            panic!("reader thread panicked: {err:?}");
        }
    }
    assert!(
        matches!(evt_rx.try_recv(), Ok(CoreEvent::SnapshotReady { .. })),
        "SnapshotReady emitted"
    );
}
