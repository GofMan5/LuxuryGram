//! Live `MTProto` update stream pumping, dialog mapping, and folder filter decoding.

use std::collections::HashMap;
use std::sync::Arc;

use compact_str::CompactString;
use grammers_client::Client;
use grammers_client::peer::{Dialog, Peer, PeerMap};
use grammers_mtsender::UpdatesConfiguration;
use grammers_session::types::PeerId as SessionPeerId;
use grammers_session::updates::UpdatesLike;
use grammers_tl_types as tl;
use luxurygram_domain::{
    AccountId, FolderIcon, FolderSpec, MsgId, PeerId, SessionKeyId, ToggleState, TopicId,
    TransportDialog, TransportUpdate,
};
use parking_lot::RwLock;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::client::{map_invocation_error, map_tl_message_to_domain, tl_peer_to_domain};
use crate::media_ops::extract_media_meta;

/// Thread-safe registry of live [`TransportUpdate`] broadcast receivers for a session.
pub(crate) type SessionSubscriberList = Arc<RwLock<Vec<flume::Sender<TransportUpdate>>>>;

/// Spawns the background update stream pump for `(session_key, client, updates_rx)`.
pub(crate) fn spawn_updates_pump(
    session_key: SessionKeyId,
    client: Client,
    updates_rx: mpsc::Receiver<UpdatesLike>,
    subscribers: SessionSubscriberList,
    session_accounts: Arc<RwLock<HashMap<SessionKeyId, AccountId>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stream = match client
            .stream_updates(updates_rx, UpdatesConfiguration { catch_up: false })
            .await
        {
            Ok(s) => s,
            Err(err) => {
                warn!(%err, ?session_key, "failed to initialize MTProto UpdateStream");
                return;
            }
        };

        loop {
            match stream.next_raw().await {
                Ok((raw_update, _state, peers)) => {
                    let Some(account) = session_accounts.read().get(&session_key).copied() else {
                        debug!(
                            ?raw_update,
                            "received MTProto update before account binding"
                        );
                        continue;
                    };
                    let sender_names = build_sender_names_for_update(&raw_update, &peers);
                    if let Some(mapped) =
                        map_tl_update_to_domain(account, &raw_update, &sender_names)
                    {
                        broadcast_update(&subscribers, &mapped);
                    }
                }
                Err(err) => {
                    debug!(%err, ?session_key, "MTProto UpdateStream terminated");
                    break;
                }
            }
        }
    })
}

fn broadcast_update(subscribers: &SessionSubscriberList, event: &TransportUpdate) {
    let mut guard = subscribers.write();
    guard.retain(|tx| match tx.try_send(event.clone()) {
        Ok(()) | Err(flume::TrySendError::Full(_)) => true,
        Err(flume::TrySendError::Disconnected(_)) => false,
    });
}

fn build_sender_names_for_update(
    update: &tl::enums::Update,
    peers: &PeerMap,
) -> HashMap<PeerId, CompactString> {
    let mut names = HashMap::new();
    let msg = match update {
        tl::enums::Update::NewMessage(u) => Some(&u.message),
        tl::enums::Update::NewChannelMessage(u) => Some(&u.message),
        tl::enums::Update::EditMessage(u) => Some(&u.message),
        tl::enums::Update::EditChannelMessage(u) => Some(&u.message),
        _ => None,
    };
    let Some(msg) = msg else {
        return names;
    };

    for tl_peer in extract_tl_peers_from_message(msg) {
        if let Some(domain_id) = tl_peer_to_domain(tl_peer)
            && let Some(session_id) = SessionPeerId::from_bot_api_dialog_id(domain_id.get())
            && let Some(peer) = peers.get(session_id)
            && let Some(name) = peer_display_title(peer)
        {
            names.insert(domain_id, name);
        }
    }
    names
}

