//! Helper operations invoked by [`crate::engine_dispatch::handle_command`].

use compact_str::CompactString;
use luxurygram_domain::{
    AccountId, AuthState, EntitySpan, ForwardAttribution, FullMsgId, GeneralToggles,
    LuxurySettings, MessageRecord, MsgFlags, MsgId, PeerId, PeerKind, SendSoundOverride, TopicId,
};
use luxurygram_l10n::{LangKey, format_deleted_count, format_forward_progress, translate};
use smallvec::SmallVec;

use crate::accounts::QueuedAccountAction;
use crate::engine::EngineState;
use crate::engine_media_ops::is_receive_only_blocked;
use crate::engine_preview::{proxy_presence, proxy_to_webapp_config};
use crate::filters::{FilterMessageInput, TelegramBlockedStatus};
use crate::forwarding::{
    ForwardChunk, ForwardChunkMode, ForwardItemSnapshot, ForwardPlanner, SourceForwardRestriction,
};
use crate::ghost::{ChatSilenceMandate, GhostScheduleInput, GhostScheduleKind};
use crate::runtime::StorageWriteOp;
use crate::timeline::{
    PseudoReplyRequest, ReplyChatContext, ReplyTargetState, pseudo_reply_prefix,
};
use crate::watcher::{BotPeerKind, PasscodeLockState, SavabilityContext, is_message_savable};
use crate::webapp_proxy::WebAppLoopbackProxy;

pub(crate) fn sync_webapp_proxy(state: &mut EngineState, next: &LuxurySettings) {
    let want_proxy = next.general.contains(GeneralToggles::WEBAPP_PROXY_BYPASS);
    let cfg = proxy_to_webapp_config(next);
    match (want_proxy, &state.webapp_proxy) {
        (true, Some(proxy)) => proxy.update_config(cfg),
        (true, None) => {
            state.webapp_proxy =
                WebAppLoopbackProxy::start_on(&state.pools.tokio_handle(), cfg).ok();
        }
        (false, Some(_)) => {
            if let Some(proxy) = state.webapp_proxy.take() {
                proxy.shutdown();
            }
        }
        (false, None) => {}
    }
}

pub(crate) fn ingest_and_filter_page(
    state: &mut EngineState,
    acc: AccountId,
    peer: PeerId,
    topic: TopicId,
    records: Vec<MessageRecord>,
) {
    if records.is_empty() {
        return;
    }
    let inputs: Vec<FilterMessageInput<'_>> = records
        .iter()
        .map(|rec| FilterMessageInput {
            account: acc,
            msg_id: rec.id,
            dialog_peer: peer,
            sender: rec.sender,
            sender_blocked: TelegramBlockedStatus::NotBlocked,
            forwarded_from: None,
            forwarded_blocked: TelegramBlockedStatus::NotBlocked,
            flags: rec.flags,
            text: &rec.text,
        })
        .collect();
    let verdicts = state
        .filters
        .evaluate_batch(state.pools.rayon_pool(), &inputs);
    let epoch = state.filters.epoch();
    let verdict_pairs: Vec<(FullMsgId, bool)> = records
        .iter()
        .zip(verdicts.iter())
        .map(|(rec, v)| (rec.id, v.hidden))
        .collect();
    if let Some(actor) = &state.storage_actor {
        let _ = actor.enqueue(StorageWriteOp::IndexMessages {
            account: acc,
            messages: records.clone(),
        });
    }
    state.timeline.ingest_messages(peer, topic, records, 0);
    state
        .timeline
        .apply_filter_verdicts(peer, topic, epoch, &verdict_pairs);
}

