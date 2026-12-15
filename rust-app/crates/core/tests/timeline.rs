#![forbid(unsafe_code)]
//! Integration and property tests for `SoA` `TimelineManager`, 15-minute message grouping,
//! `rekeys` tracking, `pseudo_reply_prefix`, and `MessageDetails` formatting.

use compact_str::CompactString;
use foldhash::{HashMap as FoldHashMap, HashMapExt as _};
use luxurygram_core::{
    FilterDisplayMode, MAX_PSEUDO_REPLY_CHARS, MediaDetailsInput, MessageDetailsInput,
    PseudoReplyRequest, ReplyChatContext, ReplyTargetState, TimelineManager, TimelineSnapshotQuery,
    TimestampPrecision, format_datetime_with_seconds, format_message_details, pseudo_reply_prefix,
    user_id_from_pack_id,
};
use luxurygram_domain::{
    EntityKind, EntitySpan, FullMsgId, MessageRecord, MsgFlags, MsgId, PeerId, TopicId,
};
use luxurygram_l10n::Locale;
use proptest::{prop_assert, proptest};
use smallvec::SmallVec;

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).unwrap_or_else(|e| panic!("valid peer id {raw}: {e}"))
}

fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).unwrap_or_else(|e| panic!("valid msg id {raw}: {e}"))
}

fn full_id(p: i64, m: i64) -> FullMsgId {
    FullMsgId::new(peer(p), msg(m))
}

fn mk_rec(chat: PeerId, sender_id: PeerId, id: i64, date_unix: i64, text: &str) -> MessageRecord {
    MessageRecord {
        id: FullMsgId::new(chat, msg(id)),
        topic: TopicId::NONE,
        sender: sender_id,
        sender_name: CompactString::from("Alice"),
        reply_to: None,
        date_unix,
        edit_date_unix: None,
        flags: MsgFlags::empty(),
        text: CompactString::from(text),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: None,
    }
}

#[test]
fn timeline_soa_15min_grouping_and_rekeys() {
    let mut tm = TimelineManager::new();
    let chat = peer(-1_001_222_333_444);
    let alice = peer(101);
    let day1_base = 1_765_008_000_i64;
    let records = vec![
        mk_rec(chat, alice, 1, day1_base, "first"),
        mk_rec(chat, alice, 2, day1_base + 900, "within 15 min (<= 900s)"),
        mk_rec(chat, alice, 3, day1_base + 1801, "after > 900s gap"),
        mk_rec(chat, alice, 4, day1_base + 90_000, "next calendar day"),
    ];
    tm.ingest_messages(chat, TopicId::NONE, records, 0);

    let pending_id = FullMsgId::new(chat, msg(-1));
    let server_id = FullMsgId::new(chat, msg(50));
    tm.ingest_messages(
        chat,
        TopicId::NONE,
        vec![MessageRecord {
            id: pending_id,
            ..mk_rec(chat, alice, -1, day1_base + 90_005, "pending")
        }],
        0,
    );
    let anchor = tm.apply_rekey(chat, TopicId::NONE, pending_id, server_id, Some(pending_id));
    assert_eq!(
        anchor,
        Some(server_id),
        "anchor folds to server ID on rekey"
    );
    let drained = tm.drain_rekeys();
    assert_eq!(
        drained.as_ref(),
        &[(pending_id, server_id)],
        "drain_rekeys tracks pair"
    );

    let rev_counts: FoldHashMap<FullMsgId, u16> = FoldHashMap::new();
    let translations: FoldHashMap<FullMsgId, CompactString> = FoldHashMap::new();
    let rows = tm.build_snapshot_rows(&TimelineSnapshotQuery {
        peer: chat,
        topic: TopicId::NONE,
        precision: TimestampPrecision::Minutes,
        filter_mode: FilterDisplayMode::HideFiltered,
        revision_counts: &rev_counts,
        translations: &translations,
        utc_offset_seconds: 0,
    });
    assert_eq!(rows.len(), 5, "snapshot contains all 5 messages");
    assert!(
        rows[0].first_in_group && !rows[1].first_in_group,
        "900s gap attaches to previous message (<= ATTACH_SECONDS)"
    );
    assert!(rows[2].first_in_group, "> 900s (901s) gap opens new group");
    assert!(
        rows[3].show_date_header && rows[3].first_in_group,
        "cross-day opens date header"
    );
}

