//! `LuxuryMtprotoAdapter` (`TransportPort`), Ghost-safe RPC helpers, `FloodWait` handling, and session bridge.

use core::fmt;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use compact_str::CompactString;
use grammers_client::Client;
use grammers_client::client::{LoginToken, PasswordToken, SignInError};
use grammers_mtsender::{InvocationError, RpcError, SenderPool, SenderPoolHandle};
use grammers_session::Session;
use grammers_session::SessionData;
use grammers_session::types::{
    DcOption, PeerId as SessionPeerId, PeerInfo, PeerRef, UpdateState, UpdatesState,
};
use grammers_tl_types as tl;
use luxurygram_domain::ports::{BoxFuture, SessionBlob, SessionVaultPort, TransportPort};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, AuthState, DcCluster, DcId, DomainError,
    EntityKind, EntitySpan, FolderSpec, ForwardAttribution, FullMsgId, MediaDownloadOutput,
    MessageRecord, MsgFlags, MsgId, PeerId, PeerKind, ProxyConfig, ReactionCount,
    SendSoundOverride, SessionKeyId, ToggleState, TopicId, TransportDialog,
    TransportTransferProgress, TransportUpdate, WsTransportMode,
};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing::{info, warn};
use zeroize::Zeroizing;

use crate::MtprotoError;
use crate::client_ops::{
    build_edit_message_request, build_forward_messages_request, build_update_status_offline,
    extract_forwarded_msg_ids, extract_sent_msg_id, group_ids_by_peer, input_peer_to_channel,
    next_random_id, next_random_ids,
};
use crate::config::{
    Environment, MTPROTO_PORT, MtprotoConfig, SpeedBoostMode, TransferTuning, builtin_dc_endpoints,
    is_supported_dc, select_dc_ip,
};
use crate::media_ops::{
    download_message_media, extract_media_meta, fetch_peer_avatar_bytes, upload_and_send_media,
};
use crate::proxy::{
    ProxyProbeResult, format_redacted_proxy, probe_proxy_rtt_ms, validate_proxy_config,
};
use crate::updates_pump::{
    SessionSubscriberList, fetch_client_dialogs, fetch_client_folders, spawn_updates_pump,
};
use crate::vmess_vless::{
    LoopbackBridgeHandle, resolve_bridge_upstream, start_loopback_proxy_bridge,
};
use crate::ws_transport::{
    RouteTransport, TcpProbeOffered, WS_HANDSHAKE_TIMEOUT_MS, WsGateContext, WsKey, WsLog,
    WsRejectKind, WsRouteTable, ensure_rustls_ring_provider, probe_ws_dc_rtt_ms, ws_allowed,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SerializableSessionSnapshot {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<(SessionPeerId, PeerInfo)>,
    updates_state: UpdatesState,
}

impl From<&SessionData> for SerializableSessionSnapshot {
    fn from(data: &SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data
                .peer_infos
                .iter()
                .map(|(&k, v)| (k, v.clone()))
                .collect(),
            updates_state: data.updates_state.clone(),
        }
    }
}

impl From<SerializableSessionSnapshot> for SessionData {
    fn from(snap: SerializableSessionSnapshot) -> Self {
        Self {
            home_dc: snap.home_dc,
            dc_options: snap.dc_options.into_iter().map(|d| (d.id, d)).collect(),
            peer_infos: snap.peer_infos.into_iter().collect(),
            updates_state: snap.updates_state,
        }
    }
}

/// Pure-Rust `grammers_session::Session` adapter backed by in-memory state + [`SessionVaultPort`].
///
/// Never pulls `libsql` or C SQLite (`grammers-session` uses `default-features = false`).
pub struct VaultBackedSession {
    key_id: SessionKeyId,
    data: Mutex<SessionData>,
    vault: Option<Arc<dyn SessionVaultPort>>,
}

impl fmt::Debug for VaultBackedSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let home_dc = self.data.lock().home_dc;
        f.debug_struct("VaultBackedSession")
            .field("key_id", &self.key_id)
            .field("home_dc", &home_dc)
            .field("has_vault", &self.vault.is_some())
            .finish()
    }
}

impl VaultBackedSession {
    /// Creates an in-memory session seeded with built-in DC options for `env`.
    pub fn new(
        key_id: SessionKeyId,
        env: Environment,
        vault: Option<Arc<dyn SessionVaultPort>>,
    ) -> Self {
        let mut data = SessionData::default();
        if env == Environment::Test {
            data.dc_options.clear();
            for ep in builtin_dc_endpoints(Environment::Test, DcCluster::Main) {
                if let (Some(ipv4), Some(ipv6)) = (ep.ipv4, ep.ipv6) {
                    let id = i32::from(ep.dc.get());
                    data.dc_options.insert(
                        id,
                        DcOption {
                            id,
                            ipv4,
                            ipv6,
                            auth_key: None,
                        },
                    );
                }
            }
        }
        Self {
            key_id,
            data: Mutex::new(data),
            vault,
        }
    }

    /// Serializes session state into an opaque domain [`SessionBlob`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::Session`] if JSON serialization fails or `home_dc` is out of range.
    pub fn export_blob(&self) -> Result<SessionBlob, MtprotoError> {
        let guard = self.data.lock();
        let raw_dc = u16::try_from(guard.home_dc)
            .ok()
            .and_then(|v| DcId::try_new(v).ok())
            .unwrap_or(DcId::DC1);
        let snapshot = SerializableSessionSnapshot::from(&*guard);
        drop(guard);

        let bytes =
            serde_json::to_vec(&snapshot).map_err(|err| MtprotoError::Session(err.to_string()))?;
        Ok(SessionBlob {
            key_id: self.key_id.clone(),
            home_dc: raw_dc,
            payload: Bytes::from(bytes),
        })
    }

    /// Restores a [`VaultBackedSession`] from a persisted [`SessionBlob`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::Session`] if `blob.payload` cannot be decoded.
    pub fn from_blob(
        blob: &SessionBlob,
        vault: Option<Arc<dyn SessionVaultPort>>,
    ) -> Result<Self, MtprotoError> {
        let snap: SerializableSessionSnapshot = serde_json::from_slice(&blob.payload)
            .map_err(|err| MtprotoError::Session(err.to_string()))?;
        Ok(Self {
            key_id: blob.key_id.clone(),
            data: Mutex::new(SessionData::from(snap)),
            vault,
        })
    }

    async fn flush_to_vault(&self) -> Result<(), MtprotoError> {
        let Some(vault) = &self.vault else {
            return Ok(());
        };
        let blob = self.export_blob()?;
        vault
            .save_session(blob)
            .await
            .map_err(|err| MtprotoError::Session(err.to_string()))
    }
}

impl Session for VaultBackedSession {
    type Error = MtprotoError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.data.lock().home_dc)
    }

    fn set_home_dc_id(
        &self,
        dc_id: i32,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.data.lock().home_dc = dc_id;
            self.flush_to_vault().await
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.data.lock().dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(
        &self,
        dc_option: &DcOption,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        let opt = dc_option.clone();
        Box::pin(async move {
            self.data.lock().dc_options.insert(opt.id, opt);
            self.flush_to_vault().await
        })
    }

    fn peer(
        &self,
        peer: SessionPeerId,
    ) -> grammers_session::BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move { Ok(self.data.lock().peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(
        &self,
        peer: PeerInfo,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            {
                let mut guard = self.data.lock();
                guard
                    .peer_infos
                    .entry(peer.id())
                    .or_insert_with(|| peer.clone())
                    .extend_info(&peer);
            }
            self.flush_to_vault().await
        })
    }

    fn updates_state(&self) -> grammers_session::BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move { Ok(self.data.lock().updates_state.clone()) })
    }

    fn set_update_state(
        &self,
        update: UpdateState,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            {
                let mut guard = self.data.lock();
                match update {
                    UpdateState::All(all) => guard.updates_state = all,
                    UpdateState::Primary { pts, date, seq } => {
                        guard.updates_state.pts = pts;
                        guard.updates_state.date = date;
                        guard.updates_state.seq = seq;
                    }
                    UpdateState::Secondary { qts } => guard.updates_state.qts = qts,
                    UpdateState::Channel { id, pts } => {
                        guard.updates_state.channels.retain(|c| c.id != id);
                        guard
                            .updates_state
                            .channels
                            .push(grammers_session::types::ChannelState { id, pts });
                    }
                }
            }
            self.flush_to_vault().await
        })
    }
}

/// View-counter increment control enforcing Ghost Mode `getMessagesViews(increment=false)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant Ghost Mode flag replacing bool parameter"
)]
pub enum ViewCountMode {
    /// Pass `increment = false` so reading channel posts leaves no view impression.
    #[default]
    SuppressIncrement,
    /// Pass `increment = true` to record view impressions normally.
    AllowIncrement,
}

/// Parameters controlling outgoing `messages.sendMessage` generation (silent, scheduled, topic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendMessageOptions {
    /// Forum topic root ID (`TopicId::NONE` for standard chats).
    pub topic: TopicId,
    /// Optional reply target message ID.
    pub reply_to: Option<MsgId>,
    /// Optional scheduled delivery timestamp for Ghost `UseScheduledMessages`.
    pub schedule_date_unix: Option<i32>,
    /// Explicit silent / sound override (`SendWithoutSound` vs `SendWithSound`).
    pub sound: SendSoundOverride,
    /// Whether to suppress web page link previews (`no_webpage`).
    pub disable_webpage_preview: ToggleState,
    /// Whether to clear chat input draft after send (`clear_draft`).
    pub clear_draft: ToggleState,
}

impl Default for SendMessageOptions {
    fn default() -> Self {
        Self {
            topic: TopicId::NONE,
            reply_to: None,
            schedule_date_unix: None,
            sound: SendSoundOverride::UseDefault,
            disable_webpage_preview: ToggleState::Disabled,
            clear_draft: ToggleState::Disabled,
        }
    }
}

/// Computed per-transfer concurrency and buffer plan reflecting [`SpeedBoostMode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaTransferPlan {
    /// Active sessions per DC (`8` standard, `16` boosted).
    pub sessions_per_dc: usize,
    /// Download chunk size (`128 KiB`).
    pub download_chunk_bytes: usize,
    /// Per-session download inflight buffer (`2 MiB` or `4 MiB`).
    pub download_inflight_bytes: usize,
    /// Selected upload part size (`32..=512 KiB`).
    pub upload_chunk_bytes: usize,
    /// Per-session upload inflight budget (`1 MiB` or `2 MiB`).
    pub upload_inflight_bytes: usize,
}

impl MediaTransferPlan {
    /// Derives a [`MediaTransferPlan`] for a payload of `file_size_bytes`.
    pub const fn from_tuning(tuning: &TransferTuning, file_size_bytes: u64) -> Self {
        Self {
            sessions_per_dc: tuning.sessions_per_dc,
            download_chunk_bytes: tuning.download_chunk_bytes,
            download_inflight_bytes: tuning.download_inflight_bytes,
            upload_chunk_bytes: tuning.recommended_upload_chunk_bytes(file_size_bytes),
            upload_inflight_bytes: tuning.upload_inflight_bytes,
        }
    }
}

