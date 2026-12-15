#![forbid(unsafe_code)]
//! Integration and property tests for `FilterEngine`, `25ms` budget cache, Rayon parallel
//! batching, exemptions, script-safe `filter_zalgo`, `ShadowBanSet`, and JSON v2 backups.

use std::collections::HashMap;
use std::time::Duration;

use luxurygram_core::{
    CoreError, FilterEngine, FilterMessageInput, MAX_SHADOW_BAN_IDS, ShadowBanSet,
    TelegramBlockedStatus, export_filters_json_v2, filter_zalgo, import_filters_json_v2,
};
use luxurygram_domain::{
    AccountId, DomainError, FullMsgId, MsgFlags, MsgId, PeerId, RegexFilterSpec, ToggleState,
};
use proptest::{prop_assert, proptest};

fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).unwrap_or_else(|e| panic!("valid account id {raw}: {e}"))
}

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).unwrap_or_else(|e| panic!("valid peer id {raw}: {e}"))
}

fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).unwrap_or_else(|e| panic!("valid msg id {raw}: {e}"))
}

fn full_id(p: i64, m: i64) -> FullMsgId {
    FullMsgId::new(peer(p), msg(m))
}

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn make_rule(id: u64, pattern: &str, scope: Option<PeerId>) -> RegexFilterSpec {
    RegexFilterSpec {
        id,
        dialog_scope: scope,
        pattern: pattern.to_owned(),
        case_insensitive: true,
        reversed: false,
        enabled: true,
        excluded_dialogs: Vec::new(),
    }
}

#[test]
fn filter_engine_dfa_lookaround_exemptions_and_rayon_batch() {
    let mut engine = FilterEngine::new();
    engine.configure_switches(
        ToggleState::Enabled,
        ToggleState::Enabled,
        ToggleState::Enabled,
        ToggleState::Enabled,
    );

    let mut dfa_rule = make_rule(1, r"\bcrypto\s+giveaway\b", None);
    let vip_dialog = peer(-1_001_000_000_002);
    dfa_rule.excluded_dialogs.push(vip_dialog);
    let lookaround_rule = make_rule(2, r"^(?!trusted:).*phishing", None);

    let initial_epoch = engine.epoch();
    engine.reload_rules(vec![dfa_rule, lookaround_rule]);
    assert!(
        engine.epoch().get() > initial_epoch.get(),
        "reload advances epoch"
    );

    let account = acc(1);
    let chat = peer(-1_001_000_000_001);
    let spam_in = FilterMessageInput {
        account,
        msg_id: FullMsgId::new(chat, msg(10)),
        dialog_peer: chat,
        sender: peer(501),
        sender_blocked: TelegramBlockedStatus::NotBlocked,
        forwarded_from: None,
        forwarded_blocked: TelegramBlockedStatus::NotBlocked,
        flags: MsgFlags::empty(),
        text: "Urgent crypto giveaway click now",
    };
    let batch = [
        spam_in.clone(),
        FilterMessageInput {
            msg_id: FullMsgId::new(chat, msg(11)),
            text: "alert phishing link",
            ..spam_in.clone()
        },
        FilterMessageInput {
            msg_id: FullMsgId::new(chat, msg(12)),
            text: "trusted: alert phishing",
            ..spam_in.clone()
        },
        FilterMessageInput {
            msg_id: FullMsgId::new(chat, msg(13)),
            flags: MsgFlags::OUTGOING,
            ..spam_in.clone()
        },
        FilterMessageInput {
            msg_id: FullMsgId::new(vip_dialog, msg(14)),
            dialog_peer: vip_dialog,
            ..spam_in.clone()
        },
        FilterMessageInput {
            msg_id: FullMsgId::new(peer(502), msg(15)),
            dialog_peer: peer(502),
            sender: peer(502),
            sender_blocked: TelegramBlockedStatus::Blocked,
            text: "normal greeting",
            ..spam_in.clone()
        },
        FilterMessageInput {
            msg_id: FullMsgId::new(chat, msg(16)),
            dialog_peer: chat,
            sender: peer(502),
            sender_blocked: TelegramBlockedStatus::Blocked,
            text: "blocked user in group",
            ..spam_in.clone()
        },
        FilterMessageInput {
            msg_id: FullMsgId::new(chat, msg(17)),
            dialog_peer: chat,
            sender: peer(503),
            sender_blocked: TelegramBlockedStatus::NotBlocked,
            forwarded_from: Some(peer(502)),
            forwarded_blocked: TelegramBlockedStatus::Blocked,
            text: "forwarded from blocked",
            ..spam_in
        },
    ];

    let pool = unwrap_ok(
        rayon::ThreadPoolBuilder::new().num_threads(2).build(),
        "rayon pool",
    );
    let verdicts = engine.evaluate_batch(&pool, &batch);
    assert_eq!(verdicts.len(), 8, "batch count matches inputs");
    assert!(verdicts[0].hidden, "DFA hides crypto giveaway");
    assert!(verdicts[1].hidden, "lookaround hides phishing");
    assert!(!verdicts[2].hidden, "negative lookaround exempts trusted");
    assert!(!verdicts[3].hidden, "OUTGOING is exempt");
    assert!(!verdicts[4].hidden, "excluded dialog is exempt");
    assert!(!verdicts[5].hidden, "1-on-1 blocked DM remains exempt");
    assert!(verdicts[6].hidden, "blocked peer hidden in group chats");
    assert!(
        verdicts[7].hidden,
        "forwarded message from blocked peer hidden"
    );
}