fn extract_tl_peers_from_message(
    msg: &tl::enums::Message,
) -> impl Iterator<Item = &tl::enums::Peer> {
    let (peer_id, from_id) = match msg {
        tl::enums::Message::Message(m) => (Some(&m.peer_id), m.from_id.as_ref()),
        tl::enums::Message::Service(s) => (Some(&s.peer_id), s.from_id.as_ref()),
        tl::enums::Message::Empty(_) => (None, None),
    };
    peer_id.into_iter().chain(from_id)
}

fn peer_display_title(peer: &Peer) -> Option<CompactString> {
    match peer {
        Peer::User(u) => match &u.raw {
            tl::enums::User::User(raw) => Some(
                match (raw.first_name.as_deref(), raw.last_name.as_deref()) {
                    (Some(f), Some(l)) if !l.is_empty() => CompactString::from(format!("{f} {l}")),
                    (Some(f), _) if !f.is_empty() => CompactString::from(f),
                    _ => CompactString::from(format!("User {}", raw.id)),
                },
            ),
            tl::enums::User::Empty(_) => None,
        },
        Peer::Group(g) => g.title().map(CompactString::from),
        Peer::Channel(c) => Some(CompactString::from(c.title())),
        Peer::Community(c) => Some(CompactString::from(c.title())),
    }
}

/// Maps a Layer 233 [`tl::enums::Update`] into a typed domain [`TransportUpdate`].
pub fn map_tl_update_to_domain<S: std::hash::BuildHasher>(
    account: AccountId,
    update: &tl::enums::Update,
    sender_names: &HashMap<PeerId, CompactString, S>,
) -> Option<TransportUpdate> {
    match update {
        tl::enums::Update::NewMessage(u) => {
            let dialog = message_dialog_peer(&u.message)?;
            let message = map_tl_message_to_domain(dialog, &u.message, sender_names)?;
            Some(TransportUpdate::NewMessage { account, message })
        }
        tl::enums::Update::NewChannelMessage(u) => {
            let dialog = message_dialog_peer(&u.message)?;
            let message = map_tl_message_to_domain(dialog, &u.message, sender_names)?;
            Some(TransportUpdate::NewMessage { account, message })
        }
        tl::enums::Update::EditMessage(u) => {
            let dialog = message_dialog_peer(&u.message)?;
            let message = map_tl_message_to_domain(dialog, &u.message, sender_names)?;
            Some(TransportUpdate::MessageEdited { account, message })
        }
        tl::enums::Update::EditChannelMessage(u) => {
            let dialog = message_dialog_peer(&u.message)?;
            let message = map_tl_message_to_domain(dialog, &u.message, sender_names)?;
            Some(TransportUpdate::MessageEdited { account, message })
        }
        tl::enums::Update::DeleteMessages(u) => {
            let msg_ids = convert_raw_msg_ids(&u.messages);
            (!msg_ids.is_empty()).then_some(TransportUpdate::MessagesDeleted {
                account,
                peer: None,
                msg_ids,
            })
        }
        tl::enums::Update::DeleteChannelMessages(u) => {
            let peer = PeerId::try_new(-(1_000_000_000_000 + u.channel_id)).ok();
            let msg_ids = convert_raw_msg_ids(&u.messages);
            (!msg_ids.is_empty()).then_some(TransportUpdate::MessagesDeleted {
                account,
                peer,
                msg_ids,
            })
        }
        tl::enums::Update::UserStatus(u) => {
            let peer = PeerId::try_new(u.user_id).ok()?;
            let (is_online, status_unix) = extract_user_status(&u.status);
            Some(TransportUpdate::UserStatus {
                account,
                peer,
                is_online,
                status_unix,
            })
        }
        tl::enums::Update::UserTyping(u) => {
            let peer = PeerId::try_new(u.user_id).ok()?;
            let topic = u
                .top_msg_id
                .and_then(|t| TopicId::try_new(t).ok())
                .unwrap_or(TopicId::NONE);
            Some(TransportUpdate::UserTyping {
                account,
                peer,
                topic,
                action_label: format_send_action(&u.action),
            })
        }
        tl::enums::Update::ChatUserTyping(u) => {
            let peer = PeerId::try_new(-u.chat_id).ok()?;
            Some(TransportUpdate::UserTyping {
                account,
                peer,
                topic: TopicId::NONE,
                action_label: format_send_action(&u.action),
            })
        }
        tl::enums::Update::ChannelUserTyping(u) => {
            let peer = PeerId::try_new(-(1_000_000_000_000 + u.channel_id)).ok()?;
            let topic = u
                .top_msg_id
                .and_then(|t| TopicId::try_new(t).ok())
                .unwrap_or(TopicId::NONE);
            Some(TransportUpdate::UserTyping {
                account,
                peer,
                topic,
                action_label: format_send_action(&u.action),
            })
        }
        _ => None,
    }
}

