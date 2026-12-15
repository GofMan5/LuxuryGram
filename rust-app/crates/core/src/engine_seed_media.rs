//! Media, Watcher, Anti-Recall, and entity showcase fixtures for preview workspace seeding.

use compact_str::CompactString;
use foldhash::HashMap;
use luxurygram_domain::{
    AccountId, EntityKind, EntitySpan, FullMsgId, MediaAttachmentKind, MediaMeta, MessageRecord,
    MsgFlags, MsgId, PeerId, ReactionCount, SpyToggles, TopicId, WatcherEventKind,
};
use smallvec::SmallVec;

use crate::engine_downloads::build_tiny_preview_png;
use crate::engine_seed::PreviewPeers;
use crate::error::CoreError;
use crate::timeline::TimelineManager;
use crate::watcher::{
    AntiRecallAndWatcher, BotPeerKind, PasscodeLockState, SavabilityContext, ServerUserStatus,
    TrackingPermission, WatchedDialogState,
};

pub(crate) fn seed_watcher_and_timeline(
    acc_id: AccountId,
    peers: &PreviewPeers,
    timeline: &mut TimelineManager,
    watcher: &mut AntiRecallAndWatcher,
    revision_counts: &mut HashMap<FullMsgId, u16>,
) -> Result<(), CoreError> {
    let base_ts = 1_760_000_000_i64;
    let alice = peers.alice;
    let self_peer = peers.saved;
    let _ = watcher.set_watched_dialog(acc_id, alice, WatchedDialogState::Watched);
    let _ = watcher.observe_server_presence(
        acc_id,
        alice,
        ServerUserStatus::Online {
            expires_unix: base_ts + 300,
        },
        TrackingPermission::Allowed,
        base_ts - 1_800,
    );
    let _ = watcher.observe_server_presence(
        acc_id,
        alice,
        ServerUserStatus::Offline {
            was_online_unix: base_ts - 1_200,
        },
        TrackingPermission::Allowed,
        base_ts - 1_200,
    );
    watcher.record_watch_event(
        acc_id,
        alice,
        WatcherEventKind::NameChanged,
        base_ts - 1_100,
        CompactString::const_new("Elena V."),
        CompactString::const_new("Elena Voronova"),
    );
    watcher.record_watch_event(
        acc_id,
        alice,
        WatcherEventKind::GiftReceived,
        base_ts - 950,
        CompactString::const_new("Collectible Star"),
        CompactString::const_new("250 Stars"),
    );

    let msg1 = plain_rec(
        FullMsgId::new(alice, MsgId::try_new(101)?),
        alice,
        "Elena Voronova",
        None,
        base_ts - 900,
        None,
        MsgFlags::DELETED,
        "Deleted note preserved by Anti-Recall",
        None,
    );
    let mut msg2 = plain_rec(
        FullMsgId::new(alice, MsgId::try_new(102)?),
        self_peer,
        "Luxury Preview",
        Some(MsgId::try_new(101)?),
        base_ts - 840,
        Some(base_ts - 820),
        MsgFlags::OUTGOING | MsgFlags::EDITED,
        "Confirmed: Ghost Mode +12s scheduling ready.",
        None,
    );
    msg2.reactions.push(ReactionCount {
        emoji: CompactString::const_new("🔥"),
        count: 3,
        chosen_by_me: true,
    });
    revision_counts.insert(msg2.id, 2);
    let mut prior_rev = msg2.clone();
    prior_rev.text = CompactString::const_new("Initial draft before edit history capture");
    prior_rev.flags = MsgFlags::OUTGOING;
    watcher.record_edit_revision(acc_id, prior_rev);

    let _ = watcher.retain_deleted(
        acc_id,
        msg1.clone(),
        SavabilityContext {
            lock_state: PasscodeLockState::Unlocked,
            spy: SpyToggles::default(),
            watched: WatchedDialogState::Watched,
            bot_kind: BotPeerKind::HumanOrGroup,
            original_text: &msg1.text,
            notification_text: "",
        },
        None,
    );

    let mut messages = vec![msg1, msg2];
    messages.extend(build_av_showcase_msgs(alice, self_peer, base_ts)?);
    messages.extend(build_doc_showcase_msgs(alice, base_ts)?);
    messages.push(build_webpage_and_entities_msg(alice, base_ts)?);
    messages.push(build_code_and_unicode_msg(self_peer, alice, base_ts)?);
    timeline.ingest_messages(alice, TopicId::NONE, messages, 0);
    Ok(())
}