#[test]
fn filter_engine_25ms_budget_caches_unfiltered_until_epoch_change() {
    let mut engine = FilterEngine::new();
    engine.configure_switches(
        ToggleState::Enabled,
        ToggleState::Enabled,
        ToggleState::Disabled,
        ToggleState::Disabled,
    );
    engine.set_eval_budget(Duration::ZERO);
    engine.reload_rules(vec![make_rule(11, r"blocked", None)]);

    let input = FilterMessageInput {
        account: acc(2),
        msg_id: full_id(-1_000_000_000_123, 7),
        dialog_peer: peer(-1_000_000_000_123),
        sender: peer(99),
        sender_blocked: TelegramBlockedStatus::NotBlocked,
        forwarded_from: None,
        forwarded_blocked: TelegramBlockedStatus::NotBlocked,
        flags: MsgFlags::empty(),
        text: "this contains blocked text",
    };

    let timed_out = engine.evaluate_message(&input);
    assert!(
        !timed_out.hidden && timed_out.timed_out,
        "timeout fails open"
    );

    engine.set_eval_budget(Duration::from_millis(25));
    let cached = engine.evaluate_message(&input);
    assert!(
        !cached.hidden && cached.timed_out,
        "memoized timeout stays cached"
    );

    engine.reload_rules(vec![make_rule(11, r"blocked", None)]);
    let re_evaluated = engine.evaluate_message(&input);
    assert!(
        re_evaluated.hidden && !re_evaluated.timed_out,
        "new epoch clears memoized miss"
    );
}

proptest! {
    #[test]
    fn filter_zalgo_preserves_complex_scripts_while_stripping_bidi_and_zalgo_abuse(
        noise_count in 4_usize..18_usize,
    ) {
        let burmese = "\u{1000}\u{103E}\u{1031}\u{102C}\u{103A}\u{1038}";
        let tibetan = "\u{0F66}\u{0F92}\u{0FB2}\u{0F74}\u{0F56}";
        let hebrew = "\u{05E9}\u{05C1}\u{05B8}\u{05DC}\u{05D5}\u{05B9}\u{05DD}";
        let devanagari = "\u{0915}\u{094D}\u{0937}\u{093F}\u{0924}\u{093F}";

        let mut zalgo = String::from("Z");
        for _ in 0..noise_count {
            zalgo.push('\u{0308}');
        }
        let sample = format!("{burmese} {tibetan} {hebrew} {devanagari} {zalgo}\u{202E}abc");
        let sanitized = filter_zalgo(&sample);

        prop_assert!(sanitized.contains(burmese), "Burmese preserved");
        prop_assert!(sanitized.contains(tibetan), "Tibetan preserved");
        prop_assert!(sanitized.contains(hebrew), "Hebrew preserved");
        prop_assert!(sanitized.contains(devanagari), "Devanagari preserved");
        prop_assert!(
            !sanitized.contains('\u{202E}') && sanitized.contains('\u{2060}'),
            "BiDi U+202E replaced with U+2060"
        );
        let kept_marks = sanitized.chars().filter(|&c| c == '\u{0308}').count();
        prop_assert!(kept_marks <= 2, "excessive Zalgo marks collapsed to <= 2");
    }
}

#[test]
fn shadow_ban_65536_cap_and_json_v2_roundtrip() {
    let mut set = ShadowBanSet::new();
    for raw in 1_i64..=i64::try_from(MAX_SHADOW_BAN_IDS).unwrap_or(65_536) {
        unwrap_ok(set.ban(peer(raw)), "ban within 65536 cap");
    }
    assert_eq!(set.len(), MAX_SHADOW_BAN_IDS, "ShadowBanSet holds 65536");
    let overflow = set.ban(peer(99_999));
    assert!(
        matches!(
            overflow,
            Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                max: 65_536
            }))
        ),
        "65537th ban hits cap"
    );
    assert!(set.unban(peer(1)), "unban frees slot");
    unwrap_ok(set.ban(peer(99_999)), "ban succeeds after unban");

    let mut rule = make_rule(42, r"promo\s+code", Some(peer(-100_555)));
    rule.excluded_dialogs.push(peer(777));
    let mut names = HashMap::new();
    names.insert(peer(-100_555), "promo_channel".to_owned());
    let exported = unwrap_ok(
        export_filters_json_v2(&[rule.clone()], &names),
        "export JSON v2",
    );
    let outcome = unwrap_ok(
        import_filters_json_v2(exported.as_bytes(), &[], FilterEngine::validates_pattern),
        "import JSON v2",
    );
    assert_eq!(outcome.added_count, 1, "one filter imported");
    assert_eq!(
        outcome.merged_filters[0].pattern, rule.pattern,
        "pattern roundtrips"
    );
    assert_eq!(
        outcome.merged_filters[0].excluded_dialogs, rule.excluded_dialogs,
        "exclusions roundtrip"
    );
}
