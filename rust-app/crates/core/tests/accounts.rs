#![forbid(unsafe_code)]
//! Integration tests for `MultiAccountManager` (`100`/`200` cap, unread totals, power-off
//! action queue) and `LocalPasscodeManager` (`zxcvbn-translit`, `1500ms` cooldown, draft).

use compact_str::CompactString;
use luxurygram_core::{
    CoreError, CounterVisibility, LocalPasscodeManager, MAX_QUEUED_POWEROFF_ACTIONS,
    MultiAccountManager, PausedRecordingDraft, QueuedAccountAction, UnlockOutcome,
    WRONG_PASSCODE_COOLDOWN_NS, evaluate_passcode_strength,
};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, DcId, DomainError, MAX_PREMIUM_ACCOUNTS,
    MAX_STANDARD_ACCOUNTS, PeerId, SessionKeyId, ToggleState, TopicId,
};

fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).unwrap_or_else(|e| panic!("valid account id {raw}: {e}"))
}

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).unwrap_or_else(|e| panic!("valid peer id {raw}: {e}"))
}

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn sample_account(raw_id: i64, premium: ToggleState, unread_count: u32) -> AccountProfile {
    AccountProfile {
        id: acc(raw_id),
        session_key: SessionKeyId::default_profile(),
        display_name: CompactString::from(format!("User {raw_id}")),
        username: None,
        phone_masked: CompactString::from("+1 *** **00"),
        is_premium: premium.is_enabled(),
        home_dc: DcId::DC1,
        unread_count,
        network_power: AccountNetworkPower::Online,
    }
}

#[test]
fn multi_account_100_to_200_cap_and_network_poweroff_queue() {
    let mut mgr = MultiAccountManager::new();
    for ix in 1_i64..=i64::try_from(MAX_STANDARD_ACCOUNTS).unwrap_or(100) {
        unwrap_ok(
            mgr.upsert_account(sample_account(ix, ToggleState::Disabled, 2)),
            "insert standard account",
        );
    }
    assert_eq!(
        mgr.total_unread(CounterVisibility::Visible),
        200,
        "visible unread sum"
    );
    assert_eq!(
        mgr.total_unread(CounterVisibility::Hidden),
        0,
        "hidden unread sum"
    );

    let std_overflow = mgr.upsert_account(sample_account(9_001, ToggleState::Disabled, 0));
    assert!(
        matches!(
            std_overflow,
            Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                max: 100
            }))
        ),
        "101st standard account must fail at 100 ceiling"
    );

    for ix in 10_001_i64..=10_100_i64 {
        unwrap_ok(
            mgr.upsert_account(sample_account(ix, ToggleState::Enabled, 1)),
            "insert premium account",
        );
    }
    assert_eq!(
        mgr.effective_account_cap(),
        MAX_PREMIUM_ACCOUNTS,
        "premium raises cap to 200"
    );
    let prem_overflow = mgr.upsert_account(sample_account(99_001, ToggleState::Enabled, 0));
    assert!(
        matches!(
            prem_overflow,
            Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                max: 200
            }))
        ),
        "201st account must hit MAX_PREMIUM_ACCOUNTS = 200"
    );

    let target = acc(1);
    unwrap_ok(mgr.select_account(target), "select registered account");
    unwrap_ok(
        mgr.set_network_power(target, AccountNetworkPower::PoweredOff),
        "power off",
    );
    assert_ne!(
        mgr.borrowing_account_for_proxy_check(),
        Some(target),
        "powered-off excluded"
    );

    let queued = unwrap_ok(
        mgr.queue_if_powered_off(
            target,
            QueuedAccountAction::SendText {
                peer: peer(555),
                topic: TopicId::NONE,
                text: "queued while off".to_owned(),
            },
        ),
        "enqueue while powered off",
    );
    assert!(queued, "powered-off account must enqueue actions");
    assert_eq!(
        MAX_QUEUED_POWEROFF_ACTIONS, 256,
        "offline queue cap matches 256"
    );

    let drained = unwrap_ok(
        mgr.set_network_power(target, AccountNetworkPower::Online),
        "resume online power",
    );
    assert_eq!(drained.len(), 1, "resuming power drains queued actions");
}

#[test]
fn local_passcode_zxcvbn_cooldown_and_paused_recording() {
    let weak = evaluate_passcode_strength("йцукен1234");
    assert!(
        weak.dictionary_matched && weak.score <= 1 && weak.transliterated.is_some(),
        "Cyrillic keyboard sequence must trigger transliterated weak penalty"
    );
    let strong = evaluate_passcode_strength("Krakatoa!Orbit#942");
    assert!(
        strong.score >= 3 && !strong.dictionary_matched,
        "strong passcode score >= 3"
    );

    let mut pass = LocalPasscodeManager::new();
    unwrap_ok(pass.set_passcode("Krakatoa#99"), "set Argon2id passcode");
    let draft = PausedRecordingDraft {
        peer: peer(4242),
        topic: TopicId::NONE,
        duration_ms: 8_450,
        is_video_note: true,
    };
    pass.lock(Some(draft.clone()));
    assert!(pass.is_locked(), "manager must enter locked state");

    let t0 = 1_000_000_000_u64;
    assert!(
        matches!(
            pass.verify_unlock("wrong-pass", t0),
            UnlockOutcome::WrongPasscode { cooldown_ms: 1500 }
        ),
        "wrong passcode must start 1500 ms cooldown"
    );
    assert!(
        matches!(
            pass.verify_unlock("Krakatoa#99", t0 + 500_000_000),
            UnlockOutcome::CooldownActive { .. }
        ),
        "right passcode must stay blocked during cooldown"
    );
    assert_eq!(
        pass.verify_unlock("Krakatoa#99", t0 + WRONG_PASSCODE_COOLDOWN_NS + 1),
        UnlockOutcome::Unlocked,
        "right passcode after cooldown must unlock"
    );
    assert_eq!(
        pass.take_paused_recording(),
        Some(draft),
        "paused recording must persist"
    );
}