pub(crate) fn handle_send_text(
    state: &mut EngineState,
    peer: PeerId,
    topic: TopicId,
    text: String,
    reply_to: Option<MsgId>,
    sound: SendSoundOverride,
) {
    if is_receive_only_blocked(state, "send_text_message") {
        return;
    }
    let Some(acc) = state.accounts.active_account() else {
        return;
    };
    if matches!(
        state.accounts.queue_if_powered_off(
            acc,
            QueuedAccountAction::SendText {
                peer,
                topic,
                text: text.clone(),
            },
        ),
        Ok(true)
    ) {
        let label = translate(state.locale(), LangKey::AccountTurnedOff);
        state.emit_toast(CompactString::from(label));
        return;
    }

    let (body, entities, effective_reply) =
        resolve_deleted_reply_target(state, peer, topic, text, reply_to);

    let now = state.ports.clock.now_unix_secs();
    let silent = state
        .ghost
        .should_send_without_sound(acc, sound, ChatSilenceMandate::Normal);
    let scheduled_at = state.ghost.apply_ghost_scheduling(
        acc,
        GhostScheduleInput {
            kind: GhostScheduleKind::Regular,
            existing_schedule_date: None,
            total_file_bytes: 0,
            proxy: proxy_presence(&state.settings.proxy),
        },
        now,
    );
    let local_id =
        MsgId::try_new(state.pending_msg_seq).unwrap_or(MsgId::try_new(-1).expect("-1 != 0"));
    state.pending_msg_seq = state.pending_msg_seq.saturating_sub(1);
    let mut flags = MsgFlags::OUTGOING;
    if silent {
        flags.insert(MsgFlags::SILENT);
    }
    if scheduled_at.is_some() {
        flags.insert(MsgFlags::SCHEDULED);
    }
    let sender_peer = PeerId::try_new(acc.get()).unwrap_or(peer);
    let sender_name = state.accounts.get(acc).map_or_else(
        || CompactString::const_new("Me"),
        |p| p.display_name.clone(),
    );
    let record = MessageRecord {
        id: FullMsgId::new(peer, local_id),
        topic,
        sender: sender_peer,
        sender_name,
        reply_to: effective_reply,
        date_unix: scheduled_at.unwrap_or(now),
        edit_date_unix: None,
        flags,
        text: CompactString::from(body.as_str()),
        entities,
        reactions: SmallVec::new(),
        media: None,
    };
    state
        .timeline
        .ingest_messages(peer, topic, vec![record.clone()], 0);

    let effective_sound = if sound == SendSoundOverride::UseDefault && silent {
        SendSoundOverride::ForceSilent
    } else {
        sound
    };
    dispatch_send_rpc(
        state,
        acc,
        peer,
        topic,
        local_id,
        record,
        &body,
        effective_reply,
        effective_sound,
        scheduled_at,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper bundling resolved send/schedule RPC parameters"
)]
fn dispatch_send_rpc(
    state: &mut EngineState,
    acc: AccountId,
    peer: PeerId,
    topic: TopicId,
    local_id: MsgId,
    record: MessageRecord,
    body: &str,
    effective_reply: Option<MsgId>,
    effective_sound: SendSoundOverride,
    scheduled_at: Option<i64>,
) {
    let send_res = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.send_text_message(
            acc,
            peer,
            topic,
            body,
            effective_reply,
            effective_sound,
            scheduled_at,
        ));
    let indexed_record = match send_res {
        Ok(server_msg_id) => {
            let old_key = FullMsgId::new(peer, local_id);
            let new_key = FullMsgId::new(peer, server_msg_id);
            let _ = state
                .timeline
                .apply_rekey(peer, topic, old_key, new_key, None);
            MessageRecord {
                id: new_key,
                ..record
            }
        }
        Err(err) => {
            state.emit_error(&err);
            record
        }
    };
    if let Some(actor) = &state.storage_actor {
        let _ = actor.enqueue(StorageWriteOp::IndexMessages {
            account: acc,
            messages: vec![indexed_record],
        });
    }
}

fn resolve_deleted_reply_target(
    state: &EngineState,
    peer: PeerId,
    topic: TopicId,
    text: String,
    reply_to: Option<MsgId>,
) -> (String, SmallVec<[EntitySpan; 4]>, Option<MsgId>) {
    let mut entities = SmallVec::new();
    if let Some(reply_msg) = reply_to
        && let Some(target) =
            state
                .timeline
                .get_record(peer, topic, FullMsgId::new(peer, reply_msg))
        && target.flags.contains(MsgFlags::DELETED)
    {
        let pseudo = pseudo_reply_prefix(PseudoReplyRequest {
            context: if peer.kind() == PeerKind::User {
                ReplyChatContext::DirectSamePeer
            } else {
                ReplyChatContext::GroupOrCrossChat
            },
            target_state: ReplyTargetState::LocallyDeleted,
            target_sender_name: target.sender_name,
            target_mention_payload: None,
            target_quote_or_body: target.text.to_string(),
            outgoing_body: text,
            outgoing_entities: entities,
        });
        entities = pseudo.entities;
        return (pseudo.text, entities, None);
    }
    (text, entities, reply_to)
}

pub(crate) fn handle_delete_messages(state: &mut EngineState, ids: &[FullMsgId], peer: PeerId) {
    if is_receive_only_blocked(state, "delete_messages") {
        return;
    }
    let Some(acc) = state.accounts.active_account() else {
        return;
    };
    let lock_state = if matches!(state.auth, AuthState::Locked) {
        PasscodeLockState::Locked
    } else {
        PasscodeLockState::Unlocked
    };
    let watched = state.watcher.is_watched(acc, peer);
    let mut retained = Vec::new();
    for &id in ids {
        if let Some(rec) = state.timeline.get_record(peer, state.active_topic, id) {
            let text_copy = rec.text.clone();
            let ctx = SavabilityContext {
                lock_state,
                spy: state.settings.spy,
                watched,
                bot_kind: BotPeerKind::HumanOrGroup,
                original_text: &text_copy,
                notification_text: "",
            };
            if is_message_savable(ctx)
                && let Some(entry) = state.watcher.retain_deleted(acc, rec, ctx, None)
            {
                let _ = state.timeline.mark_deleted(peer, state.active_topic, id);
                retained.push(entry.record);
            }
        }
    }
    if !retained.is_empty() {
        let toast =
            format_deleted_count(state.locale(), u64::try_from(retained.len()).unwrap_or(0));
        state.emit_toast(toast);
        if let Some(actor) = &state.storage_actor {
            let _ = actor.enqueue(StorageWriteOp::SaveDeletedMessages {
                account: acc,
                messages: retained,
            });
        }
    }
    let raw_ids: Vec<MsgId> = ids.iter().map(|full| full.msg).collect();
    if !raw_ids.is_empty()
        && let Err(err) = state
            .pools
            .tokio_handle()
            .block_on(state.ports.transport.delete_messages(acc, peer, &raw_ids))
    {
        state.emit_error(&err);
    }
}