/// Interpreted Telegram RPC error classification.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MtprotoRpcAction {
    /// Server requested a temporary wait before retrying (`FLOOD_WAIT_N`, `SLOWMODE_WAIT_N`).
    RetryAfterSecs(u32),
    /// Home/target DC migration required (`PHONE_MIGRATE_X`, `FILE_MIGRATE_X`, `USER_MIGRATE_X`).
    MigrateDc(DcId),
    /// Cloud 2FA password is required (`SESSION_PASSWORD_NEEDED`).
    PasswordRequired,
    /// Authorization key missing, revoked, or deactivated.
    Unauthorized,
    /// Account frozen on server (`FROZEN_*`).
    AccountFrozen,
    /// Target peer or message ID does not exist on server (`MESSAGE_ID_INVALID`).
    InvalidTarget,
    /// Other server RPC rejection.
    Other {
        /// Numeric HTTP-like error code.
        code: i32,
        /// Telegram ASCII error name.
        name: CompactString,
    },
}

/// Classifies a `grammers` [`RpcError`] into an actionable [`MtprotoRpcAction`].
pub fn classify_rpc_error(err: &RpcError) -> MtprotoRpcAction {
    if err.name == "FLOOD_WAIT" || err.name == "FLOOD_PREMIUM_WAIT" || err.name == "SLOWMODE_WAIT" {
        return MtprotoRpcAction::RetryAfterSecs(err.value.unwrap_or(1).max(1));
    }
    if (err.name == "PHONE_MIGRATE"
        || err.name == "USER_MIGRATE"
        || err.name == "FILE_MIGRATE"
        || err.name == "NETWORK_MIGRATE"
        || err.name == "STATS_MIGRATE")
        && let Some(raw_dc) = err.value.and_then(|v| u16::try_from(v).ok())
        && let Ok(dc) = DcId::try_new(raw_dc)
    {
        return MtprotoRpcAction::MigrateDc(dc);
    }
    if err.name == "SESSION_PASSWORD_NEEDED" {
        return MtprotoRpcAction::PasswordRequired;
    }
    if err.name == "AUTH_KEY_UNREGISTERED"
        || err.name == "AUTH_KEY_INVALID"
        || err.name == "SESSION_REVOKED"
        || err.name == "SESSION_EXPIRED"
        || err.name == "USER_DEACTIVATED"
        || err.code == 401
    {
        return MtprotoRpcAction::Unauthorized;
    }
    if err.name.starts_with("FROZEN_") {
        return MtprotoRpcAction::AccountFrozen;
    }
    if err.name == "MESSAGE_ID_INVALID" || err.name == "PEER_ID_INVALID" {
        return MtprotoRpcAction::InvalidTarget;
    }
    MtprotoRpcAction::Other {
        code: err.code,
        name: CompactString::from(err.name.as_str()),
    }
}

/// Maps any `grammers` [`InvocationError`] into [`MtprotoError`].
pub fn map_invocation_error(err: InvocationError) -> MtprotoError {
    match err {
        InvocationError::Rpc(rpc) => match classify_rpc_error(&rpc) {
            MtprotoRpcAction::RetryAfterSecs(seconds) => MtprotoError::FloodWait { seconds },
            _ => MtprotoError::Rpc {
                code: rpc.code,
                name: rpc.name,
            },
        },
        InvocationError::Io(io_err) => MtprotoError::Io(io_err),
        other => MtprotoError::Transport(other.to_string()),
    }
}

/// Result of decoding an `auth.LoginToken` response.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum QrLoginOutcome {
    /// New QR token URI ready for matrix rendering (`tg://login?token=...`).
    Token {
        /// `tg://login?token=...` URL.
        login_url: String,
        /// Server expiration Unix timestamp.
        expires_at_unix: i64,
    },
    /// Server requested migrating QR import onto `dc_id` with `token`.
    MigrateDc {
        /// Target datacenter ID.
        dc_id: DcId,
        /// Raw login token bytes.
        token: Vec<u8>,
    },
    /// QR token was scanned and signed in as `account`.
    Authorized {
        /// Authenticated Telegram user ID.
        account: AccountId,
    },
}

/// Builds `auth.exportLoginToken` without embedding hardcoded credentials.
pub fn build_export_login_token_request(
    api_id: i32,
    api_hash: &str,
    except_ids: Vec<i64>,
) -> tl::functions::auth::ExportLoginToken {
    tl::functions::auth::ExportLoginToken {
        api_id,
        api_hash: api_hash.to_owned(),
        except_ids,
    }
}

/// Maps `tl::enums::auth::LoginToken` into [`QrLoginOutcome`].
///
/// # Errors
///
/// Returns [`MtprotoError::Transport`] if Telegram returned an invalid migration DC or user ID.
pub fn decode_login_token_response(
    response: tl::enums::auth::LoginToken,
) -> Result<QrLoginOutcome, MtprotoError> {
    match response {
        tl::enums::auth::LoginToken::Token(tok) => {
            let b64 = encode_base64url_nopad(&tok.token);
            Ok(QrLoginOutcome::Token {
                login_url: format!("tg://login?token={b64}"),
                expires_at_unix: i64::from(tok.expires),
            })
        }
        tl::enums::auth::LoginToken::MigrateTo(mig) => {
            let dc_u16 = u16::try_from(mig.dc_id)
                .map_err(|_| MtprotoError::Transport("negative migrate DC ID".into()))?;
            let dc_id =
                DcId::try_new(dc_u16).map_err(|err| MtprotoError::Transport(err.to_string()))?;
            Ok(QrLoginOutcome::MigrateDc {
                dc_id,
                token: mig.token,
            })
        }
        tl::enums::auth::LoginToken::Success(ok) => match ok.authorization {
            tl::enums::auth::Authorization::Authorization(auth) => {
                let raw_uid = auth.user.id();
                let account = AccountId::try_new(raw_uid)
                    .map_err(|err| MtprotoError::Transport(err.to_string()))?;
                Ok(QrLoginOutcome::Authorized { account })
            }
            tl::enums::auth::Authorization::SignUpRequired(_) => Err(MtprotoError::Rpc {
                code: 400,
                name: "SIGN_UP_REQUIRED".to_owned(),
            }),
        },
    }
}

/// Builds Ghost-Mode-aware `messages.getMessagesViews`.
///
/// Always forces `increment: false` when `mode` is [`ViewCountMode::SuppressIncrement`].
pub fn build_get_messages_views_request(
    peer: tl::enums::InputPeer,
    msg_ids: Vec<i32>,
    mode: ViewCountMode,
) -> tl::functions::messages::GetMessagesViews {
    tl::functions::messages::GetMessagesViews {
        peer,
        id: msg_ids,
        increment: matches!(mode, ViewCountMode::AllowIncrement),
    }
}

