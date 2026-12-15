//! Pure Layer-233 `MTProto` request builders and `Updates` response decoders for messaging,
//! forwarding, deletion, and Ghost offline status enforcement.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use grammers_tl_types as tl;
use luxurygram_domain::{ForwardAttribution, FullMsgId, MsgId, PeerId, TopicId};

use crate::MtprotoError;

const MAX_BATCH_MSG_IDS: usize = 100;
static RANDOM_SEQ: AtomicU64 = AtomicU64::new(0);

/// Generates a non-zero 64-bit random message ID without raw `as` casts.
pub(crate) fn next_random_id() -> i64 {
    let seq = RANDOM_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_u64, |d| u64::try_from(d.as_nanos()).unwrap_or(1));
    let mut mixed = nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
    if mixed == 0 {
        mixed = 1;
    }
    i64::from_le_bytes(mixed.to_le_bytes())
}

/// Generates `count` unique 64-bit random message IDs.
pub(crate) fn next_random_ids(count: usize) -> Vec<i64> {
    (0..count).map(|_| next_random_id()).collect()
}

/// Builds `messages.editMessage` preserving link previews unless toggled.
pub(crate) fn build_edit_message_request(
    peer: tl::enums::InputPeer,
    id: i32,
    new_text: String,
) -> tl::functions::messages::EditMessage {
    tl::functions::messages::EditMessage {
        no_webpage: false,
        invert_media: false,
        peer,
        id,
        message: Some(new_text),
        media: None,
        reply_markup: None,
        entities: None,
        schedule_date: None,
        schedule_repeat_period: None,
        quick_reply_shortcut_id: None,
        rich_message: None,
    }
}

/// Builds `messages.forwardMessages` enforcing [`ForwardAttribution`] flags and forum topics.
pub(crate) fn build_forward_messages_request(
    from_peer: tl::enums::InputPeer,
    to_peer: tl::enums::InputPeer,
    msg_ids: Vec<i32>,
    random_ids: Vec<i64>,
    to_topic: TopicId,
    attribution: ForwardAttribution,
) -> tl::functions::messages::ForwardMessages {
    let (drop_author, drop_media_captions) = match attribution {
        ForwardAttribution::HideAuthor => (true, false),
        ForwardAttribution::HideCaptions => (false, true),
        ForwardAttribution::HideAuthorAndCaptions => (true, true),
        _ => (false, false),
    };
    let top_msg_id = (to_topic != TopicId::NONE).then_some(to_topic.get());
    let reply_to = top_msg_id.map(|top| {
        tl::types::InputReplyToMessage {
            reply_to_msg_id: top,
            top_msg_id: Some(top),
            reply_to_peer_id: None,
            quote_text: None,
            quote_entities: None,
            quote_offset: None,
            monoforum_peer_id: None,
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        }
        .into()
    });

    tl::functions::messages::ForwardMessages {
        silent: false,
        background: false,
        with_my_score: false,
        drop_author,
        drop_media_captions,
        from_peer,
        id: msg_ids,
        random_id: random_ids,
        to_peer,
        top_msg_id,
        reply_to,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        noforwards: false,
        quick_reply_shortcut: None,
        allow_paid_floodskip: false,
        effect: None,
        video_timestamp: None,
        allow_paid_stars: None,
        suggested_post: None,
        from_ephemeral: false,
    }
}

/// Builds `account.updateStatus(offline: true)` for Ghost offline enforcement.
pub(crate) const fn build_update_status_offline() -> tl::functions::account::UpdateStatus {
    tl::functions::account::UpdateStatus { offline: true }
}

/// Converts a resolved [`tl::enums::InputPeer::Channel`] into [`tl::enums::InputChannel`].
///
/// # Errors
///
/// Returns [`MtprotoError::Session`] if the resolved peer does not carry channel access-hash metadata.
pub(crate) fn input_peer_to_channel(
    peer: tl::enums::InputPeer,
) -> Result<tl::enums::InputChannel, MtprotoError> {
    match peer {
        tl::enums::InputPeer::Channel(ch) => {
            Ok(tl::enums::InputChannel::Channel(tl::types::InputChannel {
                channel_id: ch.channel_id,
                access_hash: ch.access_hash,
            }))
        }
        _ => Err(MtprotoError::Session(
            "expected resolved channel peer with access hash".to_owned(),
        )),
    }
}