fn message_dialog_peer(msg: &tl::enums::Message) -> Option<PeerId> {
    match msg {
        tl::enums::Message::Message(m) => tl_peer_to_domain(&m.peer_id),
        tl::enums::Message::Service(s) => tl_peer_to_domain(&s.peer_id),
        tl::enums::Message::Empty(_) => None,
    }
}

fn convert_raw_msg_ids(raw: &[i32]) -> Vec<MsgId> {
    raw.iter()
        .filter_map(|&id| MsgId::try_new(i64::from(id)).ok())
        .collect()
}

fn extract_user_status(status: &tl::enums::UserStatus) -> (bool, i64) {
    match status {
        tl::enums::UserStatus::Online(on) => (true, i64::from(on.expires)),
        tl::enums::UserStatus::Offline(off) => (false, i64::from(off.was_online)),
        _ => (false, 0),
    }
}

fn format_send_action(action: &tl::enums::SendMessageAction) -> Option<CompactString> {
    match action {
        tl::enums::SendMessageAction::SendMessageCancelAction => None,
        tl::enums::SendMessageAction::SendMessageTypingAction => {
            Some(CompactString::const_new("typing..."))
        }
        tl::enums::SendMessageAction::SendMessageRecordAudioAction
        | tl::enums::SendMessageAction::SendMessageUploadAudioAction(_) => {
            Some(CompactString::const_new("recording voice..."))
        }
        tl::enums::SendMessageAction::SendMessageRecordVideoAction
        | tl::enums::SendMessageAction::SendMessageUploadVideoAction(_)
        | tl::enums::SendMessageAction::SendMessageRecordRoundAction
        | tl::enums::SendMessageAction::SendMessageUploadRoundAction(_) => {
            Some(CompactString::const_new("recording video..."))
        }
        tl::enums::SendMessageAction::SendMessageUploadPhotoAction(_) => {
            Some(CompactString::const_new("sending photo..."))
        }
        tl::enums::SendMessageAction::SendMessageUploadDocumentAction(_) => {
            Some(CompactString::const_new("sending file..."))
        }
        tl::enums::SendMessageAction::SendMessageChooseStickerAction => {
            Some(CompactString::const_new("choosing sticker..."))
        }
        _ => Some(CompactString::const_new("typing...")),
    }
}

/// Fetches top dialogs via `client.iter_dialogs()` and converts them into [`TransportDialog`]s.
///
/// # Errors
///
/// Returns [`luxurygram_domain::DomainError`] on `MTProto` RPC failure.
pub(crate) async fn fetch_client_dialogs(
    client: &Client,
    limit: u16,
) -> Result<Vec<TransportDialog>, luxurygram_domain::DomainError> {
    let cap = usize::from(limit.clamp(1, 500));
    let mut iter = client.iter_dialogs().limit(cap);
    let mut out = Vec::with_capacity(cap.min(100));
    while let Some(dialog) = iter
        .next()
        .await
        .map_err(|err| luxurygram_domain::DomainError::from(map_invocation_error(err)))?
    {
        if let Some(mapped) = map_dialog_to_domain(&dialog) {
            out.push(mapped);
        }
    }
    Ok(out)
}