/// Builds a `messages.sendMessage` TL call honoring silent send, scheduled send, and forum topic.
pub fn build_send_message_request(
    peer: tl::enums::InputPeer,
    message: String,
    random_id: i64,
    opts: &SendMessageOptions,
) -> tl::functions::messages::SendMessage {
    let silent = matches!(opts.sound, SendSoundOverride::ForceSilent);
    let reply_to_msg_id = opts
        .reply_to
        .and_then(|id| i32::try_from(id.get()).ok())
        .filter(|&id| id > 0);
    let top_msg_id = if opts.topic == TopicId::NONE {
        None
    } else {
        Some(opts.topic.get())
    };
    let reply_to = reply_to_msg_id.or(top_msg_id).map(|primary| {
        tl::types::InputReplyToMessage {
            reply_to_msg_id: reply_to_msg_id.unwrap_or(primary),
            top_msg_id,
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

    tl::functions::messages::SendMessage {
        no_webpage: opts.disable_webpage_preview.is_enabled(),
        silent,
        background: false,
        clear_draft: opts.clear_draft.is_enabled(),
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer,
        reply_to,
        message,
        random_id,
        reply_markup: None,
        entities: None,
        schedule_date: opts.schedule_date_unix,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
        rich_message: None,
    }
}

/// Converts Telegram UTF-16 entity offsets (`offset`, `length`) into safe UTF-8 byte bounds.
pub fn utf16_range_to_utf8_bytes(
    text: &str,
    utf16_offset: i32,
    utf16_len: i32,
) -> Option<(usize, usize)> {
    if utf16_offset < 0 || utf16_len <= 0 {
        return None;
    }
    let target_start = usize::try_from(utf16_offset).ok()?;
    let target_end = target_start.checked_add(usize::try_from(utf16_len).ok()?)?;

    let mut cur_utf16 = 0_usize;
    let mut byte_start = None;
    let mut byte_end = None;

    for (byte_idx, ch) in text.char_indices() {
        if cur_utf16 == target_start && byte_start.is_none() {
            byte_start = Some(byte_idx);
        }
        cur_utf16 += ch.len_utf16();
        if cur_utf16 >= target_end && byte_start.is_some() {
            byte_end = Some(byte_idx + ch.len_utf8());
            break;
        }
    }

    if target_start == target_end && cur_utf16 == target_start {
        byte_start = Some(text.len());
    }

    match (byte_start, byte_end) {
        (Some(s), Some(e)) if s <= e && e <= text.len() => Some((s, e)),
        _ => None,
    }
}

/// Maps a Layer 233 [`tl::enums::Message`] into a domain [`MessageRecord`].
pub fn map_tl_message_to_domain<S: std::hash::BuildHasher>(
    dialog: PeerId,
    raw: &tl::enums::Message,
    sender_names: &HashMap<PeerId, CompactString, S>,
) -> Option<MessageRecord> {
    match raw {
        tl::enums::Message::Empty(_) => None,
        tl::enums::Message::Service(svc) => {
            let msg_id = MsgId::try_new(i64::from(svc.id)).ok()?;
            let sender = svc
                .from_id
                .as_ref()
                .and_then(tl_peer_to_domain)
                .unwrap_or(dialog);
            let sender_name = sender_names
                .get(&sender)
                .cloned()
                .unwrap_or_else(|| CompactString::from(sender.to_string()));
            let mut flags = MsgFlags::SERVICE;
            if svc.out {
                flags.insert(MsgFlags::OUTGOING);
            }
            if svc.silent {
                flags.insert(MsgFlags::SILENT);
            }
            Some(MessageRecord {
                id: FullMsgId::new(dialog, msg_id),
                topic: extract_topic_id(svc.reply_to.as_ref()),
                sender,
                sender_name,
                reply_to: extract_reply_msg_id(svc.reply_to.as_ref()),
                date_unix: i64::from(svc.date),
                edit_date_unix: None,
                flags,
                text: CompactString::const_new("[service message]"),
                entities: SmallVec::new(),
                reactions: map_reactions(svc.reactions.as_ref()),
                media: None,
            })
        }
        tl::enums::Message::Message(msg) => {
            let msg_id = MsgId::try_new(i64::from(msg.id)).ok()?;
            let sender = msg
                .from_id
                .as_ref()
                .and_then(tl_peer_to_domain)
                .unwrap_or(dialog);
            let sender_name = sender_names
                .get(&sender)
                .cloned()
                .unwrap_or_else(|| CompactString::from(sender.to_string()));

            let mut flags = MsgFlags::empty();
            if msg.out {
                flags.insert(MsgFlags::OUTGOING);
            }
            if msg.edit_date.is_some() && !msg.edit_hide {
                flags.insert(MsgFlags::EDITED);
            }
            if msg.silent {
                flags.insert(MsgFlags::SILENT);
            }
            if msg.media.is_some() {
                flags.insert(MsgFlags::HAS_MEDIA);
            }
            if msg.ttl_period.is_some_and(|ttl| ttl > 0) {
                flags.insert(MsgFlags::VIEW_ONCE);
            }
            if msg.pinned {
                flags.insert(MsgFlags::PINNED);
            }
            if msg.from_scheduled {
                flags.insert(MsgFlags::SCHEDULED);
            }

            let entities = msg
                .entities
                .as_deref()
                .map(|slice| map_entities(&msg.message, slice))
                .unwrap_or_default();

            Some(MessageRecord {
                id: FullMsgId::new(dialog, msg_id),
                topic: extract_topic_id(msg.reply_to.as_ref()),
                sender,
                sender_name,
                reply_to: extract_reply_msg_id(msg.reply_to.as_ref()),
                date_unix: i64::from(msg.date),
                edit_date_unix: msg.edit_date.map(i64::from),
                flags,
                text: CompactString::from(msg.message.as_str()),
                entities,
                reactions: map_reactions(msg.reactions.as_ref()),
                media: extract_media_meta(msg),
            })
        }
    }
}

pub(crate) fn tl_peer_to_domain(peer: &tl::enums::Peer) -> Option<PeerId> {
    match peer {
        tl::enums::Peer::User(u) => PeerId::try_new(u.user_id).ok(),
        tl::enums::Peer::Chat(c) => PeerId::try_new(-c.chat_id).ok(),
        tl::enums::Peer::Channel(ch) => PeerId::try_new(-(1_000_000_000_000 + ch.channel_id)).ok(),
    }
}

fn extract_topic_id(header: Option<&tl::enums::MessageReplyHeader>) -> TopicId {
    let Some(tl::enums::MessageReplyHeader::Header(h)) = header else {
        return TopicId::NONE;
    };
    if !h.forum_topic {
        return TopicId::NONE;
    }
    h.reply_to_top_id
        .or(h.reply_to_msg_id)
        .and_then(|raw| TopicId::try_new(raw).ok())
        .unwrap_or(TopicId::NONE)
}

fn extract_reply_msg_id(header: Option<&tl::enums::MessageReplyHeader>) -> Option<MsgId> {
    let tl::enums::MessageReplyHeader::Header(h) = header? else {
        return None;
    };
    h.reply_to_msg_id
        .and_then(|id| MsgId::try_new(i64::from(id)).ok())
}

fn map_entities(
    text: &str,
    raw_entities: &[tl::enums::MessageEntity],
) -> SmallVec<[EntitySpan; 4]> {
    let mut out = SmallVec::new();
    for entity in raw_entities {
        let mapped = match entity {
            tl::enums::MessageEntity::Bold(e) => Some((e.offset, e.length, EntityKind::Bold, None)),
            tl::enums::MessageEntity::Italic(e) => {
                Some((e.offset, e.length, EntityKind::Italic, None))
            }
            tl::enums::MessageEntity::Underline(e) => {
                Some((e.offset, e.length, EntityKind::Underline, None))
            }
            tl::enums::MessageEntity::Strike(e) => {
                Some((e.offset, e.length, EntityKind::Strike, None))
            }
            tl::enums::MessageEntity::Spoiler(e) => {
                Some((e.offset, e.length, EntityKind::Spoiler, None))
            }
            tl::enums::MessageEntity::Code(e) => Some((e.offset, e.length, EntityKind::Code, None)),
            tl::enums::MessageEntity::Pre(e) => Some((
                e.offset,
                e.length,
                EntityKind::Pre,
                (!e.language.is_empty()).then(|| CompactString::from(e.language.as_str())),
            )),
            tl::enums::MessageEntity::Blockquote(e) => {
                let kind = if e.collapsed {
                    EntityKind::CollapsibleBlockquote
                } else {
                    EntityKind::Blockquote
                };
                Some((e.offset, e.length, kind, None))
            }
            tl::enums::MessageEntity::Url(e) => Some((e.offset, e.length, EntityKind::Url, None)),
            tl::enums::MessageEntity::TextUrl(e) => Some((
                e.offset,
                e.length,
                EntityKind::TextUrl,
                Some(CompactString::from(e.url.as_str())),
            )),
            tl::enums::MessageEntity::Mention(e) => {
                Some((e.offset, e.length, EntityKind::Mention, None))
            }
            tl::enums::MessageEntity::MentionName(e) => Some((
                e.offset,
                e.length,
                EntityKind::MentionName,
                Some(CompactString::from(e.user_id.to_string())),
            )),
            tl::enums::MessageEntity::CustomEmoji(e) => Some((
                e.offset,
                e.length,
                EntityKind::CustomEmoji,
                Some(CompactString::from(e.document_id.to_string())),
            )),
            tl::enums::MessageEntity::FormattedDate(e) => Some((
                e.offset,
                e.length,
                EntityKind::FormattedDate,
                Some(CompactString::from(e.date.to_string())),
            )),
            _ => None,
        };
        if let Some((off, len, kind, payload)) = mapped
            && let Some((start, end)) = utf16_range_to_utf8_bytes(text, off, len)
        {
            out.push(EntitySpan {
                start,
                end,
                kind,
                payload,
            });
        }
    }
    out.sort_by_key(|span: &EntitySpan| (span.start, span.end));
    out
}

fn map_reactions(raw: Option<&tl::enums::MessageReactions>) -> SmallVec<[ReactionCount; 4]> {
    let Some(tl::enums::MessageReactions::Reactions(r)) = raw else {
        return SmallVec::new();
    };
    let mut out = SmallVec::new();
    for item in &r.results {
        let tl::enums::ReactionCount::Count(c) = item;
        let emoji = match &c.reaction {
            tl::enums::Reaction::Emoji(e) => CompactString::from(e.emoticon.as_str()),
            tl::enums::Reaction::CustomEmoji(ce) => {
                CompactString::from(format!("custom:{}", ce.document_id))
            }
            tl::enums::Reaction::Paid => CompactString::const_new("⭐"),
            tl::enums::Reaction::Empty => continue,
        };
        out.push(ReactionCount {
            emoji,
            count: u32::try_from(c.count).unwrap_or(0),
            chosen_by_me: c.chosen_order.is_some(),
        });
    }
    out
}

struct ActiveClientEntry {
    client: Client,
    pool_handle: SenderPoolHandle,
    runner_task: JoinHandle<()>,
    updates_task: JoinHandle<()>,
}

impl ActiveClientEntry {
    fn shutdown(self) {
        let _ = self.pool_handle.quit();
        self.runner_task.abort();
        self.updates_task.abort();
    }
}

/// Primary `MTProto` Layer 233 + WebSocket + Proxy adapter implementing [`TransportPort`].
pub struct LuxuryMtprotoAdapter {
    config: RwLock<MtprotoConfig>,
    vault: Option<Arc<dyn SessionVaultPort>>,
    route_table: Arc<WsRouteTable>,
    ws_log: Arc<WsLog>,
    account_powers: RwLock<HashMap<AccountId, AccountNetworkPower>>,
    sessions: RwLock<HashMap<SessionKeyId, Arc<VaultBackedSession>>>,
    account_sessions: RwLock<HashMap<AccountId, SessionKeyId>>,
    session_accounts: Arc<RwLock<HashMap<SessionKeyId, AccountId>>>,
    update_subscribers: RwLock<HashMap<SessionKeyId, SessionSubscriberList>>,
    global_receive_only: RwLock<ToggleState>,
    account_receive_only: RwLock<HashMap<AccountId, ToggleState>>,
    active_loopback_bridge: RwLock<Option<LoopbackBridgeHandle>>,
    clients: RwLock<HashMap<SessionKeyId, ActiveClientEntry>>,
    pending_logins: RwLock<HashMap<SessionKeyId, Arc<LoginToken>>>,
    pending_passwords: RwLock<HashMap<SessionKeyId, PasswordToken>>,
}

impl fmt::Debug for LuxuryMtprotoAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cfg = self.config.read();
        let client_count = self.clients.read().len();
        let account_count = self.account_powers.read().len();
        let pending_login_count = self.pending_logins.read().len();
        let receive_only = *self.global_receive_only.read();
        let has_bridge = self.active_loopback_bridge.read().is_some();
        f.debug_struct("LuxuryMtprotoAdapter")
            .field("environment", &cfg.environment)
            .field("ws_mode", &cfg.ws_mode)
            .field("proxy", &format_redacted_proxy(&cfg.proxy))
            .field("speed_boost", &cfg.speed_boost)
            .field("receive_only_global", &receive_only)
            .field("loopback_bridge_active", &has_bridge)
            .field("active_clients", &client_count)
            .field("tracked_accounts", &account_count)
            .field("pending_logins", &pending_login_count)
            .finish_non_exhaustive()
    }
}

impl LuxuryMtprotoAdapter {
    /// Creates a new [`LuxuryMtprotoAdapter`] using `config` with an optional [`SessionVaultPort`].
    pub fn new(config: MtprotoConfig, vault: Option<Arc<dyn SessionVaultPort>>) -> Self {
        ensure_rustls_ring_provider();
        Self {
            config: RwLock::new(config),
            vault,
            route_table: Arc::new(WsRouteTable::new()),
            ws_log: Arc::new(WsLog::new()),
            account_powers: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            account_sessions: RwLock::new(HashMap::new()),
            session_accounts: Arc::new(RwLock::new(HashMap::new())),
            update_subscribers: RwLock::new(HashMap::new()),
            global_receive_only: RwLock::new(ToggleState::Disabled),
            account_receive_only: RwLock::new(HashMap::new()),
            active_loopback_bridge: RwLock::new(None),
            clients: RwLock::new(HashMap::new()),
            pending_logins: RwLock::new(HashMap::new()),
            pending_passwords: RwLock::new(HashMap::new()),
        }
    }

    /// Returns a shared handle to the built-in WebSocket route table.
    pub fn route_table(&self) -> &Arc<WsRouteTable> {
        &self.route_table
    }

    /// Returns a shared handle to the bounded 200-entry WebSocket diagnostics ring buffer.
    pub fn ws_log(&self) -> &Arc<WsLog> {
        &self.ws_log
    }

    /// Updates multi-account network power (`Online` vs `PoweredOff`), tearing down active pools
    /// immediately when an account is switched to [`AccountNetworkPower::PoweredOff`].
    pub fn set_account_network_power(&self, account: AccountId, power: AccountNetworkPower) {
        self.account_powers.write().insert(account, power);
        if power == AccountNetworkPower::PoweredOff
            && let Some(key) = self.account_sessions.read().get(&account).cloned()
            && let Some(entry) = self.clients.write().remove(&key)
        {
            info!(
                account_id = account.get(),
                "disconnecting powered-off account pool"
            );
            entry.shutdown();
        }
    }

    /// Returns current [`AccountNetworkPower`] for `account` (defaults to `Online`).
    pub fn account_network_power(&self, account: AccountId) -> AccountNetworkPower {
        self.account_powers
            .read()
            .get(&account)
            .copied()
            .unwrap_or(AccountNetworkPower::Online)
    }

    /// Live-toggles `networkSpeedBoost` (`8 -> 16` DC sessions, `512 KiB` uploads >= `1 MiB`)
    /// without restarting running connections.
    pub fn set_network_speed_boost(&self, mode: SpeedBoostMode) {
        self.config.write().speed_boost = mode;
    }

    /// Computes active media transfer tuning parameters.
    pub fn transfer_tuning(&self) -> TransferTuning {
        self.config.read().transfer_tuning()
    }

    /// Returns an error if `account` is currently [`AccountNetworkPower::PoweredOff`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::AccountPoweredOff`] when powered off.
    pub fn ensure_account_online(&self, account: AccountId) -> Result<(), MtprotoError> {
        if self.account_network_power(account) == AccountNetworkPower::PoweredOff {
            return Err(MtprotoError::AccountPoweredOff);
        }
        Ok(())
    }

    /// Returns whether `ReceiveOnlyMode` blocks outgoing write/status requests for `account`.
    pub fn is_receive_only_active(&self, account: AccountId) -> bool {
        self.global_receive_only.read().is_enabled()
            || self
                .account_receive_only
                .read()
                .get(&account)
                .is_some_and(|state| state.is_enabled())
    }

    /// Ensures `account` is both online and not restricted by `ReceiveOnlyMode`.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::AccountPoweredOff`] or [`MtprotoError::ReceiveOnlyBlocked`].
    pub fn ensure_outgoing_allowed(&self, account: AccountId) -> Result<(), MtprotoError> {
        self.ensure_account_online(account)?;
        if self.is_receive_only_active(account) {
            return Err(MtprotoError::ReceiveOnlyBlocked);
        }
        Ok(())
    }

    fn bind_account_session(&self, account: AccountId, key: SessionKeyId) {
        self.account_sessions.write().insert(account, key.clone());
        self.session_accounts.write().insert(key, account);
    }

    fn subscribers_for_session(&self, key: &SessionKeyId) -> SessionSubscriberList {
        if let Some(existing) = self.update_subscribers.read().get(key) {
            return Arc::clone(existing);
        }
        let created = Arc::new(RwLock::new(Vec::new()));
        self.update_subscribers
            .write()
            .insert(key.clone(), Arc::clone(&created));
        created
    }

    /// Registers a persisted [`VaultBackedSession`] and associates an optional signed-in [`AccountId`].
    pub fn register_session(
        &self,
        session_key: SessionKeyId,
        session: Arc<VaultBackedSession>,
        account: Option<AccountId>,
    ) {
        self.sessions.write().insert(session_key.clone(), session);
        if let Some(acc) = account {
            self.bind_account_session(acc, session_key);
        }
    }

    /// Returns the account power snapshot used when selecting a proxy-check borrower account.
    pub fn proxy_probe_accounts(&self) -> Vec<(AccountId, AccountNetworkPower)> {
        self.account_powers
            .read()
            .iter()
            .map(|(&acc, &pwr)| (acc, pwr))
            .collect()
    }

    async fn race_direct_tcp_and_ws(
        &self,
        key: WsKey,
        direct_addr: SocketAddr,
        timeout_dur: Duration,
        now_ms: i64,
    ) -> Result<u32, DomainError> {
        let started = Instant::now();
        let tcp_fut = timeout(timeout_dur, TcpStream::connect(direct_addr));
        let ws_fut = probe_ws_dc_rtt_ms(
            key.dc,
            key.cluster,
            key.environment,
            &self.route_table,
            &self.ws_log,
            now_ms,
        );
        tokio::pin!(tcp_fut);
        tokio::pin!(ws_fut);
        tokio::select! {
            tcp_res = &mut tcp_fut => {
                if let Ok(Ok(_)) = tcp_res {
                    self.route_table.succeeded(key, RouteTransport::Direct, now_ms, TcpProbeOffered::Yes);
                    Ok(u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX))
                } else {
                    ws_fut.await.map_err(DomainError::from)
                }
            }
            ws_res = &mut ws_fut => {
                if let Ok(rtt_ms) = ws_res {
                    Ok(rtt_ms)
                } else if matches!(tcp_fut.await, Ok(Ok(_))) {
                    self.route_table.succeeded(key, RouteTransport::Direct, now_ms, TcpProbeOffered::No);
                    Ok(u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX))
                } else {
                    ws_res.map_err(DomainError::from)
                }
            }
        }
    }

    async fn probe_direct_or_ws_rtt(
        &self,
        dc_id: DcId,
        cluster: DcCluster,
        env: Environment,
        ip_family: crate::config::IpProtocolFamily,
        ws_mode: WsTransportMode,
        proxy: &ProxyConfig,
    ) -> Result<u32, DomainError> {
        let gate_ctx = WsGateContext {
            proxy_active: ToggleState::Disabled,
            system_proxy_active: if matches!(proxy, ProxyConfig::System) {
                ToggleState::Enabled
            } else {
                ToggleState::Disabled
            },
            special_or_cdn_dc: if is_supported_dc(dc_id.get(), env) {
                ToggleState::Disabled
            } else {
                ToggleState::Enabled
            },
            keys_destroyer: ToggleState::Disabled,
        };

        let key = WsKey::new(dc_id, cluster, env);
        let now_ms = current_unix_ms();
        let can_ws = ws_allowed(ws_mode, dc_id.get(), env, gate_ctx);
        let decision = self.route_table.decide(key, ws_mode, now_ms);

        if can_ws && decision.use_ws && !decision.use_tcp {
            return probe_ws_dc_rtt_ms(
                dc_id,
                cluster,
                env,
                &self.route_table,
                &self.ws_log,
                now_ms,
            )
            .await
            .map_err(DomainError::from);
        }

        let direct_ip: IpAddr =
            select_dc_ip(dc_id, env, ip_family).ok_or(DomainError::Unsupported {
                reason: "no endpoint IP known for datacenter",
            })?;
        let direct_addr = SocketAddr::new(direct_ip, MTPROTO_PORT);
        let timeout_dur =
            Duration::from_millis(u64::try_from(WS_HANDSHAKE_TIMEOUT_MS).unwrap_or(6_000));
        let started = Instant::now();

        if can_ws && decision.use_ws && decision.ws_delay_ms == 0 {
            self.race_direct_tcp_and_ws(key, direct_addr, timeout_dur, now_ms)
                .await
        } else if can_ws && decision.use_ws {
            if let Ok(Ok(_)) = timeout(timeout_dur, TcpStream::connect(direct_addr)).await {
                self.route_table.succeeded(
                    key,
                    RouteTransport::Direct,
                    now_ms,
                    TcpProbeOffered::No,
                );
                Ok(u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX))
            } else {
                sleep(Duration::from_millis(
                    u64::try_from(decision.ws_delay_ms).unwrap_or(0),
                ))
                .await;
                probe_ws_dc_rtt_ms(
                    dc_id,
                    cluster,
                    env,
                    &self.route_table,
                    &self.ws_log,
                    current_unix_ms(),
                )
                .await
                .map_err(DomainError::from)
            }
        } else {
            timeout(timeout_dur, TcpStream::connect(direct_addr))
                .await
                .map_err(|_| {
                    DomainError::from(MtprotoError::Timeout {
                        operation: "tcp probe",
                    })
                })?
                .map_err(|err| DomainError::from(MtprotoError::Io(err)))?;
            self.route_table
                .succeeded(key, RouteTransport::Direct, now_ms, TcpProbeOffered::No);
            Ok(u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX))
        }
    }

    fn get_or_create_session(&self, key: &SessionKeyId) -> Arc<VaultBackedSession> {
        if let Some(existing) = self.sessions.read().get(key).cloned() {
            return existing;
        }
        let env = self.config.read().environment;
        let created = Arc::new(VaultBackedSession::new(
            key.clone(),
            env,
            self.vault.clone(),
        ));
        self.sessions
            .write()
            .insert(key.clone(), Arc::clone(&created));
        created
    }

    fn ensure_client(&self, session_key: &SessionKeyId) -> Result<Client, MtprotoError> {
        if let Some(existing) = self.clients.read().get(session_key) {
            return Ok(existing.client.clone());
        }

        let (api_id, mut conn_params) = {
            let cfg = self.config.read();
            let creds = cfg.require_credentials()?;
            (creds.api_id, cfg.to_connection_params())
        };
        if let Some(bridge) = self.active_loopback_bridge.read().as_ref() {
            conn_params.proxy_url = Some(bridge.socks5_url());
        }
        let session = self.get_or_create_session(session_key);
        let pool = SenderPool::with_configuration(session, api_id, conn_params);
        let pool_handle = pool.handle.thin.clone();
        let client = Client::new(pool.handle);
        let runner = pool.runner;
        let updates = pool.updates;
        let subscribers = self.subscribers_for_session(session_key);
        let session_accounts = Arc::clone(&self.session_accounts);

        let runner_task = tokio::spawn(async move {
            runner.run().await;
        });
        let updates_task = spawn_updates_pump(
            session_key.clone(),
            client.clone(),
            updates,
            subscribers,
            session_accounts,
        );

        self.clients.write().insert(
            session_key.clone(),
            ActiveClientEntry {
                client: client.clone(),
                pool_handle,
                runner_task,
                updates_task,
            },
        );
        Ok(client)
    }

    fn disconnect_all_clients(&self) {
        let mut guard = self.clients.write();
        for (_, entry) in guard.drain() {
            entry.shutdown();
        }
    }

    fn client_for_account(&self, account: AccountId) -> Result<Client, MtprotoError> {
        self.ensure_account_online(account)?;
        let session_key = self
            .account_sessions
            .read()
            .get(&account)
            .cloned()
            .ok_or_else(|| {
                MtprotoError::Session(format!("no registered session for account {account}"))
            })?;
        self.ensure_client(&session_key)
    }

    fn session_for_account(
        &self,
        account: AccountId,
    ) -> Result<Arc<VaultBackedSession>, MtprotoError> {
        let session_key = self
            .account_sessions
            .read()
            .get(&account)
            .cloned()
            .ok_or_else(|| {
                MtprotoError::Session(format!("no registered session for account {account}"))
            })?;
        Ok(self.get_or_create_session(&session_key))
    }

    async fn resolve_input_peer(
        &self,
        account: AccountId,
        peer: PeerId,
    ) -> Result<tl::enums::InputPeer, MtprotoError> {
        if peer.get() == account.get() {
            return Ok(tl::enums::InputPeer::PeerSelf);
        }
        let session_peer = SessionPeerId::from_bot_api_dialog_id(peer.get()).ok_or_else(|| {
            MtprotoError::Session(format!("peer {peer} outside Bot API dialog range"))
        })?;
        let session = self.session_for_account(account)?;
        let peer_ref: PeerRef = session
            .peer_ref(session_peer)
            .await?
            .unwrap_or_else(|| session_peer.to_ambient_ref());
        Ok(peer_ref.into())
    }
}

