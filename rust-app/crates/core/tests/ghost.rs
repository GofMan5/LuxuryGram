#![forbid(unsafe_code)]
//! Integration and property tests for Ghost Mode scheduling, Shift-locks, story restore,
//! silence mandates, and `LuxuryWorker` idle-stopping offline packet dispatch.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use luxurygram_core::{
    ChatSilenceMandate, CoreError, GHOST_BASE_SCHEDULE_DELAY_SECS, GhostEngine, GhostScheduleInput,
    GhostScheduleKind, GhostScopeMode, LuxuryWorker, OfflineStatusSender, ProxyPresence,
};
use luxurygram_domain::{
    AccountId, BoxFuture, DomainError, GhostConfig, GhostFlags, GhostProfile, GhostReadBehavior,
    GhostSendWithoutSound, MAX_GHOST_ACCOUNT_PROFILES, SendSoundOverride, ToggleState,
};
use proptest::{prop_assert, prop_assert_eq, proptest};

fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).unwrap_or_else(|e| panic!("valid account id {raw}: {e}"))
}

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn full_scheduled_ghost_engine(account: AccountId) -> GhostEngine {
    let mut engine = GhostEngine::new(GhostConfig::default());
    engine.set_use_global_profile(GhostScopeMode::PerAccount);
    let profile = GhostProfile {
        flags: GhostFlags::PACKET_MASK,
        send_without_sound: GhostSendWithoutSound::InGhostMode,
        read_behavior: GhostReadBehavior::UseScheduledMessages,
        suggest_before_story: false,
    };
    unwrap_ok(engine.set_profile(Some(account), profile), "set profile");
    engine
}

#[test]
fn ghost_exclusions_never_schedule() {
    let a = acc(1001);
    let engine = full_scheduled_ghost_engine(a);
    let now = 1_765_000_000_i64;

    let excluded_kinds = [
        GhostScheduleKind::QuickReply,
        GhostScheduleKind::WelcomeTemplate,
        GhostScheduleKind::TtlViewOnce,
        GhostScheduleKind::TonDice,
        GhostScheduleKind::EphemeralBotCommand,
    ];
    for kind in excluded_kinds {
        let scheduled = engine.apply_ghost_scheduling(
            a,
            GhostScheduleInput {
                kind,
                existing_schedule_date: None,
                total_file_bytes: 0,
                proxy: ProxyPresence::Direct,
            },
            now,
        );
        assert!(
            scheduled.is_none(),
            "excluded kind {kind:?} must not schedule"
        );
    }

    let already = engine.apply_ghost_scheduling(
        a,
        GhostScheduleInput {
            kind: GhostScheduleKind::Regular,
            existing_schedule_date: Some(now + 600),
            total_file_bytes: 0,
            proxy: ProxyPresence::Direct,
        },
        now,
    );
    assert!(
        already.is_none(),
        "existing_schedule_date must preserve caller timestamp"
    );

    let mut non_schedule = GhostEngine::new(GhostConfig::default());
    non_schedule.set_use_global_profile(GhostScopeMode::PerAccount);
    let keep_profile = GhostProfile {
        flags: GhostFlags::PACKET_MASK,
        send_without_sound: GhostSendWithoutSound::Never,
        read_behavior: GhostReadBehavior::KeepUnread,
        suggest_before_story: false,
    };
    unwrap_ok(
        non_schedule.set_profile(Some(a), keep_profile),
        "set KeepUnread",
    );
    let skipped = non_schedule.apply_ghost_scheduling(
        a,
        GhostScheduleInput {
            kind: GhostScheduleKind::Regular,
            existing_schedule_date: None,
            total_file_bytes: 0,
            proxy: ProxyPresence::Direct,
        },
        now,
    );
    assert!(skipped.is_none(), "KeepUnread must not auto-schedule");
}

proptest! {
    #[test]
    fn ghost_scheduling_math_is_monotonic_and_honors_proxy_and_file_overhead(
        now_unix in 1_700_000_000_i64..2_000_000_000_i64,
        small_bytes in 0_u64..5_000_000_u64,
        extra_bytes in 0_u64..150_000_000_u64,
        proxied_bit in 0_u8..=1_u8,
    ) {
        let a = acc(42);
        let engine = full_scheduled_ghost_engine(a);
        let proxy = if proxied_bit == 1 { ProxyPresence::Proxied } else { ProxyPresence::Direct };

        let text_in = GhostScheduleInput {
            kind: GhostScheduleKind::Regular,
            existing_schedule_date: None,
            total_file_bytes: 0,
            proxy,
        };
        let text_ts = engine
            .apply_ghost_scheduling(a, text_in, now_unix)
            .unwrap_or_else(|| panic!("active ghost text schedule must return timestamp"));
        let expected_delay = if proxy == ProxyPresence::Proxied {
            (GHOST_BASE_SCHEDULE_DELAY_SECS * 6 + 4) / 5
        } else {
            GHOST_BASE_SCHEDULE_DELAY_SECS
        };
        prop_assert_eq!(text_ts - now_unix, expected_delay, "text delay mismatch");

        let large_bytes = small_bytes.saturating_add(extra_bytes).max(1);
        let small_nz = small_bytes.max(1);
        let ts_small = engine
            .apply_ghost_scheduling(a, GhostScheduleInput { total_file_bytes: small_nz, ..text_in }, now_unix)
            .unwrap_or_else(|| panic!("small file must schedule"));
        let ts_large = engine
            .apply_ghost_scheduling(a, GhostScheduleInput { total_file_bytes: large_bytes, ..text_in }, now_unix)
            .unwrap_or_else(|| panic!("large file must schedule"));
        prop_assert!(ts_small - now_unix >= 19, "file must add >=6s+1s over +12s");
        prop_assert!(ts_large >= ts_small, "delay must increase monotonically");
    }
}