/// Groups mixed-peer `FullMsgId` slices into consecutive same-source batches capped at `100` IDs.
///
/// # Errors
///
/// Returns [`MtprotoError::Transport`] if any message ID exceeds Telegram's signed 32-bit wire range.
pub(crate) fn group_ids_by_peer(
    ids: &[FullMsgId],
) -> Result<Vec<(PeerId, Vec<i32>)>, MtprotoError> {
    let mut groups: Vec<(PeerId, Vec<i32>)> = Vec::new();
    for item in ids {
        let msg_i32 = i32::try_from(item.msg.get()).map_err(|_| {
            MtprotoError::Transport(format!(
                "message ID {} exceeds 32-bit MTProto range",
                item.msg
            ))
        })?;
        if let Some((last_peer, last_ids)) = groups.last_mut()
            && *last_peer == item.peer
            && last_ids.len() < MAX_BATCH_MSG_IDS
        {
            last_ids.push(msg_i32);
        } else {
            groups.push((item.peer, vec![msg_i32]));
        }
    }
    Ok(groups)
}

/// Extracts the server-assigned [`MsgId`] from `messages.sendMessage` response [`tl::enums::Updates`].
///
/// # Errors
///
/// Returns [`MtprotoError::Transport`] if Telegram returned no message ID (`UpdatesTooLong` or empty updates).
pub(crate) fn extract_sent_msg_id(
    updates: &tl::enums::Updates,
    random_id: i64,
) -> Result<MsgId, MtprotoError> {
    match updates {
        tl::enums::Updates::UpdateShortSentMessage(short) => raw_id_to_msg_id(short.id),
        tl::enums::Updates::UpdateShortMessage(short) => raw_id_to_msg_id(short.id),
        tl::enums::Updates::UpdateShortChatMessage(short) => raw_id_to_msg_id(short.id),
        tl::enums::Updates::UpdateShort(short) => {
            let raw_id =
                extract_id_from_single_update(&short.update, random_id).ok_or_else(|| {
                    MtprotoError::Transport("short update contained no message ID".into())
                })?;
            raw_id_to_msg_id(raw_id)
        }
        tl::enums::Updates::Combined(combined) => {
            extract_id_from_update_slice(&combined.updates, random_id)
        }
        tl::enums::Updates::Updates(batch) => {
            extract_id_from_update_slice(&batch.updates, random_id)
        }
        tl::enums::Updates::TooLong => Err(MtprotoError::Transport(
            "UpdatesTooLong returned without sent message ID".to_owned(),
        )),
    }
}

/// Extracts newly assigned [`MsgId`] values from `messages.forwardMessages` response [`tl::enums::Updates`].
///
/// # Errors
///
/// Returns [`MtprotoError::Transport`] if forwarded message IDs cannot be decoded cleanly.
pub(crate) fn extract_forwarded_msg_ids(
    updates: &tl::enums::Updates,
    random_ids: &[i64],
) -> Result<Vec<MsgId>, MtprotoError> {
    let slice = match updates {
        tl::enums::Updates::Combined(combined) => combined.updates.as_slice(),
        tl::enums::Updates::Updates(batch) => batch.updates.as_slice(),
        tl::enums::Updates::UpdateShortSentMessage(short) => {
            return Ok(vec![raw_id_to_msg_id(short.id)?]);
        }
        tl::enums::Updates::UpdateShortMessage(short) => {
            return Ok(vec![raw_id_to_msg_id(short.id)?]);
        }
        tl::enums::Updates::UpdateShortChatMessage(short) => {
            return Ok(vec![raw_id_to_msg_id(short.id)?]);
        }
        tl::enums::Updates::UpdateShort(short) => {
            return match extract_id_from_single_update(&short.update, 0) {
                Some(raw_id) => Ok(vec![raw_id_to_msg_id(raw_id)?]),
                None => Err(MtprotoError::Transport(
                    "forward short update contained no message ID".to_owned(),
                )),
            };
        }
        tl::enums::Updates::TooLong => {
            return Err(MtprotoError::Transport(
                "UpdatesTooLong returned without forwarded message IDs".to_owned(),
            ));
        }
    };

    let mut out = Vec::with_capacity(random_ids.len());
    for &rnd in random_ids {
        if let Some(raw_id) = slice.iter().find_map(|upd| match upd {
            tl::enums::Update::MessageId(m) if m.random_id == rnd => Some(m.id),
            _ => None,
        }) {
            out.push(raw_id_to_msg_id(raw_id)?);
        }
    }
    if out.len() == random_ids.len() {
        return Ok(out);
    }

    let mut fallback = Vec::new();
    for upd in slice {
        if let Some(raw_id) = extract_new_message_id(upd) {
            let msg_id = raw_id_to_msg_id(raw_id)?;
            if !out.contains(&msg_id) {
                fallback.push(msg_id);
            }
        }
    }
    out.extend(fallback);
    if out.is_empty() && !random_ids.is_empty() {
        return Err(MtprotoError::Transport(
            "forward response contained no assigned message IDs".to_owned(),
        ));
    }
    Ok(out)
}