/// Converts a `grammers` [`Dialog`] into a domain [`TransportDialog`].
pub(crate) fn map_dialog_to_domain(dialog: &Dialog) -> Option<TransportDialog> {
    let raw_id = dialog.peer_id().bot_api_dialog_id()?;
    let peer = PeerId::try_new(raw_id).ok()?;
    let title =
        peer_display_title(&dialog.peer).unwrap_or_else(|| CompactString::from(peer.to_string()));
    let username = dialog.peer.username().map(CompactString::from);

    let (is_pinned, is_muted, top_message, unread_count, unread_mentions, folder_ids) =
        match &dialog.raw {
            tl::enums::Dialog::Dialog(d) => {
                let tl::enums::PeerNotifySettings::Settings(ns) = &d.notify_settings;
                let muted = ns.silent.unwrap_or(false) || ns.mute_until.is_some_and(|t| t > 0);
                let folders = d.folder_id.map_or_else(Vec::new, |id| vec![id]);
                (
                    d.pinned,
                    muted,
                    MsgId::try_new(i64::from(d.top_message)).ok(),
                    u32::try_from(d.unread_count).unwrap_or(0),
                    u32::try_from(d.unread_mentions_count).unwrap_or(0),
                    folders,
                )
            }
            tl::enums::Dialog::Folder(f) => {
                let tl::enums::Folder::Folder(folder) = &f.folder;
                (
                    f.pinned,
                    false,
                    MsgId::try_new(i64::from(f.top_message)).ok(),
                    u32::try_from(f.unread_unmuted_messages_count).unwrap_or(0),
                    0,
                    vec![folder.id],
                )
            }
            tl::enums::Dialog::Community(c) => (c.pinned, false, None, 0, 0, Vec::new()),
        };

    let is_online = match &dialog.peer {
        Peer::User(u) => matches!(
            &u.raw,
            tl::enums::User::User(raw)
                if matches!(raw.status, Some(tl::enums::UserStatus::Online(_)))
        ),
        _ => false,
    };

    let admin = match &dialog.peer {
        Peer::Channel(c) if c.raw.creator || c.raw.admin_rights.is_some() => ToggleState::Enabled,
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Chat(ch) if ch.creator || ch.admin_rights.is_some() => {
                ToggleState::Enabled
            }
            tl::enums::Chat::Channel(ch) if ch.creator || ch.admin_rights.is_some() => {
                ToggleState::Enabled
            }
            _ => ToggleState::Disabled,
        },
        _ => ToggleState::Disabled,
    };

    let preview = dialog
        .last_message
        .as_ref()
        .map_or_else(CompactString::default, summarize_dialog_preview);
    let last_message_unix = dialog
        .last_message
        .as_ref()
        .map_or(0, |m| m.date().as_second());
    let top_message_id = top_message.or_else(|| {
        dialog
            .last_message
            .as_ref()
            .and_then(|m| MsgId::try_new(i64::from(m.id())).ok())
    });

    Some(TransportDialog {
        peer,
        topic: TopicId::NONE,
        title,
        username,
        preview,
        last_message_unix,
        top_message_id,
        unread_count,
        unread_mentions,
        is_pinned,
        is_muted,
        is_online,
        admin,
        folder_ids,
    })
}

fn summarize_dialog_preview(msg: &grammers_client::message::Message) -> CompactString {
    let text = msg.text().trim();
    if !text.is_empty() {
        return CompactString::from(text);
    }
    if let tl::enums::Message::Message(raw) = &msg.raw
        && let Some(meta) = extract_media_meta(raw)
    {
        return CompactString::from(format!("[{:?}]", meta.kind));
    }
    CompactString::default()
}