proptest! {
    #[test]
    fn pseudo_reply_cuts_safely_at_100_chars_and_shifts_utf8_entities(
        repeat_count in 1_usize..60_usize,
        use_group in 0_u8..=1_u8,
    ) {
        let quote_text = "Привет🔥".repeat(repeat_count);
        let body = "Ответ 💬 тест".to_owned();
        let bold_start = body.find("💬").unwrap_or(0);
        let bold_end = bold_start + "💬".len();
        let mut out_entities = SmallVec::new();
        out_entities.push(EntitySpan {
            start: bold_start,
            end: bold_end,
            kind: EntityKind::Bold,
            payload: None,
        });

        let context = if use_group == 1 {
            ReplyChatContext::GroupOrCrossChat
        } else {
            ReplyChatContext::DirectSamePeer
        };
        let res = pseudo_reply_prefix(PseudoReplyRequest {
            context,
            target_state: ReplyTargetState::LocallyDeleted,
            target_sender_name: CompactString::from("Мария"),
            target_mention_payload: Some(CompactString::from("123456.999:1")),
            target_quote_or_body: quote_text.clone(),
            outgoing_body: body,
            outgoing_entities: out_entities,
        });

        prop_assert!(res.clear_server_reply_to, "deleted target clears server reply_to");
        if quote_text.chars().count() > MAX_PSEUDO_REPLY_CHARS {
            prop_assert!(res.text.contains('…'), "long quote truncated safely");
        }
        for span in &res.entities {
            prop_assert!(
                res.text.is_char_boundary(span.start)
                    && res.text.is_char_boundary(span.end)
                    && span.start <= span.end
                    && span.end <= res.text.len(),
                "entity boundaries remain valid UTF-8"
            );
        }
        let shifted = res.entities.iter().find(|s| &res.text[s.start..s.end] == "💬");
        prop_assert!(shifted.is_some(), "outgoing entity slice preserved after shift");
    }
}

#[test]
fn message_details_over_2gib_and_pack_owner_id() {
    let pack_id = (42_u64 << 32) | (0x3F_u64 << 16);
    let derived_uid = user_id_from_pack_id(pack_id);
    assert_eq!(
        derived_uid,
        i64::try_from(0x002A_u64 | 0x8000_0000_u64).unwrap_or(0),
        "0x3F bit sets upper owner bit"
    );

    let report = format_message_details(
        &MessageDetailsInput {
            id: full_id(-100_987_654, 777),
            date_unix: 1_765_000_000,
            edit_date_unix: Some(1_765_000_065),
            forward_date_unix: None,
            views: Some(12_345),
            shares: Some(321),
            media: Some(MediaDetailsInput {
                size_bytes: Some(5_368_709_120),
                mime_type: Some(CompactString::from("video/x-matroska")),
                file_name: Some(CompactString::from(
                    "ultra_long_backup_recording_archive_2026_final_cut.mkv",
                )),
                resolution: Some((3840, 2160)),
                dc_id: None,
                pack_id: Some(pack_id),
            }),
            utc_offset_seconds: 0,
        },
        Locale::En,
    );

    assert_eq!(
        report.pack_owner_id,
        Some(derived_uid),
        "pack_owner_id extracted"
    );
    assert!(
        report
            .fields
            .iter()
            .any(|f| f.value.contains("GB") || f.value.contains("GiB")),
        "5 GiB formats cleanly without 32-bit overflow"
    );
    let file_row = report
        .fields
        .iter()
        .find(|f| f.copy_value.ends_with(".mkv"))
        .unwrap_or_else(|| panic!("filename row exists"));
    assert!(
        file_row.value.starts_with('…')
            && file_row.copy_value == "ultra_long_backup_recording_archive_2026_final_cut.mkv",
        "long filename head-truncated with full copy_value"
    );
    assert_eq!(
        format_datetime_with_seconds(0, 0).as_str(),
        "1970-01-01 00:00:00",
        "epoch time exact"
    );
}