pub(crate) fn handle_forward_messages(
    state: &mut EngineState,
    ids: &[FullMsgId],
    to_peer: PeerId,
    to_topic: TopicId,
    attribution: ForwardAttribution,
) {
    if is_receive_only_blocked(state, "forward_messages") {
        return;
    }
    let Some(acc) = state.accounts.active_account() else {
        return;
    };
    let items: Vec<ForwardItemSnapshot> = ids
        .iter()
        .filter_map(|&id| {
            let rec = state.timeline.get_record(id.peer, state.active_topic, id)?;
            Some(ForwardItemSnapshot {
                id,
                group_id: None,
                text: rec.text,
                entities: rec.entities,
                flags: rec.flags,
                restriction: SourceForwardRestriction::Allowed,
                media_bytes: None,
                expected_media_bytes: 0,
            })
        })
        .collect();
    if items.is_empty() {
        return;
    }
    let chunks = ForwardPlanner::plan_intelligent_chunks(items, attribution);
    let hide_captions = matches!(
        attribution,
        ForwardAttribution::HideCaptions | ForwardAttribution::HideAuthorAndCaptions
    );
    let now = state.ports.clock.now_unix_secs();
    let sender_peer = PeerId::try_new(acc.get()).unwrap_or(to_peer);
    let mut created = Vec::new();
    for chunk in &chunks {
        let sent_ids =
            forward_chunk_via_transport(state, acc, chunk, to_peer, to_topic, attribution);
        for (ix, item) in chunk.items.iter().enumerate() {
            let msg_id = sent_ids.get(ix).copied().unwrap_or_else(|| {
                let fallback = MsgId::try_new(state.pending_msg_seq)
                    .unwrap_or(MsgId::try_new(-1).expect("-1 != 0"));
                state.pending_msg_seq = state.pending_msg_seq.saturating_sub(1);
                fallback
            });
            let text = if hide_captions {
                CompactString::default()
            } else {
                item.text.clone()
            };
            created.push(MessageRecord {
                id: FullMsgId::new(to_peer, msg_id),
                topic: to_topic,
                sender: sender_peer,
                sender_name: CompactString::const_new("Forwarded"),
                reply_to: None,
                date_unix: now,
                edit_date_unix: None,
                flags: MsgFlags::OUTGOING,
                text,
                entities: if hide_captions {
                    SmallVec::new()
                } else {
                    item.entities.clone()
                },
                reactions: SmallVec::new(),
                media: None,
            });
        }
    }
    let total = u64::try_from(created.len()).unwrap_or(0);
    state
        .timeline
        .ingest_messages(to_peer, to_topic, created, 0);
    state.emit_toast(format_forward_progress(state.locale(), total, total));
}

fn forward_chunk_via_transport(
    state: &EngineState,
    acc: AccountId,
    chunk: &ForwardChunk,
    to_peer: PeerId,
    to_topic: TopicId,
    attribution: ForwardAttribution,
) -> Vec<MsgId> {
    let hide_captions = matches!(
        attribution,
        ForwardAttribution::HideCaptions | ForwardAttribution::HideAuthorAndCaptions
    );
    match chunk.mode {
        ForwardChunkMode::NativeBatch => {
            let src_ids: Vec<FullMsgId> = chunk.items.iter().map(|it| it.id).collect();
            match state
                .pools
                .tokio_handle()
                .block_on(state.ports.transport.forward_messages(
                    acc,
                    &src_ids,
                    to_peer,
                    to_topic,
                    attribution,
                )) {
                Ok(ids) => ids,
                Err(err) => {
                    state.emit_error(&err);
                    Vec::new()
                }
            }
        }
        ForwardChunkMode::LuxuryReupload => {
            let mut ids = Vec::with_capacity(chunk.items.len());
            for item in &chunk.items {
                let text = if hide_captions {
                    ""
                } else {
                    item.text.as_str()
                };
                match state
                    .pools
                    .tokio_handle()
                    .block_on(state.ports.transport.send_text_message(
                        acc,
                        to_peer,
                        to_topic,
                        text,
                        None,
                        SendSoundOverride::UseDefault,
                        None,
                    )) {
                    Ok(id) => ids.push(id),
                    Err(err) => state.emit_error(&err),
                }
            }
            ids
        }
    }
}