fn build_av_showcase_msgs(
    alice: PeerId,
    self_peer: PeerId,
    base_ts: i64,
) -> Result<Vec<MessageRecord>, CoreError> {
    let photo_thumb = build_tiny_preview_png(64, 40, [44, 62, 102], [18, 22, 34]);
    let video_thumb = build_tiny_preview_png(64, 40, [130, 60, 42], [24, 18, 30]);

    Ok(vec![
        plain_rec(
            FullMsgId::new(alice, MsgId::try_new(103)?),
            alice,
            "Elena Voronova",
            None,
            base_ts - 780,
            None,
            MsgFlags::HAS_MEDIA,
            "GPUI adaptive glass theme showcase:",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Photo,
                file_name: Some(CompactString::const_new("luxury_theme_showcase.png")),
                size_bytes: Some(384_120),
                mime_type: Some(CompactString::const_new("image/png")),
                width: Some(1280),
                height: Some(720),
                thumbnail_bytes: Some(photo_thumb),
                ..MediaMeta::default()
            }),
        ),
        plain_rec(
            FullMsgId::new(alice, MsgId::try_new(104)?),
            alice,
            "Elena Voronova",
            None,
            base_ts - 760,
            None,
            MsgFlags::HAS_MEDIA,
            "120fps smooth feed scroll capture",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Video,
                file_name: Some(CompactString::const_new("gpui_scroll_120fps.mp4")),
                size_bytes: Some(4_812_900),
                mime_type: Some(CompactString::const_new("video/mp4")),
                duration_secs: Some(42),
                width: Some(1920),
                height: Some(1080),
                thumbnail_bytes: Some(video_thumb),
                ..MediaMeta::default()
            }),
        ),
        plain_rec(
            FullMsgId::new(alice, MsgId::try_new(105)?),
            alice,
            "Elena Voronova",
            None,
            base_ts - 720,
            None,
            MsgFlags::HAS_MEDIA,
            "",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Voice,
                file_name: Some(CompactString::const_new("Midnight Silk (Lossless)")),
                size_bytes: Some(294_000),
                mime_type: Some(CompactString::const_new("audio/ogg")),
                duration_secs: Some(214),
                waveform: Some(vec![4, 9, 17, 25, 31, 28, 16, 22, 29, 19, 12, 7]),
                ..MediaMeta::default()
            }),
        ),
        plain_rec(
            FullMsgId::new(alice, MsgId::try_new(106)?),
            self_peer,
            "Luxury Preview",
            None,
            base_ts - 680,
            None,
            MsgFlags::OUTGOING | MsgFlags::HAS_MEDIA,
            "",
            Some(MediaMeta {
                kind: MediaAttachmentKind::VideoNote,
                file_name: Some(CompactString::const_new("round_update.mp4")),
                size_bytes: Some(920_000),
                mime_type: Some(CompactString::const_new("video/mp4")),
                duration_secs: Some(12),
                width: Some(384),
                height: Some(384),
                ..MediaMeta::default()
            }),
        ),
    ])
}

fn build_doc_showcase_msgs(alice: PeerId, base_ts: i64) -> Result<Vec<MessageRecord>, CoreError> {
    let sticker_thumb = build_tiny_preview_png(48, 48, [230, 190, 96], [176, 128, 42]);
    Ok(vec![
        plain_rec(
            FullMsgId::new(alice, MsgId::try_new(107)?),
            alice,
            "Elena Voronova",
            None,
            base_ts - 650,
            None,
            MsgFlags::HAS_MEDIA,
            "",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Sticker,
                file_name: Some(CompactString::const_new("luxury_crest.webp")),
                mime_type: Some(CompactString::const_new("image/webp")),
                width: Some(512),
                height: Some(512),
                thumbnail_bytes: Some(sticker_thumb),
                ..MediaMeta::default()
            }),
        ),
        plain_rec(
            FullMsgId::new(alice, MsgId::try_new(108)?),
            alice,
            "Elena Voronova",
            None,
            base_ts - 600,
            None,
            MsgFlags::HAS_MEDIA,
            "Attached architecture specification",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Document,
                file_name: Some(CompactString::const_new("LuxuryGram_SoA_Spec.pdf")),
                size_bytes: Some(2_480_128),
                mime_type: Some(CompactString::const_new("application/pdf")),
                ..MediaMeta::default()
            }),
        ),
    ])
}

