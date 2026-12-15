//! Criterion microbenchmarks for `luxurygram-core` hot paths:
//! 100,000-message `MessageChunkSoA` grouping/rekeys, `FilterEngine` Rayon parallel batching,
//! `GhostEngine` scheduling math, and `MessageShot` PNG card rendering.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use compact_str::CompactString;
use criterion::{BenchmarkGroup, Criterion, Throughput, measurement::WallTime};
use luxurygram_core::{
    FilterEngine, FilterMessageInput, GhostEngine, GhostScheduleInput, GhostScheduleKind,
    MessageShotConfig, MessageShotFlags, MessageShotItem, ProxyPresence, TelegramBlockedStatus,
    render_message_shot_png,
};
use luxurygram_design_tokens::ThemePreset;
use luxurygram_domain::{
    AccountId, EntityKind, EntitySpan, FullMsgId, GhostConfig, GhostFlags, GhostProfile,
    GhostReadBehavior, GhostSendWithoutSound, MessageChunkSoA, MessageRecord, MsgFlags, MsgId,
    PeerId, ReactionCount, RegexFilterSpec, ToggleState, TopicId, apply_grouping_columns,
    fold_rekey_anchor,
};
use smallvec::SmallVec;

const SOA_COUNT: usize = 100_000;
const FILTER_BATCH_COUNT: usize = 4_000;
const GHOST_BATCH_COUNT: usize = 10_000;

fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).expect("valid account id")
}

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).expect("valid peer id")
}

fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).expect("valid msg id")
}

fn build_100k_soa(chat: PeerId) -> MessageChunkSoA {
    let mut chunk = MessageChunkSoA::with_capacity(SOA_COUNT);
    let base_ts = 1_765_000_000_i64;
    for ix in 0..SOA_COUNT {
        let idx_i64 = i64::try_from(ix + 1).expect("fits i64");
        let sender_slot = u32::try_from((ix / 4) % 12).expect("fits u32");
        let date_unix = base_ts + idx_i64 * 120;
        let rec = MessageRecord {
            id: FullMsgId::new(chat, msg(idx_i64)),
            topic: TopicId::NONE,
            sender: peer(1000 + i64::from(sender_slot)),
            sender_name: CompactString::const_new("Member"),
            reply_to: None,
            date_unix,
            edit_date_unix: None,
            flags: if ix % 97 == 0 {
                MsgFlags::SERVICE
            } else {
                MsgFlags::empty()
            },
            text: CompactString::const_new("Benchmark message body"),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            media: None,
        };
        chunk.push(rec, sender_slot, None);
    }
    chunk
}

fn bench_100k_soa(group: &mut BenchmarkGroup<'_, WallTime>) {
    let chat = peer(-1_001_777_000_111);
    let chunk = build_100k_soa(chat);
    let mut show_dates = vec![false; SOA_COUNT];
    let mut first_group = vec![false; SOA_COUNT];
    let rekeys: Vec<(FullMsgId, FullMsgId)> = (1_i64..=512_i64)
        .map(|k| {
            (
                FullMsgId::new(chat, msg(-k)),
                FullMsgId::new(chat, msg(100_000 + k)),
            )
        })
        .collect();
    let anchor = FullMsgId::new(chat, msg(-420));

    group.throughput(Throughput::Elements(
        u64::try_from(SOA_COUNT).expect("fits u64"),
    ));
    group.bench_function("soa_100k_apply_grouping_columns", |b| {
        b.iter(|| {
            apply_grouping_columns(
                black_box(&chunk.hot.dates),
                black_box(&chunk.hot.sender_slots),
                black_box(&chunk.hot.flags),
                &mut show_dates,
                &mut first_group,
                10_800,
            );
            black_box((show_dates[SOA_COUNT - 1], first_group[SOA_COUNT - 1]))
        });
    });

    group.throughput(Throughput::Elements(
        u64::try_from(SOA_COUNT).expect("fits u64"),
    ));
    group.bench_function("soa_100k_apply_rekeys_and_anchor_fold", |b| {
        let mut working = chunk.clone();
        b.iter(|| {
            working.apply_rekeys(black_box(&rekeys));
            let folded = fold_rekey_anchor(black_box(anchor), black_box(&rekeys));
            black_box(folded)
        });
    });
}