impl Drop for LuxuryMtprotoAdapter {
    fn drop(&mut self) {
        self.disconnect_all_clients();
    }
}

impl LuxuryMtprotoAdapter {
    async fn run_qr_login_step(&self, key: SessionKeyId) -> Result<AuthState, DomainError> {
        const QR_STEP_TIMEOUT: Duration = Duration::from_secs(12);
        let (api_id, api_hash) = {
            let cfg = self.config.read();
            let creds = cfg.require_credentials().map_err(DomainError::from)?;
            (creds.api_id, creds.api_hash.to_string())
        };
        let client = self.ensure_client(&key).map_err(DomainError::from)?;
        let req = build_export_login_token_request(api_id, &api_hash, Vec::new());
        let raw = match timeout(QR_STEP_TIMEOUT, client.invoke(&req)).await {
            Ok(Ok(res)) => res,
            Ok(Err(InvocationError::Rpc(rpc)))
                if matches!(classify_rpc_error(&rpc), MtprotoRpcAction::PasswordRequired) =>
            {
                return Ok(AuthState::AwaitingPassword { hint: None });
            }
            Ok(Err(err)) => {
                warn!(%err, "auth.exportLoginToken RPC failed");
                return Err(map_invocation_error(err).into());
            }
            Err(_) => {
                warn!("auth.exportLoginToken timed out after 12s");
                return Err(DomainError::from(MtprotoError::Timeout {
                    operation: "QR login token export",
                }));
            }
        };

        match decode_login_token_response(raw).map_err(DomainError::from)? {
            QrLoginOutcome::Token {
                login_url,
                expires_at_unix,
            } => Ok(AuthState::QrTokenPending {
                login_url,
                expires_at_unix,
            }),
            QrLoginOutcome::MigrateDc { dc_id, token } => {
                let imported = match timeout(
                    QR_STEP_TIMEOUT,
                    client.invoke_in_dc(
                        i32::from(dc_id.get()),
                        &tl::functions::auth::ImportLoginToken { token },
                    ),
                )
                .await
                {
                    Ok(Ok(res)) => res,
                    Ok(Err(err)) => {
                        warn!(%err, dc_id = dc_id.get(), "auth.importLoginToken DC migrate failed");
                        return Err(map_invocation_error(err).into());
                    }
                    Err(_) => {
                        warn!(
                            dc_id = dc_id.get(),
                            "auth.importLoginToken timed out after 12s"
                        );
                        return Err(DomainError::from(MtprotoError::Timeout {
                            operation: "QR DC migration",
                        }));
                    }
                };
                match decode_login_token_response(imported).map_err(DomainError::from)? {
                    QrLoginOutcome::Authorized { account } => {
                        self.bind_account_session(account, key);
                        Ok(AuthState::Authorized { account })
                    }
                    QrLoginOutcome::Token {
                        login_url,
                        expires_at_unix,
                    } => Ok(AuthState::QrTokenPending {
                        login_url,
                        expires_at_unix,
                    }),
                    QrLoginOutcome::MigrateDc { .. } => Err(DomainError::Unsupported {
                        reason: "unexpected chained DC migration during QR login",
                    }),
                }
            }
            QrLoginOutcome::Authorized { account } => {
                self.bind_account_session(account, key);
                Ok(AuthState::Authorized { account })
            }
        }
    }
}