#[expect(
    clippy::too_many_arguments,
    reason = "private preview fixture helper constructing MessageRecord"
)]
fn plain_rec(
    id: FullMsgId,
    sender: PeerId,
    sender_name: &'static str,
    reply_to: Option<MsgId>,
    date_unix: i64,
    edit_date_unix: Option<i64>,
    flags: MsgFlags,
    text: &'static str,
    media: Option<MediaMeta>,
) -> MessageRecord {
    MessageRecord {
        id,
        topic: TopicId::NONE,
        sender,
        sender_name: CompactString::const_new(sender_name),
        reply_to,
        date_unix,
        edit_date_unix,
        flags,
        text: CompactString::const_new(text),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media,
    }
}

fn build_webpage_and_entities_msg(alice: PeerId, base_ts: i64) -> Result<MessageRecord, CoreError> {
    let body = "Release notes: https://github.com/GofMan5/LuxuryGram | Secret token: 42-luxury";
    let mut rec = plain_rec(
        FullMsgId::new(alice, MsgId::try_new(109)?),
        alice,
        "Elena Voronova",
        None,
        base_ts - 540,
        None,
        MsgFlags::HAS_MEDIA,
        body,
        Some(MediaMeta {
            kind: MediaAttachmentKind::WebPage,
            webpage_title: Some(CompactString::const_new("LuxuryGram Pure-Rust + GPUI")),
            webpage_description: Some(CompactString::const_new(
                "Zero-unsafe MTProto core, Anti-Recall, Ghost Mode, and 120fps GPUI workspace.",
            )),
            webpage_url: Some("https://github.com/GofMan5/LuxuryGram".to_owned()),
            ..MediaMeta::default()
        }),
    );
    let url_start = body.find("https://").unwrap_or(0);
    let url_end = body.find(" |").unwrap_or(url_start);
    let spoiler_start = body.find("42-luxury").unwrap_or(body.len());
    rec.entities.push(EntitySpan {
        start: url_start,
        end: url_end,
        kind: EntityKind::Url,
        payload: Some(CompactString::const_new(
            "https://github.com/GofMan5/LuxuryGram",
        )),
    });
    rec.entities.push(EntitySpan {
        start: spoiler_start,
        end: body.len(),
        kind: EntityKind::Spoiler,
        payload: None,
    });
    Ok(rec)
}

fn build_code_and_unicode_msg(
    self_peer: PeerId,
    alice: PeerId,
    base_ts: i64,
) -> Result<MessageRecord, CoreError> {
    let body = "Rare glyphs 𖠋 𐙚 ᨠᩧ check (@elena_v):\nfn main() { println!(\"LuxuryGram\"); }";
    let mut rec = plain_rec(
        FullMsgId::new(alice, MsgId::try_new(110)?),
        self_peer,
        "Luxury Preview",
        Some(MsgId::try_new(109)?),
        base_ts + 420,
        None,
        MsgFlags::OUTGOING | MsgFlags::READ,
        body,
        None,
    );
    let mention_start = body.find("@elena_v").unwrap_or(0);
    let code_start = body.find("fn main()").unwrap_or(body.len());
    rec.entities.push(EntitySpan {
        start: mention_start,
        end: mention_start + "@elena_v".len(),
        kind: EntityKind::Mention,
        payload: None,
    });
    rec.entities.push(EntitySpan {
        start: code_start,
        end: body.len(),
        kind: EntityKind::Pre,
        payload: Some(CompactString::const_new("rust")),
    });
    rec.reactions.push(ReactionCount {
        emoji: CompactString::const_new("⚡"),
        count: 5,
        chosen_by_me: true,
    });
    Ok(rec)
}