#[test]
fn ghost_shift_locks_and_64_profile_cap() {
    let mut engine = GhostEngine::new(GhostConfig::default());
    engine.set_use_global_profile(GhostScopeMode::PerAccount);

    let locked = acc(77);
    let initial_flags = GhostFlags::LOCK_READ_MESSAGES
        | GhostFlags::SUPPRESS_READ_MESSAGES
        | GhostFlags::LOCK_ONLINE_PACKETS;
    unwrap_ok(
        engine.set_flags(Some(locked), initial_flags),
        "set shift locks",
    );

    unwrap_ok(
        engine.set_master_ghost(Some(locked), ToggleState::Enabled),
        "master on",
    );
    let after_on = engine.effective_profile(Some(locked)).flags;
    assert!(
        after_on.contains(GhostFlags::SUPPRESS_READ_STORIES)
            && !after_on.contains(GhostFlags::SUPPRESS_ONLINE_PACKETS),
        "master enable must activate unlocked bits and respect locked-off bits"
    );

    unwrap_ok(
        engine.set_master_ghost(Some(locked), ToggleState::Disabled),
        "master off",
    );
    let after_off = engine.effective_profile(Some(locked)).flags;
    assert!(
        after_off.contains(GhostFlags::SUPPRESS_READ_MESSAGES)
            && !after_off.contains(GhostFlags::SUPPRESS_READ_STORIES),
        "master disable must keep Shift-locked READ_MESSAGES on"
    );

    engine.force_cli_ghost(ToggleState::Enabled);
    assert!(
        GhostEngine::is_ghost_active(engine.effective_profile(Some(locked)).flags),
        "-ghost CLI flag must force all 5 packet bits active"
    );
    engine.force_cli_ghost(ToggleState::Disabled);

    for slot in 1_i64..i64::try_from(MAX_GHOST_ACCOUNT_PROFILES).unwrap_or(64) {
        unwrap_ok(
            engine.set_profile(Some(acc(10_000 + slot)), GhostProfile::default()),
            "add slot",
        );
    }
    let overflow = engine.set_profile(Some(acc(99_999)), GhostProfile::default());
    assert!(
        matches!(
            overflow,
            Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                max: 64
            }))
        ),
        "65th per-account profile must hit 64 cap"
    );
}

#[test]
fn ghost_story_restore_and_silence_mandates() {
    let mut engine = GhostEngine::new(GhostConfig::default());
    engine.set_use_global_profile(GhostScopeMode::PerAccount);
    let a = acc(501);
    let prior = GhostFlags::SUPPRESS_ONLINE_PACKETS | GhostFlags::LOCK_ONLINE_PACKETS;
    unwrap_ok(engine.set_flags(Some(a), prior), "seed pre-story flags");

    let snap = unwrap_ok(engine.enter_story_ghost(a), "enter story ghost");
    assert_eq!(
        snap.prior_flags, prior,
        "snapshot must capture exact pre-story flags"
    );
    assert!(
        engine.suppress_read_stories(a),
        "story ghost must suppress story reads"
    );

    let mut mid = engine.effective_profile(Some(a)).flags;
    mid.remove(GhostFlags::SUPPRESS_UPLOAD_PROGRESS);
    unwrap_ok(engine.set_flags(Some(a), mid), "mid-story edit");

    let restored = engine
        .exit_story_ghost()
        .unwrap_or_else(|| panic!("exit must restore"));
    assert!(
        restored.contains(GhostFlags::SUPPRESS_ONLINE_PACKETS)
            && !restored.contains(GhostFlags::SUPPRESS_READ_STORIES)
            && !restored.contains(GhostFlags::SUPPRESS_UPLOAD_PROGRESS),
        "exit_story_ghost must restore untouched bits while preserving manual edits and locks"
    );
    assert!(
        engine.should_send_without_sound(
            a,
            SendSoundOverride::ForceWithSound,
            ChatSilenceMandate::MandatesSilence,
        ),
        "silence mandate must override ForceWithSound"
    );
    assert!(
        !GhostEngine::can_offer_send_with_sound(ChatSilenceMandate::MandatesSilence),
        "SendWithSound UI option must be hidden on silence-mandated chats"
    );
}

struct CountingOfflineSender {
    count: AtomicUsize,
}

impl OfflineStatusSender for CountingOfflineSender {
    fn send_offline_packet(&self, _account: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        self.count.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
}

#[test]
fn luxury_worker_sleeps_when_idle_and_disarms_after_dispatch() {
    let rt = unwrap_ok(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build(),
        "rt",
    );
    rt.block_on(async {
        let worker = Arc::new(LuxuryWorker::new());
        let sender = Arc::new(CountingOfflineSender {
            count: AtomicUsize::new(0),
        });
        assert!(!worker.is_timer_armed(), "fresh worker starts idle");

        let worker_task = Arc::clone(&worker);
        let sender_dyn: Arc<dyn OfflineStatusSender> = Arc::<CountingOfflineSender>::clone(&sender);
        let join = tokio::spawn(async move {
            worker_task
                .run_loop(Duration::from_millis(15), |_| true, sender_dyn)
                .await;
        });

        worker.mark_as_online(acc(808));
        assert!(worker.is_timer_armed(), "mark_as_online must arm timer");

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(
            sender.count.load(Ordering::SeqCst),
            1,
            "must send offline packet once"
        );
        assert!(
            !worker.is_timer_armed(),
            "timer must disarm once owed accounts drain"
        );

        worker.stop();
        unwrap_ok(join.await, "worker exits on stop");
    });
}