impl TransportPort for LuxuryMtprotoAdapter {
    fn configure_network(
        &self,
        proxy: ProxyConfig,
        ws_mode: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            validate_proxy_config(&proxy).map_err(DomainError::from)?;
            let changed = {
                let mut cfg = self.config.write();
                let changed = cfg.proxy != proxy || cfg.ws_mode != ws_mode;
                cfg.proxy = proxy.clone();
                cfg.ws_mode = ws_mode;
                changed
            };
            if changed {
                self.route_table.reset();
                *self.active_loopback_bridge.write() = None;
                if matches!(proxy, ProxyConfig::Vmess { .. } | ProxyConfig::Vless { .. }) {
                    let upstream = resolve_bridge_upstream(&proxy).map_err(DomainError::from)?;
                    let handle = start_loopback_proxy_bridge(upstream)
                        .await
                        .map_err(DomainError::from)?;
                    *self.active_loopback_bridge.write() = Some(handle);
                }
                self.ws_log.add(format!(
                    "network reconfigured: ws={ws_mode:?} proxy={}",
                    format_redacted_proxy(&proxy)
                ));
                self.disconnect_all_clients();
            }
            Ok(())
        })
    }

    fn export_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        let key = session_key.clone();
        Box::pin(async move { self.run_qr_login_step(key).await })
    }

    fn request_login_code(
        &self,
        session_key: &SessionKeyId,
        phone: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        let key = session_key.clone();
        let phone = normalize_phone_number(phone);
        Box::pin(async move {
            let digits_len = phone.trim_start_matches('+').len();
            if digits_len < 4 || phone.len() > 32 {
                return Err(DomainError::InvalidLength {
                    field: "phone",
                    actual: digits_len,
                    min: 4,
                    max: 32,
                });
            }
            let api_hash = {
                let cfg = self.config.read();
                let creds = cfg.require_credentials().map_err(DomainError::from)?;
                creds.api_hash.to_string()
            };
            let client = self.ensure_client(&key).map_err(DomainError::from)?;
            let token = client
                .request_login_code(&phone, &api_hash)
                .await
                .map_err(|err| {
                    warn!(%err, "auth.sendCode RPC failed");
                    DomainError::from(map_invocation_error(err))
                })?;
            self.pending_logins.write().insert(key, Arc::new(token));
            Ok(AuthState::AwaitingCode {
                phone_masked: mask_phone(&phone),
                code_length: 5,
            })
        })
    }

    fn verify_auth_code(
        &self,
        session_key: &SessionKeyId,
        code: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        let key = session_key.clone();
        let trimmed = code.trim().to_owned();
        Box::pin(async move {
            if trimmed.is_empty() {
                return Err(DomainError::InvalidLength {
                    field: "auth_code",
                    actual: 0,
                    min: 1,
                    max: 16,
                });
            }
            let Some(token) = self.pending_logins.read().get(&key).map(Arc::clone) else {
                return Err(DomainError::Unsupported {
                    reason: "no active OTP login challenge for session",
                });
            };
            let client = self.ensure_client(&key).map_err(DomainError::from)?;
            match client.sign_in(&token, &trimmed).await {
                Ok(user) => {
                    self.pending_logins.write().remove(&key);
                    let account = AccountId::try_new(user.raw.id())?;
                    self.bind_account_session(account, key);
                    Ok(AuthState::Authorized { account })
                }
                Err(SignInError::PasswordRequired(pw_token)) => {
                    self.pending_logins.write().remove(&key);
                    let hint = pw_token.hint().map(CompactString::from);
                    self.pending_passwords.write().insert(key, pw_token);
                    Ok(AuthState::AwaitingPassword { hint })
                }
                Err(SignInError::InvalidCode | SignInError::InvalidPassword(_)) => {
                    Err(DomainError::Unsupported {
                        reason: "invalid verification code",
                    })
                }
                Err(SignInError::SignUpRequired) => Err(DomainError::Unsupported {
                    reason: "account registration requires official Telegram client",
                }),
                Err(SignInError::Other(err)) => Err(map_invocation_error(err).into()),
            }
        })
    }

    fn verify_2fa_password(
        &self,
        session_key: &SessionKeyId,
        password: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        let key = session_key.clone();
        let secret = Zeroizing::new(password.to_owned());
        Box::pin(async move {
            if secret.is_empty() {
                return Err(DomainError::InvalidLength {
                    field: "password",
                    actual: 0,
                    min: 1,
                    max: 256,
                });
            }
            let client = self.ensure_client(&key).map_err(DomainError::from)?;
            let stored = self.pending_passwords.write().remove(&key);
            let pw_token = if let Some(tok) = stored {
                tok
            } else {
                let raw_pw: tl::types::account::Password = client
                    .invoke(&tl::functions::account::GetPassword {})
                    .await
                    .map_err(|err| DomainError::from(map_invocation_error(err)))?
                    .into();
                PasswordToken::new(raw_pw)
            };
            match client.check_password(pw_token, secret.as_bytes()).await {
                Ok(user) => {
                    let account = AccountId::try_new(user.raw.id())?;
                    self.bind_account_session(account, key);
                    Ok(AuthState::Authorized { account })
                }
                Err(SignInError::InvalidPassword(returned_token)) => {
                    self.pending_passwords.write().insert(key, returned_token);
                    Err(DomainError::Unsupported {
                        reason: "invalid 2FA password",
                    })
                }
                Err(SignInError::Other(err)) => Err(map_invocation_error(err).into()),
                Err(_) => Err(DomainError::Unsupported {
                    reason: "2FA password verification rejected",
                }),
            }
        })
    }

    fn fetch_account_profile(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<AccountProfile, DomainError>> {
        Box::pin(async move {
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let users = client
                .invoke(&tl::functions::users::GetUsers {
                    id: vec![tl::enums::InputUser::UserSelf],
                })
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;

            let Some(tl::enums::User::User(user)) = users.into_iter().next() else {
                return Err(DomainError::Unsupported {
                    reason: "account profile user missing",
                });
            };
            let session_key = self.account_sessions.read().get(&account).cloned().ok_or(
                DomainError::Unsupported {
                    reason: "missing session key for account",
                },
            )?;
            let session = self.get_or_create_session(&session_key);
            let home_dc_raw = u16::try_from(session.home_dc_id().unwrap_or(2)).unwrap_or(2);
            let home_dc = DcId::try_new(home_dc_raw).unwrap_or(DcId::DC1);

            let display_name = match (user.first_name.as_deref(), user.last_name.as_deref()) {
                (Some(first), Some(last)) if !last.is_empty() => {
                    CompactString::from(format!("{first} {last}"))
                }
                (Some(first), _) if !first.is_empty() => CompactString::from(first),
                _ => CompactString::from(format!("User {}", user.id)),
            };

            Ok(AccountProfile {
                id: account,
                session_key,
                display_name,
                username: user.username.as_deref().map(CompactString::from),
                phone_masked: user
                    .phone
                    .as_deref()
                    .map_or_else(|| CompactString::const_new("+***"), mask_phone),
                is_premium: user.premium,
                home_dc,
                unread_count: 0,
                network_power: self.account_network_power(account),
            })
        })
    }

    fn fetch_history_page(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        offset_id: Option<MsgId>,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async move {
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, peer)
                .await
                .map_err(DomainError::from)?;
            let offset_i32 = offset_id
                .and_then(|id| i32::try_from(id.get()).ok())
                .unwrap_or(0);
            let limit_i32 = i32::from(limit.min(100));

            let res = if topic == TopicId::NONE {
                client
                    .invoke(&tl::functions::messages::GetHistory {
                        peer: input_peer,
                        offset_id: offset_i32,
                        offset_date: 0,
                        add_offset: 0,
                        limit: limit_i32,
                        max_id: 0,
                        min_id: 0,
                        hash: 0,
                    })
                    .await
            } else {
                client
                    .invoke(&tl::functions::messages::GetReplies {
                        peer: input_peer,
                        msg_id: topic.get(),
                        offset_id: offset_i32,
                        offset_date: 0,
                        add_offset: 0,
                        limit: limit_i32,
                        max_id: 0,
                        min_id: 0,
                        hash: 0,
                    })
                    .await
            }
            .map_err(|err| DomainError::from(map_invocation_error(err)))?;

            let (messages, users, chats) = match res {
                tl::enums::messages::Messages::Messages(m) => (m.messages, m.users, m.chats),
                tl::enums::messages::Messages::Slice(m) => (m.messages, m.users, m.chats),
                tl::enums::messages::Messages::ChannelMessages(m) => (m.messages, m.users, m.chats),
                tl::enums::messages::Messages::NotModified(_) => {
                    (Vec::new(), Vec::new(), Vec::new())
                }
            };

            let mut sender_names = HashMap::with_capacity(users.len() + chats.len());
            for u in users {
                if let tl::enums::User::User(user) = u
                    && let Ok(pid) = PeerId::try_new(user.id)
                {
                    let name = match (user.first_name.as_deref(), user.last_name.as_deref()) {
                        (Some(f), Some(l)) if !l.is_empty() => {
                            CompactString::from(format!("{f} {l}"))
                        }
                        (Some(f), _) if !f.is_empty() => CompactString::from(f),
                        _ => CompactString::from(format!("User {}", user.id)),
                    };
                    sender_names.insert(pid, name);
                }
            }
            for c in chats {
                match c {
                    tl::enums::Chat::Chat(chat) => {
                        if let Ok(pid) = PeerId::try_new(-chat.id) {
                            sender_names.insert(pid, CompactString::from(chat.title.as_str()));
                        }
                    }
                    tl::enums::Chat::Channel(ch) => {
                        if let Ok(pid) = PeerId::try_new(-(1_000_000_000_000 + ch.id)) {
                            sender_names.insert(pid, CompactString::from(ch.title.as_str()));
                        }
                    }
                    _ => {}
                }
            }

            Ok(messages
                .iter()
                .filter_map(|m| map_tl_message_to_domain(peer, m, &sender_names))
                .collect())
        })
    }

    fn send_text_message(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        text: &str,
        reply_to: Option<MsgId>,
        sound: SendSoundOverride,
        schedule_unix: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        let body = text.to_owned();
        Box::pin(async move {
            if body.trim().is_empty() {
                return Err(DomainError::InvalidLength {
                    field: "message_text",
                    actual: 0,
                    min: 1,
                    max: 4096,
                });
            }
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, peer)
                .await
                .map_err(DomainError::from)?;
            let schedule_date_unix = schedule_unix.and_then(|ts| i32::try_from(ts).ok());
            let opts = SendMessageOptions {
                topic,
                reply_to,
                schedule_date_unix,
                sound,
                disable_webpage_preview: ToggleState::Disabled,
                clear_draft: ToggleState::Disabled,
            };
            let random_id = next_random_id();
            let req = build_send_message_request(input_peer, body, random_id, &opts);
            let updates = client
                .invoke(&req)
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            extract_sent_msg_id(&updates, random_id).map_err(DomainError::from)
        })
    }

    fn edit_message(
        &self,
        account: AccountId,
        id: FullMsgId,
        new_text: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let updated = new_text.to_owned();
        Box::pin(async move {
            if updated.trim().is_empty() {
                return Err(DomainError::InvalidLength {
                    field: "message_text",
                    actual: 0,
                    min: 1,
                    max: 4096,
                });
            }
            let raw_id = i32::try_from(id.msg.get()).map_err(|_| DomainError::InvalidId {
                kind: "message",
                value: id.msg.get(),
            })?;
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, id.peer)
                .await
                .map_err(DomainError::from)?;
            let req = build_edit_message_request(input_peer, raw_id, updated);
            client
                .invoke(&req)
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            Ok(())
        })
    }

    fn delete_messages(
        &self,
        account: AccountId,
        peer: PeerId,
        ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let owned_ids = ids.to_vec();
        Box::pin(async move {
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            if owned_ids.is_empty() {
                return Ok(());
            }
            let wire_ids: Vec<i32> = owned_ids
                .iter()
                .map(|m| {
                    i32::try_from(m.get()).map_err(|_| DomainError::InvalidId {
                        kind: "message",
                        value: m.get(),
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            if peer.kind() == PeerKind::ChannelOrSupergroup {
                let input_peer = self
                    .resolve_input_peer(account, peer)
                    .await
                    .map_err(DomainError::from)?;
                let channel = input_peer_to_channel(input_peer).map_err(DomainError::from)?;
                for chunk in wire_ids.chunks(100) {
                    client
                        .invoke(&tl::functions::channels::DeleteMessages {
                            channel: channel.clone(),
                            id: chunk.to_vec(),
                        })
                        .await
                        .map_err(|err| DomainError::from(map_invocation_error(err)))?;
                }
            } else {
                for chunk in wire_ids.chunks(100) {
                    client
                        .invoke(&tl::functions::messages::DeleteMessages {
                            revoke: true,
                            id: chunk.to_vec(),
                        })
                        .await
                        .map_err(|err| DomainError::from(map_invocation_error(err)))?;
                }
            }
            Ok(())
        })
    }

    fn forward_messages(
        &self,
        account: AccountId,
        ids: &[FullMsgId],
        to_peer: PeerId,
        to_topic: TopicId,
        attribution: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>> {
        let owned_ids = ids.to_vec();
        Box::pin(async move {
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            if owned_ids.is_empty() {
                return Ok(Vec::new());
            }
            let groups = group_ids_by_peer(&owned_ids).map_err(DomainError::from)?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let dest_input = self
                .resolve_input_peer(account, to_peer)
                .await
                .map_err(DomainError::from)?;
            let mut forwarded = Vec::with_capacity(owned_ids.len());
            for (src_peer, msg_ids) in groups {
                let src_input = self
                    .resolve_input_peer(account, src_peer)
                    .await
                    .map_err(DomainError::from)?;
                let random_ids = next_random_ids(msg_ids.len());
                let req = build_forward_messages_request(
                    src_input,
                    dest_input.clone(),
                    msg_ids,
                    random_ids.clone(),
                    to_topic,
                    attribution,
                );
                let updates = client
                    .invoke(&req)
                    .await
                    .map_err(|err| DomainError::from(map_invocation_error(err)))?;
                let batch_ids =
                    extract_forwarded_msg_ids(&updates, &random_ids).map_err(DomainError::from)?;
                forwarded.extend(batch_ids);
            }
            Ok(forwarded)
        })
    }

    fn set_offline_status(&self, account: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            client
                .invoke(&build_update_status_offline())
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            Ok(())
        })
    }

    fn set_receive_only_mode(
        &self,
        account: Option<AccountId>,
        mode: ToggleState,
    ) -> Result<(), DomainError> {
        match account {
            Some(acc) => {
                self.account_receive_only.write().insert(acc, mode);
            }
            None => {
                *self.global_receive_only.write() = mode;
            }
        }
        Ok(())
    }

    fn subscribe_updates(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>> {
        Box::pin(async move {
            self.ensure_account_online(account)
                .map_err(DomainError::from)?;
            let session_key = self
                .account_sessions
                .read()
                .get(&account)
                .cloned()
                .ok_or_else(|| {
                    DomainError::from(MtprotoError::Session(format!(
                        "no registered session for account {account}"
                    )))
                })?;
            let subs = self.subscribers_for_session(&session_key);
            let _client = self
                .ensure_client(&session_key)
                .map_err(DomainError::from)?;
            let (tx, rx) = flume::bounded(256);
            subs.write().push(tx);
            Ok(rx)
        })
    }

    fn fetch_dialogs(
        &self,
        account: AccountId,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>> {
        Box::pin(async move {
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            fetch_client_dialogs(&client, limit).await
        })
    }

    fn fetch_folders(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        Box::pin(async move {
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            fetch_client_folders(&client).await
        })
    }

    fn import_bot_token(
        &self,
        session_key: &SessionKeyId,
        bot_token: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        let key = session_key.clone();
        let trimmed = Zeroizing::new(bot_token.trim().to_owned());
        Box::pin(async move {
            let Some((lhs, rhs)) = trimmed.split_once(':') else {
                return Err(DomainError::InvalidLength {
                    field: "bot_token",
                    actual: trimmed.len(),
                    min: 10,
                    max: 128,
                });
            };
            if lhs.is_empty() || !lhs.bytes().all(|b| b.is_ascii_digit()) || rhs.trim().len() < 12 {
                return Err(DomainError::Unsupported {
                    reason: "invalid BotFather token format",
                });
            }
            let api_hash = {
                let cfg = self.config.read();
                let creds = cfg.require_credentials().map_err(DomainError::from)?;
                creds.api_hash.to_string()
            };
            let client = self.ensure_client(&key).map_err(DomainError::from)?;
            let user = client
                .bot_sign_in(trimmed.as_str(), &api_hash)
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            let account = AccountId::try_new(user.raw.id())?;
            self.bind_account_session(account, key);
            Ok(AuthState::Authorized { account })
        })
    }

    fn poll_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        let key = session_key.clone();
        Box::pin(async move { self.run_qr_login_step(key).await })
    }

    fn send_media_file(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        file_path: &str,
        caption: Option<&str>,
        sound: SendSoundOverride,
        schedule_unix: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        let path_owned = file_path.to_owned();
        let caption_owned = caption.map(str::to_owned);
        Box::pin(async move {
            if path_owned.trim().is_empty() {
                return Err(DomainError::InvalidLength {
                    field: "file_path",
                    actual: 0,
                    min: 1,
                    max: 4096,
                });
            }
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, peer)
                .await
                .map_err(DomainError::from)?;
            upload_and_send_media(
                &client,
                input_peer,
                topic,
                &path_owned,
                caption_owned.as_deref(),
                sound,
                schedule_unix,
            )
            .await
        })
    }

    fn mark_history_read(
        &self,
        account: AccountId,
        peer: PeerId,
        max_id: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            self.ensure_outgoing_allowed(account)
                .map_err(DomainError::from)?;
            let raw_max_id = i32::try_from(max_id.get()).map_err(|_| DomainError::InvalidId {
                kind: "message",
                value: max_id.get(),
            })?;
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, peer)
                .await
                .map_err(DomainError::from)?;
            if peer.kind() == PeerKind::ChannelOrSupergroup {
                let channel = input_peer_to_channel(input_peer).map_err(DomainError::from)?;
                client
                    .invoke(&tl::functions::channels::ReadHistory {
                        channel,
                        max_id: raw_max_id,
                    })
                    .await
                    .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            } else {
                client
                    .invoke(&tl::functions::messages::ReadHistory {
                        peer: input_peer,
                        max_id: raw_max_id,
                    })
                    .await
                    .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            }
            Ok(())
        })
    }

    fn download_media_file(
        &self,
        account: AccountId,
        id: FullMsgId,
        progress: Option<flume::Sender<TransportTransferProgress>>,
    ) -> BoxFuture<'_, Result<MediaDownloadOutput, DomainError>> {
        Box::pin(async move {
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, id.peer)
                .await
                .map_err(DomainError::from)?;
            download_message_media(&client, input_peer, id, progress).await
        })
    }

    fn fetch_peer_avatar(
        &self,
        account: AccountId,
        peer: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        Box::pin(async move {
            let client = self
                .client_for_account(account)
                .map_err(DomainError::from)?;
            let input_peer = self
                .resolve_input_peer(account, peer)
                .await
                .map_err(DomainError::from)?;
            fetch_peer_avatar_bytes(&client, peer, input_peer).await
        })
    }

    fn probe_dc_rtt_ms(
        &self,
        dc_id: DcId,
        cluster: DcCluster,
    ) -> BoxFuture<'_, Result<u32, DomainError>> {
        Box::pin(async move {
            let accounts = self.proxy_probe_accounts();
            if !accounts.is_empty()
                && accounts
                    .iter()
                    .all(|(_, power)| *power == AccountNetworkPower::PoweredOff)
            {
                return Err(DomainError::Unsupported {
                    reason: "Account turned off",
                });
            }

            let (proxy, ws_mode, env, ip_family) = {
                let cfg = self.config.read();
                (
                    cfg.proxy.clone(),
                    cfg.ws_mode,
                    cfg.environment,
                    cfg.ip_family,
                )
            };

            if proxy.is_explicit_proxy() {
                return match probe_proxy_rtt_ms(&proxy, dc_id, env, ip_family, &accounts).await {
                    ProxyProbeResult::Online { rtt_ms, .. } => Ok(rtt_ms),
                    ProxyProbeResult::UntestedAllAccountsPoweredOff => {
                        Err(DomainError::Unsupported {
                            reason: "Account turned off",
                        })
                    }
                    ProxyProbeResult::Failed { reason } => {
                        warn!(%reason, "proxy DC latency probe failed");
                        Err(DomainError::Unsupported {
                            reason: "proxy latency probe failed",
                        })
                    }
                };
            }

            self.probe_direct_or_ws_rtt(dc_id, cluster, env, ip_family, ws_mode, &proxy)
                .await
        })
    }
}