fn bench_filter_rayon_batch(group: &mut BenchmarkGroup<'_, WallTime>) {
    let mut filters = FilterEngine::new();
    filters.configure_switches(
        ToggleState::Enabled,
        ToggleState::Enabled,
        ToggleState::Enabled,
        ToggleState::Enabled,
    );
    filters.reload_rules(vec![
        RegexFilterSpec {
            id: 1,
            dialog_scope: None,
            pattern: r"\b(airdrop|crypto\s+giveaway|free\s+ton)\b".to_owned(),
            case_insensitive: true,
            reversed: false,
            enabled: true,
            excluded_dialogs: Vec::new(),
        },
        RegexFilterSpec {
            id: 2,
            dialog_scope: None,
            pattern: r"^(?!verified:).*phishing".to_owned(),
            case_insensitive: true,
            reversed: false,
            enabled: true,
            excluded_dialogs: Vec::new(),
        },
    ]);

    let account = acc(7);
    let chat = peer(-1_001_555_000_222);
    let samples = [
        "Regular engineering status update without matches",
        "Claim free ton airdrop today only",
        "verified: phishing postmortem analysis",
        "Suspicious phishing domain notice",
    ];
    let inputs: Vec<FilterMessageInput<'_>> = (0..FILTER_BATCH_COUNT)
        .map(|ix| {
            let ix_i64 = i64::try_from(ix + 1).expect("fits i64");
            FilterMessageInput {
                account,
                msg_id: FullMsgId::new(chat, msg(ix_i64)),
                dialog_peer: chat,
                sender: peer(100 + i64::try_from(ix % 64).expect("fits i64")),
                sender_blocked: TelegramBlockedStatus::NotBlocked,
                forwarded_from: None,
                forwarded_blocked: TelegramBlockedStatus::NotBlocked,
                flags: if ix % 11 == 0 {
                    MsgFlags::OUTGOING
                } else {
                    MsgFlags::empty()
                },
                text: samples[ix % samples.len()],
            }
        })
        .collect();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("build benchmark rayon pool");

    group.throughput(Throughput::Elements(
        u64::try_from(FILTER_BATCH_COUNT).expect("fits u64"),
    ));
    group.bench_function("filter_engine_rayon_4k_batch", |b| {
        b.iter(|| black_box(filters.evaluate_batch(&pool, black_box(&inputs))).len());
    });
}

fn bench_ghost_and_message_shot(group: &mut BenchmarkGroup<'_, WallTime>) {
    let a = acc(77);
    let mut ghost = GhostEngine::new(GhostConfig::default());
    ghost
        .set_profile(
            Some(a),
            GhostProfile {
                flags: GhostFlags::PACKET_MASK,
                send_without_sound: GhostSendWithoutSound::InGhostMode,
                read_behavior: GhostReadBehavior::UseScheduledMessages,
                suggest_before_story: false,
            },
        )
        .expect("set ghost bench profile");

    let kinds = [
        GhostScheduleKind::Regular,
        GhostScheduleKind::Regular,
        GhostScheduleKind::QuickReply,
        GhostScheduleKind::TtlViewOnce,
        GhostScheduleKind::TonDice,
    ];
    let inputs: Vec<GhostScheduleInput> = (0..GHOST_BATCH_COUNT)
        .map(|ix| GhostScheduleInput {
            kind: kinds[ix % kinds.len()],
            existing_schedule_date: None,
            total_file_bytes: u64::try_from((ix % 5) * 4_000_000).expect("fits u64"),
            proxy: if ix % 3 == 0 {
                ProxyPresence::Proxied
            } else {
                ProxyPresence::Direct
            },
        })
        .collect();

    group.throughput(Throughput::Elements(
        u64::try_from(GHOST_BATCH_COUNT).expect("fits u64"),
    ));
    group.bench_function("ghost_scheduling_10k_batch", |b| {
        b.iter(|| {
            let mut sum = 0_i64;
            for item in black_box(&inputs) {
                if let Some(ts) = ghost.apply_ghost_scheduling(a, *item, 1_765_000_000) {
                    sum = sum.wrapping_add(ts);
                }
            }
            black_box(sum)
        });
    });

    let mut entities = SmallVec::new();
    entities.push(EntitySpan {
        start: 8,
        end: 14,
        kind: EntityKind::Spoiler,
        payload: None,
    });
    let mut reactions = SmallVec::new();
    reactions.push(ReactionCount {
        emoji: CompactString::const_new("*"),
        count: 12,
        chosen_by_me: true,
    });
    let items = vec![
        MessageShotItem {
            sender: peer(101),
            sender_name: CompactString::const_new("Elena"),
            is_outgoing: false,
            text: "Meeting secret notes ready for Pure-Rust GPUI review.".to_owned(),
            entities,
            reply_preview: Some(CompactString::const_new("Check timing math")),
            reactions,
            date_label: CompactString::const_new("2026-12-14"),
            time_label: CompactString::const_new("14:22"),
        },
        MessageShotItem {
            sender: peer(202),
            sender_name: CompactString::const_new("Alex"),
            is_outgoing: true,
            text: "Confirmed: +12s Ghost scheduling and SoA grouping verified.".to_owned(),
            entities: SmallVec::new(),
            reply_preview: None,
            reactions: SmallVec::new(),
            date_label: CompactString::const_new("2026-12-14"),
            time_label: CompactString::const_new("14:23"),
        },
    ];
    let shot_cfg = MessageShotConfig {
        flags: MessageShotFlags::BACKGROUND
            | MessageShotFlags::DATE
            | MessageShotFlags::REACTIONS
            | MessageShotFlags::ANONYMOUS
            | MessageShotFlags::COLORFUL_REPLIES,
        theme: ThemePreset::ObsidianGold,
        width_px: 640,
    };

    group.throughput(Throughput::Elements(1));
    group.bench_function("message_shot_png_render", |b| {
        b.iter(|| {
            let png = render_message_shot_png(black_box(&items), black_box(shot_cfg))
                .expect("render MessageShot PNG");
            black_box(png.len())
        });
    });
}

fn main() {
    let mut criterion = Criterion::default().configure_from_args();
    let mut group = criterion.benchmark_group("core_hotpaths");
    group
        .sample_size(25)
        .warm_up_time(Duration::from_millis(250))
        .measurement_time(Duration::from_secs(1));

    bench_100k_soa(&mut group);
    bench_filter_rayon_batch(&mut group);
    bench_ghost_and_message_shot(&mut group);

    group.finish();
    criterion.final_summary();
}