fn extract_id_from_update_slice(
    updates: &[tl::enums::Update],
    random_id: i64,
) -> Result<MsgId, MtprotoError> {
    if let Some(raw) = updates.iter().find_map(|upd| match upd {
        tl::enums::Update::MessageId(m) if m.random_id == random_id => Some(m.id),
        _ => None,
    }) {
        return raw_id_to_msg_id(raw);
    }
    if let Some(raw) = updates.iter().find_map(extract_new_message_id) {
        return raw_id_to_msg_id(raw);
    }
    Err(MtprotoError::Transport(
        "MTProto updates did not contain an assigned message ID".to_owned(),
    ))
}

fn extract_id_from_single_update(update: &tl::enums::Update, random_id: i64) -> Option<i32> {
    match update {
        tl::enums::Update::MessageId(m) if random_id == 0 || m.random_id == random_id => Some(m.id),
        _ => extract_new_message_id(update),
    }
}

fn extract_new_message_id(update: &tl::enums::Update) -> Option<i32> {
    match update {
        tl::enums::Update::NewMessage(u) => Some(u.message.id()),
        tl::enums::Update::NewChannelMessage(u) => Some(u.message.id()),
        tl::enums::Update::NewScheduledMessage(u) => Some(u.message.id()),
        _ => None,
    }
}

fn raw_id_to_msg_id(raw: i32) -> Result<MsgId, MtprotoError> {
    MsgId::try_new(i64::from(raw)).map_err(|err| MtprotoError::Transport(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_edit_forward_and_offline_requests_accurately() {
        let edit = build_edit_message_request(tl::enums::InputPeer::PeerSelf, 55, "edited".into());
        assert_eq!(edit.id, 55);
        assert_eq!(edit.message.as_deref(), Some("edited"));

        let topic = TopicId::try_new(99).expect("topic 99");
        let fwd_all = build_forward_messages_request(
            tl::enums::InputPeer::PeerSelf,
            tl::enums::InputPeer::PeerSelf,
            vec![10, 11],
            vec![1001, 1002],
            topic,
            ForwardAttribution::HideAuthorAndCaptions,
        );
        assert!(fwd_all.drop_author);
        assert!(fwd_all.drop_media_captions);
        assert_eq!(fwd_all.top_msg_id, Some(99));

        let fwd_author_only = build_forward_messages_request(
            tl::enums::InputPeer::PeerSelf,
            tl::enums::InputPeer::PeerSelf,
            vec![10],
            vec![1001],
            TopicId::NONE,
            ForwardAttribution::HideAuthor,
        );
        assert!(fwd_author_only.drop_author);
        assert!(!fwd_author_only.drop_media_captions);
        assert_eq!(fwd_author_only.top_msg_id, None);

        let offline = build_update_status_offline();
        assert!(offline.offline);
    }

    #[test]
    fn extracts_sent_and_forwarded_msg_ids_and_chunks_by_peer() {
        let short_sent =
            tl::enums::Updates::UpdateShortSentMessage(tl::types::UpdateShortSentMessage {
                out: true,
                id: 712,
                pts: 1,
                pts_count: 1,
                date: 1_760_000_000,
                media: None,
                entities: None,
                ttl_period: None,
            });
        assert_eq!(
            extract_sent_msg_id(&short_sent, 1).expect("short sent id"),
            MsgId::try_new(712).expect("712")
        );

        let batch = tl::enums::Updates::Updates(tl::types::Updates {
            updates: vec![
                tl::enums::Update::MessageId(tl::types::UpdateMessageId {
                    id: 901,
                    random_id: 42,
                }),
                tl::enums::Update::MessageId(tl::types::UpdateMessageId {
                    id: 902,
                    random_id: 43,
                }),
            ],
            users: Vec::new(),
            chats: Vec::new(),
            date: 1_760_000_000,
            seq: 1,
        });
        assert_eq!(
            extract_sent_msg_id(&batch, 43).expect("matched random_id"),
            MsgId::try_new(902).expect("902")
        );
        assert_eq!(
            extract_forwarded_msg_ids(&batch, &[42, 43]).expect("forwarded ids"),
            vec![
                MsgId::try_new(901).expect("901"),
                MsgId::try_new(902).expect("902"),
            ]
        );

        let p1 = PeerId::try_new(100).expect("p1");
        let p2 = PeerId::try_new(200).expect("p2");
        let m1 = FullMsgId::new(p1, MsgId::try_new(1).expect("m1"));
        let m2 = FullMsgId::new(p1, MsgId::try_new(2).expect("m2"));
        let m3 = FullMsgId::new(p2, MsgId::try_new(3).expect("m3"));
        let grouped = group_ids_by_peer(&[m1, m2, m3]).expect("grouped");
        assert_eq!(grouped, vec![(p1, vec![1, 2]), (p2, vec![3])]);
    }
}