/// Fetches custom dialog folder filters (`messages.getDialogFilters`).
///
/// # Errors
///
/// Returns [`luxurygram_domain::DomainError`] on `MTProto` RPC failure.
pub(crate) async fn fetch_client_folders(
    client: &Client,
) -> Result<Vec<FolderSpec>, luxurygram_domain::DomainError> {
    let res = client
        .invoke(&tl::functions::messages::GetDialogFilters {})
        .await
        .map_err(|err| luxurygram_domain::DomainError::from(map_invocation_error(err)))?;
    let tl::enums::messages::DialogFilters::Filters(filters) = res;
    Ok(decode_dialog_filters(filters.filters))
}

/// Converts raw TL [`tl::enums::DialogFilter`] entries into [`FolderSpec`] records.
pub(crate) fn decode_dialog_filters(filters: Vec<tl::enums::DialogFilter>) -> Vec<FolderSpec> {
    filters
        .into_iter()
        .map(|item| match item {
            tl::enums::DialogFilter::Default => FolderSpec {
                id: 0,
                title: CompactString::const_new("All Chats"),
                icon: FolderIcon::All,
                unread_count: 0,
                include_peers: Vec::new(),
                exclude_peers: Vec::new(),
            },
            tl::enums::DialogFilter::Filter(f) => {
                let icon = infer_folder_icon(&f);
                let tl::enums::TextWithEntities::Entities(title) = f.title;
                FolderSpec {
                    id: f.id,
                    title: CompactString::from(title.text.as_str()),
                    icon,
                    unread_count: 0,
                    include_peers: f
                        .include_peers
                        .iter()
                        .filter_map(input_peer_to_domain)
                        .collect(),
                    exclude_peers: f
                        .exclude_peers
                        .iter()
                        .filter_map(input_peer_to_domain)
                        .collect(),
                }
            }
            tl::enums::DialogFilter::Chatlist(c) => {
                let tl::enums::TextWithEntities::Entities(title) = c.title;
                FolderSpec {
                    id: c.id,
                    title: CompactString::from(title.text.as_str()),
                    icon: FolderIcon::Groups,
                    unread_count: 0,
                    include_peers: c
                        .include_peers
                        .iter()
                        .filter_map(input_peer_to_domain)
                        .collect(),
                    exclude_peers: Vec::new(),
                }
            }
        })
        .collect()
}

fn infer_folder_icon(f: &tl::types::DialogFilter) -> FolderIcon {
    if let Some(emoji) = f.emoticon.as_deref().filter(|s| !s.is_empty()) {
        return match emoji {
            "👤" => FolderIcon::Contacts,
            "👥" => FolderIcon::Groups,
            "📢" => FolderIcon::Channels,
            "🤖" => FolderIcon::Bots,
            "💬" => FolderIcon::Unread,
            other => {
                let code = other.chars().next().map_or(1, u32::from);
                FolderIcon::Custom(code)
            }
        };
    }
    if f.exclude_read {
        FolderIcon::Unread
    } else if f.contacts && !f.groups && !f.broadcasts && !f.bots {
        FolderIcon::Contacts
    } else if f.groups && !f.contacts && !f.broadcasts && !f.bots {
        FolderIcon::Groups
    } else if f.broadcasts && !f.contacts && !f.groups && !f.bots {
        FolderIcon::Channels
    } else if f.bots && !f.contacts && !f.groups && !f.broadcasts {
        FolderIcon::Bots
    } else {
        FolderIcon::All
    }
}

fn input_peer_to_domain(peer: &tl::enums::InputPeer) -> Option<PeerId> {
    match peer {
        tl::enums::InputPeer::User(u) => PeerId::try_new(u.user_id).ok(),
        tl::enums::InputPeer::UserFromMessage(u) => PeerId::try_new(u.user_id).ok(),
        tl::enums::InputPeer::Chat(c) => PeerId::try_new(-c.chat_id).ok(),
        tl::enums::InputPeer::Channel(ch) => {
            PeerId::try_new(-(1_000_000_000_000 + ch.channel_id)).ok()
        }
        tl::enums::InputPeer::ChannelFromMessage(ch) => {
            PeerId::try_new(-(1_000_000_000_000 + ch.channel_id)).ok()
        }
        _ => None,
    }
}