/// Rejects `WsRejectKind` re-probe unused imports cleanly while keeping full adapter control.
const _: WsRejectKind = WsRejectKind::Network;

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Normalizes user phone input by removing spaces, hyphens, and parentheses and ensuring leading `+`.
pub fn normalize_phone_number(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| !c.is_whitespace() && !matches!(c, '-' | '(' | ')'))
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('+') {
        cleaned
    } else {
        format!("+{cleaned}")
    }
}

fn mask_phone(phone: &str) -> CompactString {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if digits.len() <= 4 {
        return CompactString::const_new("+***");
    }
    let prefix: String = digits.chars().take(2).collect();
    let suffix: String = digits
        .chars()
        .rev()
        .take(2)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    CompactString::from(format!("+{prefix} *** **{suffix}"))
}

fn encode_base64url_nopad(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(
            ALPHABET[usize::try_from((triple >> 18) & 0x3F).unwrap_or(0)],
        ));
        out.push(char::from(
            ALPHABET[usize::try_from((triple >> 12) & 0x3F).unwrap_or(0)],
        ));
        if chunk.len() > 1 {
            out.push(char::from(
                ALPHABET[usize::try_from((triple >> 6) & 0x3F).unwrap_or(0)],
            ));
        }
        if chunk.len() > 2 {
            out.push(char::from(
                ALPHABET[usize::try_from(triple & 0x3F).unwrap_or(0)],
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MemoryVault {
        blobs: Mutex<HashMap<SessionKeyId, SessionBlob>>,
    }

    impl MemoryVault {
        fn new() -> Self {
            Self {
                blobs: Mutex::new(HashMap::new()),
            }
        }
    }

    impl SessionVaultPort for MemoryVault {
        fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>> {
            Box::pin(async move { Ok(self.blobs.lock().values().cloned().collect()) })
        }

        fn save_session(&self, blob: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>> {
            Box::pin(async move {
                self.blobs.lock().insert(blob.key_id.clone(), blob);
                Ok(())
            })
        }

        fn destroy_session(&self, key_id: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>> {
            let key = key_id.clone();
            Box::pin(async move {
                self.blobs.lock().remove(&key);
                Ok(())
            })
        }
    }

    #[test]
    fn config_never_hardcodes_secrets_and_computes_speed_boost_tuning() {
        let cfg = MtprotoConfig::default();
        assert!(cfg.require_credentials().is_err());
        assert_eq!(cfg.app_version, crate::config::UPSTREAM_APP_VERSION);

        let std_tuning = cfg.transfer_tuning();
        assert_eq!(std_tuning.sessions_per_dc, 8);
        assert_eq!(std_tuning.download_chunk_bytes, 128 * 1024);
        assert_eq!(std_tuning.download_inflight_bytes, 16 * 128 * 1024);
        assert_eq!(std_tuning.upload_inflight_bytes, 1024 * 1024);
        assert_eq!(
            std_tuning.recommended_upload_chunk_bytes(256 * 1024),
            32 * 1024
        );

        let boosted = TransferTuning::for_mode(SpeedBoostMode::Boosted);
        assert_eq!(boosted.sessions_per_dc, 16);
        assert_eq!(boosted.download_inflight_bytes, 32 * 128 * 1024);
        assert_eq!(boosted.upload_inflight_bytes, 2 * 1024 * 1024);
        assert_eq!(boosted.upload_interval_ms, 500);
        assert_eq!(
            boosted.recommended_upload_chunk_bytes(1024 * 1024),
            512 * 1024
        );
    }

    #[test]
    fn ghost_safe_rpc_builders_enforce_increment_false_and_silent_scheduled_topic() {
        let views = build_get_messages_views_request(
            tl::enums::InputPeer::PeerSelf,
            vec![10, 11],
            ViewCountMode::SuppressIncrement,
        );
        assert!(!views.increment, "Ghost mode must keep increment = false");

        let views_allowed = build_get_messages_views_request(
            tl::enums::InputPeer::PeerSelf,
            vec![10],
            ViewCountMode::AllowIncrement,
        );
        assert!(views_allowed.increment);

        let opts = SendMessageOptions {
            topic: TopicId::try_new(42).expect("topic 42"),
            reply_to: Some(MsgId::try_new(99).expect("reply 99")),
            schedule_date_unix: Some(1_760_000_012),
            sound: SendSoundOverride::ForceSilent,
            disable_webpage_preview: ToggleState::Enabled,
            clear_draft: ToggleState::Enabled,
        };
        let req = build_send_message_request(
            tl::enums::InputPeer::PeerSelf,
            "stealth".to_owned(),
            777,
            &opts,
        );
        assert!(req.silent);
        assert!(req.no_webpage);
        assert!(req.clear_draft);
        assert_eq!(req.schedule_date, Some(1_760_000_012));
        match req.reply_to {
            Some(tl::enums::InputReplyTo::Message(r)) => {
                assert_eq!(r.reply_to_msg_id, 99);
                assert_eq!(r.top_msg_id, Some(42));
            }
            other => panic!("expected InputReplyTo::Message, got {other:?}"),
        }
    }

    #[test]
    fn classifies_flood_wait_migration_and_converts_utf16_emoji_entities() {
        let flood = RpcError::from(tl::types::RpcError {
            error_code: 420,
            error_message: "FLOOD_WAIT_47".to_owned(),
        });
        assert_eq!(
            classify_rpc_error(&flood),
            MtprotoRpcAction::RetryAfterSecs(47)
        );
        assert!(matches!(
            map_invocation_error(InvocationError::Rpc(flood)),
            MtprotoError::FloodWait { seconds: 47 }
        ));

        let migrate = RpcError::from(tl::types::RpcError {
            error_code: 303,
            error_message: "PHONE_MIGRATE_4".to_owned(),
        });
        assert_eq!(
            classify_rpc_error(&migrate),
            MtprotoRpcAction::MigrateDc(DcId::try_new(4).expect("dc4"))
        );

        let text = "🔥 hi";
        // `'🔥'` takes 2 UTF-16 code units, space = 1 -> `"hi"` starts at UTF-16 offset 3, len 2.
        let (start, end) = utf16_range_to_utf8_bytes(text, 3, 2).expect("valid utf16 slice");
        assert_eq!(&text[start..end], "hi");
    }

    #[tokio::test]
    async fn vault_backed_session_and_adapter_poweroff_and_configure_network_work() {
        let vault: Arc<dyn SessionVaultPort> = Arc::new(MemoryVault::new());
        let key = SessionKeyId::try_new("acct_main").expect("key");
        let session = Arc::new(VaultBackedSession::new(
            key.clone(),
            Environment::Prod,
            Some(Arc::clone(&vault)),
        ));

        session.set_home_dc_id(4).await.expect("save dc4");
        let loaded = vault.load_sessions().await.expect("load blobs");
        assert_eq!(loaded.len(), 1);
        let restored = VaultBackedSession::from_blob(&loaded[0], None).expect("restore");
        assert_eq!(restored.home_dc_id().expect("home dc"), 4);

        let adapter = LuxuryMtprotoAdapter::new(MtprotoConfig::default(), Some(vault));
        let account = AccountId::try_new(555_001).expect("account");
        adapter.register_session(key.clone(), session, Some(account));

        adapter
            .configure_network(ProxyConfig::Disabled, WsTransportMode::Auto)
            .await
            .expect("valid network config");

        adapter.set_account_network_power(account, AccountNetworkPower::PoweredOff);
        let peer = PeerId::try_new(100_042).expect("peer");
        let msg_id = MsgId::try_new(77).expect("msg");
        let full_id = FullMsgId::new(peer, msg_id);

        let err = adapter
            .fetch_account_profile(account)
            .await
            .expect_err("powered off account must refuse requests");
        assert!(err.to_string().contains("Account turned off"));

        for res in [
            adapter
                .send_text_message(
                    account,
                    peer,
                    TopicId::NONE,
                    "hello",
                    None,
                    SendSoundOverride::ForceSilent,
                    None,
                )
                .await
                .map(|_| ()),
            adapter.edit_message(account, full_id, "updated").await,
            adapter.delete_messages(account, peer, &[msg_id]).await,
            adapter
                .forward_messages(
                    account,
                    &[full_id],
                    peer,
                    TopicId::NONE,
                    ForwardAttribution::HideAuthor,
                )
                .await
                .map(|_| ()),
            adapter.set_offline_status(account).await,
        ] {
            let powered_err =
                res.expect_err("powered off account must reject all write/status RPCs");
            assert!(powered_err.to_string().contains("Account turned off"));
        }

        adapter.set_account_network_power(account, AccountNetworkPower::Online);
        adapter.set_network_speed_boost(SpeedBoostMode::Boosted);
        assert_eq!(adapter.transfer_tuning().sessions_per_dc, 16);

        let qr_err = adapter
            .export_qr_login(&key)
            .await
            .expect_err("missing API credentials must fail cleanly without hardcoded keys");
        assert!(qr_err.to_string().contains("credentials"));

        assert!(adapter.verify_auth_code(&key, "").await.is_err());
        assert!(adapter.verify_auth_code(&key, "12345").await.is_err());
        assert!(adapter.verify_2fa_password(&key, "").await.is_err());
        assert!(adapter.verify_2fa_password(&key, "secret").await.is_err());
        assert!(
            adapter
                .send_text_message(
                    account,
                    peer,
                    TopicId::NONE,
                    "   ",
                    None,
                    SendSoundOverride::UseDefault,
                    None
                )
                .await
                .is_err()
        );
        assert!(adapter.edit_message(account, full_id, "").await.is_err());
    }

    #[test]
    fn open_desktop_fallback_credentials_match_upstream_config() {
        let fallback = crate::config::ApiCredentials::open_desktop_fallback();
        assert_eq!(fallback.api_id, 611_335, "open ApiId must be 611335");
        assert_eq!(
            fallback.api_hash.as_str(),
            "d524b414d21f4d37f08684c1df41ac9c",
            "open ApiHash must match open workflow key"
        );
        let cfg = MtprotoConfig::default().with_open_fallback();
        assert!(
            cfg.require_credentials().is_ok(),
            "with_open_fallback must populate valid credentials"
        );
        let env_cfg = MtprotoConfig::from_env_optional();
        assert!(
            env_cfg.require_credentials().is_ok(),
            "from_env_optional must resolve env or open fallback"
        );
        let _params = cfg.to_connection_params();
    }

    #[test]
    fn preserves_rpc_and_transport_diagnostics_and_normalizes_phones() {
        assert_eq!(
            normalize_phone_number(" (999) 123-45-67 "),
            "+9991234567",
            "phone normalizer must strip separators and add leading +"
        );
        assert_eq!(
            normalize_phone_number("+7 999 000-00-00"),
            "+79990000000",
            "phone normalizer must preserve existing leading +"
        );
        assert_eq!(normalize_phone_number("   "), "", "blank stays blank");

        let rpc = DomainError::from(MtprotoError::Rpc {
            code: 400,
            name: "PHONE_NUMBER_INVALID".to_owned(),
        });
        assert_eq!(
            rpc.to_string(),
            "Telegram RPC 400: PHONE_NUMBER_INVALID",
            "RPC error code and name must reach UI intact"
        );

        let flood = DomainError::from(MtprotoError::FloodWait { seconds: 17 });
        assert_eq!(
            flood.to_string(),
            "Telegram RPC 420: FLOOD_WAIT_17",
            "FloodWait error must surface exact seconds"
        );

        let timeout_err = DomainError::from(MtprotoError::Timeout {
            operation: "QR login token export",
        });
        assert!(
            timeout_err.to_string().contains("QR login token export"),
            "timeout operation label must surface intact"
        );

        let transport_err = DomainError::from(MtprotoError::Transport("bad status".to_owned()));
        assert_eq!(
            transport_err.to_string(),
            "bad status",
            "transport reason must surface intact"
        );
    }

    #[tokio::test]
    async fn receive_only_mode_blocks_all_outgoing_rpcs_globally_and_per_account() {
        let vault: Arc<dyn SessionVaultPort> = Arc::new(MemoryVault::new());
        let key = SessionKeyId::try_new("acct_recv_only").expect("key");
        let session = Arc::new(VaultBackedSession::new(
            key.clone(),
            Environment::Prod,
            Some(Arc::clone(&vault)),
        ));
        let adapter = LuxuryMtprotoAdapter::new(MtprotoConfig::default(), Some(vault));
        let account = AccountId::try_new(777_001).expect("account");
        let other = AccountId::try_new(777_002).expect("other account");
        adapter.register_session(key.clone(), session, Some(account));

        let peer = PeerId::try_new(100_042).expect("peer");
        let msg_id = MsgId::try_new(55).expect("msg");
        let full_id = FullMsgId::new(peer, msg_id);

        adapter
            .set_receive_only_mode(Some(account), ToggleState::Enabled)
            .expect("enable per-account receive-only");
        assert!(
            adapter.is_receive_only_active(account),
            "target account must be in ReceiveOnlyMode"
        );
        assert!(
            !adapter.is_receive_only_active(other),
            "other account must remain unaffected by per-account override"
        );

        adapter
            .set_receive_only_mode(Some(account), ToggleState::Disabled)
            .expect("disable per-account receive-only");
        adapter
            .set_receive_only_mode(None, ToggleState::Enabled)
            .expect("enable global receive-only");
        assert!(
            adapter.is_receive_only_active(account) && adapter.is_receive_only_active(other),
            "global ReceiveOnlyMode must cover every account"
        );

        let blocked_results = [
            adapter
                .send_text_message(
                    account,
                    peer,
                    TopicId::NONE,
                    "blocked",
                    None,
                    SendSoundOverride::UseDefault,
                    None,
                )
                .await
                .map(|_| ()),
            adapter
                .send_media_file(
                    account,
                    peer,
                    TopicId::NONE,
                    "nonexistent.png",
                    None,
                    SendSoundOverride::ForceSilent,
                    None,
                )
                .await
                .map(|_| ()),
            adapter.edit_message(account, full_id, "blocked edit").await,
            adapter.delete_messages(account, peer, &[msg_id]).await,
            adapter
                .forward_messages(
                    account,
                    &[full_id],
                    peer,
                    TopicId::NONE,
                    ForwardAttribution::PreserveAuthor,
                )
                .await
                .map(|_| ()),
            adapter.set_offline_status(account).await,
            adapter.mark_history_read(account, peer, msg_id).await,
        ];
        for res in blocked_results {
            let err = res.expect_err("ReceiveOnlyMode must block all outgoing writes");
            assert!(
                err.to_string().contains("ReceiveOnlyMode"),
                "expected ReceiveOnlyMode error, got {err}"
            );
        }

        // Bot token validation fails before RPC on malformed input
        assert!(
            adapter
                .import_bot_token(&key, "invalid_token")
                .await
                .is_err(),
            "malformed bot token must be rejected"
        );
    }

    fn sample_voice_tl_message(dialog: PeerId) -> tl::enums::Message {
        let voice_doc = tl::types::Document {
            id: 42,
            access_hash: 99,
            file_reference: vec![1, 2],
            date: 1_700_000_000,
            mime_type: "audio/ogg".to_owned(),
            size: 16_384,
            thumbs: None,
            video_thumbs: None,
            dc_id: 2,
            attributes: vec![
                tl::types::DocumentAttributeAudio {
                    voice: true,
                    duration: 14,
                    title: None,
                    performer: None,
                    waveform: Some(vec![3, 7, 15]),
                }
                .into(),
                tl::types::DocumentAttributeFilename {
                    file_name: "note.ogg".to_owned(),
                }
                .into(),
            ],
        };
        tl::enums::Message::Message(tl::types::Message {
            out: false,
            mentioned: false,
            media_unread: false,
            silent: false,
            post: false,
            from_scheduled: false,
            legacy: false,
            edit_hide: false,
            pinned: false,
            noforwards: false,
            invert_media: false,
            offline: false,
            video_processing_pending: false,
            paid_suggested_post_stars: false,
            paid_suggested_post_ton: false,
            id: 101,
            from_id: Some(tl::enums::Peer::User(tl::types::PeerUser {
                user_id: dialog.get(),
            })),
            from_boosts_applied: None,
            from_rank: None,
            peer_id: tl::enums::Peer::User(tl::types::PeerUser {
                user_id: dialog.get(),
            }),
            saved_peer_id: None,
            fwd_from: None,
            via_bot_id: None,
            via_business_bot_id: None,
            guestchat_via_from: None,
            reply_to: None,
            date: 1_700_000_100,
            message: String::new(),
            media: Some(tl::enums::MessageMedia::Document(
                tl::types::MessageMediaDocument {
                    nopremium: false,
                    spoiler: false,
                    video: false,
                    round: false,
                    voice: true,
                    document: Some(voice_doc.into()),
                    alt_documents: None,
                    video_cover: None,
                    video_timestamp: None,
                    ttl_seconds: None,
                },
            )),
            reply_markup: None,
            entities: None,
            views: None,
            forwards: None,
            replies: None,
            edit_date: None,
            post_author: None,
            grouped_id: Some(5555),
            reactions: None,
            restriction_reason: None,
            ttl_period: None,
            quick_reply_shortcut_id: None,
            effect: None,
            factcheck: None,
            report_delivery_until_date: None,
            paid_message_stars: None,
            suggested_post: None,
            schedule_repeat_period: None,
            summary_from_language: None,
            rich_message: None,
        })
    }

    #[test]
    fn extracts_voice_media_meta_and_maps_live_updates() {
        let dialog = PeerId::try_new(999_111).expect("dialog");
        let account = AccountId::try_new(111_222).expect("account");
        let mut names = HashMap::new();
        names.insert(dialog, CompactString::const_new("Alice"));
        let raw_msg = sample_voice_tl_message(dialog);

        let mapped = map_tl_message_to_domain(dialog, &raw_msg, &names).expect("mapped record");
        let meta = mapped.media.expect("extracted voice MediaMeta");
        assert_eq!(
            meta.kind,
            luxurygram_domain::MediaAttachmentKind::Voice,
            "voice attribute must select Voice kind"
        );
        assert_eq!(meta.duration_secs, Some(14), "voice duration must match");
        assert_eq!(
            meta.waveform.as_deref(),
            Some(&[3, 7, 15][..]),
            "waveform must preserve samples"
        );
        assert_eq!(meta.album_group_id, Some(5555), "grouped_id must match");

        let upd_new = tl::enums::Update::NewMessage(tl::types::UpdateNewMessage {
            message: raw_msg.clone(),
            pts: 1,
            pts_count: 1,
        });
        assert!(
            matches!(
                crate::updates_pump::map_tl_update_to_domain(account, &upd_new, &names),
                Some(TransportUpdate::NewMessage { .. })
            ),
            "NewMessage must map cleanly"
        );

        let upd_edit = tl::enums::Update::EditMessage(tl::types::UpdateEditMessage {
            message: raw_msg,
            pts: 2,
            pts_count: 1,
        });
        assert!(
            matches!(
                crate::updates_pump::map_tl_update_to_domain(account, &upd_edit, &names),
                Some(TransportUpdate::MessageEdited { .. })
            ),
            "EditMessage must map cleanly"
        );

        let upd_del =
            tl::enums::Update::DeleteChannelMessages(tl::types::UpdateDeleteChannelMessages {
                channel_id: 123_456,
                messages: vec![10, 11],
                pts: 3,
                pts_count: 2,
            });
        assert!(
            matches!(
                crate::updates_pump::map_tl_update_to_domain(account, &upd_del, &names),
                Some(TransportUpdate::MessagesDeleted { peer: Some(_), .. })
            ),
            "DeleteChannelMessages must map cleanly"
        );

        let upd_status = tl::enums::Update::UserStatus(tl::types::UpdateUserStatus {
            user_id: dialog.get(),
            status: tl::enums::UserStatus::Online(tl::types::UserStatusOnline {
                expires: 1_700_000_999,
            }),
        });
        assert!(
            matches!(
                crate::updates_pump::map_tl_update_to_domain(account, &upd_status, &names),
                Some(TransportUpdate::UserStatus {
                    is_online: true,
                    ..
                })
            ),
            "UserStatus Online must map cleanly"
        );

        let upd_typing = tl::enums::Update::UserTyping(tl::types::UpdateUserTyping {
            user_id: dialog.get(),
            top_msg_id: None,
            action: tl::enums::SendMessageAction::SendMessageTypingAction,
        });
        assert!(
            matches!(
                crate::updates_pump::map_tl_update_to_domain(account, &upd_typing, &names),
                Some(TransportUpdate::UserTyping {
                    action_label: Some(_),
                    ..
                })
            ),
            "UserTyping must map cleanly"
        );
    }

    #[test]
    fn decodes_dialog_filters_to_folder_specs() {
        let folders = crate::updates_pump::decode_dialog_filters(vec![
            tl::enums::DialogFilter::Default,
            tl::enums::DialogFilter::Filter(tl::types::DialogFilter {
                contacts: false,
                non_contacts: true,
                groups: false,
                broadcasts: true,
                bots: false,
                exclude_muted: true,
                exclude_read: false,
                exclude_archived: true,
                title_noanimate: false,
                id: 3,
                title: tl::enums::TextWithEntities::Entities(tl::types::TextWithEntities {
                    text: "News".to_owned(),
                    entities: Vec::new(),
                }),
                emoticon: None,
                color: Some(4),
                pinned_peers: vec![tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
                    channel_id: 777,
                    access_hash: 1,
                })],
                include_peers: vec![tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
                    channel_id: 777,
                    access_hash: 1,
                })],
                exclude_peers: Vec::new(),
            }),
        ]);
        assert_eq!(folders.len(), 2, "two dialog folders must decode");
        assert_eq!(
            folders[1].icon,
            luxurygram_domain::FolderIcon::Channels,
            "broadcasts filter must decode as Channels icon"
        );
        assert!(
            folders[1]
                .flags
                .contains(luxurygram_domain::DialogFilterFlags::BROADCASTS),
            "decoded folder must preserve BROADCASTS flag"
        );
        assert!(
            folders[1]
                .flags
                .contains(luxurygram_domain::DialogFilterFlags::EXCLUDE_ARCHIVED),
            "decoded folder must preserve EXCLUDE_ARCHIVED flag"
        );
        assert_eq!(
            folders[1].pinned_peers.len(),
            1,
            "decoded folder must preserve pinned_peers"
        );
        assert_eq!(
            folders[1].color_id,
            Some(4),
            "decoded folder must preserve color_id"
        );
    }

    #[test]
    fn sanitizes_multiline_dialog_previews_and_expands_stripped_jpegs() {
        let dirty = "Line one\r\nLine\ttwo\n\n  Line three";
        let clean = crate::updates_pump::sanitize_single_line_preview(dirty);
        assert_eq!(
            clean.as_str(),
            "Line one Line two Line three",
            "control/newline characters must collapse to single spaces"
        );
        assert!(
            !clean.contains('\n') && !clean.contains('\r') && !clean.contains('\t'),
            "sanitized preview must stay single-line"
        );

        let long = "a".repeat(200);
        let cut = crate::updates_pump::sanitize_single_line_preview(&long);
        assert!(
            cut.chars().count() <= 140,
            "preview length must be capped at 140 chars"
        );

        let expanded = crate::media_ops::expand_stripped_jpeg(&[0x01, 0x05, 0x05, 0xAA, 0xBB])
            .expect("valid stripped thumb");
        assert_eq!(
            &expanded[0..4],
            &[0xFF, 0xD8, 0xFF, 0xE0],
            "expanded stripped thumb must start with JFIF header"
        );
        assert_eq!(
            &expanded[expanded.len() - 2..],
            &[0xFF, 0xD9],
            "expanded stripped thumb must end with JPEG EOI"
        );
    }
}
