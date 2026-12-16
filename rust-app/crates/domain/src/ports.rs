//! Hexagonal port traits implemented by infrastructure adapters in `mtproto`, `storage`, and `core`.
//!
//! All async traits return `dyn`-compatible [`BoxFuture`] values so `crates/domain` needs zero
//! `tokio` or `async-trait` dependencies.

use std::future::Future;
use std::pin::Pin;

use bytes::Bytes;

use crate::boundary::{ForwardAttribution, SendSoundOverride};
use crate::error::DomainError;
use crate::ids::{AccountId, DcCluster, DcId, FullMsgId, MsgId, PeerId, SessionKeyId, TopicId};
use crate::models::{
    AccountProfile, AuthState, FolderSpec, MessageRecord, OnlineSession, RegexFilterSpec,
    WatcherEvent,
};
use crate::settings::{
    LuxurySettings, ProxyConfig, ToggleState, TranslatorProvider, WsTransportMode,
};
use crate::updates::{
    MediaDownloadOutput, TransportDialog, TransportTransferProgress, TransportUpdate,
};

/// Object-safe boxed future type used across hexagonal port boundaries.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Topic filter scope for Anti-Recall archive queries (`topicId = ? OR topicId = 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ArchiveTopicScope {
    /// Include all topics in the dialog.
    AllTopics,
    /// Return rows matching `topic` OR topicless legacy rows (`TopicId::NONE`).
    TopicWithLegacyFallback(TopicId),
}

/// Paginated archive read request (`ORDER BY message_id DESC LIMIT limit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArchivePageQuery {
    /// Account scope.
    pub account: AccountId,
    /// Dialog scope.
    pub dialog: PeerId,
    /// Forum topic filter scope.
    pub topic_scope: ArchiveTopicScope,
    /// Optional exclusive upper message ID cursor.
    pub max_msg_id: Option<MsgId>,
    /// Maximum rows to return.
    pub limit: u16,
}

/// Restored `MTProto` session descriptor returned after unlocking local `tdata` slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredSessionInfo {
    /// Profile key identifier.
    pub session_key: SessionKeyId,
    /// Authenticated Telegram user ID when recorded in `dbiMtpAuthorization`.
    pub account_id: Option<AccountId>,
    /// Home datacenter ID.
    pub home_dc: DcId,
}

/// Encrypted `MTProto` session metadata persisted by [`SessionVaultPort`].
#[derive(Clone, PartialEq, Eq)]
pub struct SessionBlob {
    /// Profile key identifier.
    pub key_id: SessionKeyId,
    /// Home datacenter ID.
    pub home_dc: DcId,
    /// Encrypted or serialized session payload bytes.
    pub payload: Bytes,
}

impl core::fmt::Debug for SessionBlob {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SessionBlob")
            .field("key_id", &self.key_id)
            .field("home_dc", &self.home_dc)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

/// Monotonic & wall-clock time source abstraction (deterministic in tests).
pub trait ClockPort: Send + Sync {
    /// Returns current Unix timestamp in whole seconds.
    fn now_unix_secs(&self) -> i64;
    /// Returns monotonic elapsed nanoseconds for telemetry & rate limiting.
    fn monotonic_nanos(&self) -> u64;
}

/// `MTProto` transport & RPC adapter port implemented by `crates/mtproto`.
pub trait TransportPort: Send + Sync {
    /// Applies proxy and WebSocket transport settings dynamically.
    fn configure_network(
        &self,
        proxy: ProxyConfig,
        ws_mode: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Starts or refreshes QR login token export for `account_slot`.
    fn export_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>>;

    /// Requests login OTP code for `phone`.
    fn request_login_code(
        &self,
        session_key: &SessionKeyId,
        phone: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>>;

    /// Verifies an OTP login code against the active login challenge for `session_key`.
    fn verify_auth_code(
        &self,
        session_key: &SessionKeyId,
        code: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>>;

    /// Verifies a Cloud 2FA SRP password for `session_key`.
    fn verify_2fa_password(
        &self,
        session_key: &SessionKeyId,
        password: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>>;

    /// Fetches signed-in account metadata and initial DC cluster state.
    fn fetch_account_profile(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<AccountProfile, DomainError>>;

    /// Requests a page of chat history in `(peer, topic)` before `offset_id`.
    fn fetch_history_page(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        offset_id: Option<MsgId>,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>>;

    /// Sends a text message over `MTProto`, honoring reply, silent/sound, and Ghost scheduling.
    #[expect(
        clippy::too_many_arguments,
        reason = "domain TransportPort contract specifies explicit send parameters"
    )]
    fn send_text_message(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        text: &str,
        reply_to: Option<MsgId>,
        sound: SendSoundOverride,
        schedule_unix: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>>;

    /// Edits an existing outgoing message over `MTProto`.
    fn edit_message(
        &self,
        account: AccountId,
        id: FullMsgId,
        new_text: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Deletes messages in `peer` on the server (`revoke = true` for private/group chats).
    fn delete_messages(
        &self,
        account: AccountId,
        peer: PeerId,
        ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Forwards messages from their source dialogs into `(to_peer, to_topic)` honoring attribution.
    fn forward_messages(
        &self,
        account: AccountId,
        ids: &[FullMsgId],
        to_peer: PeerId,
        to_topic: TopicId,
        attribution: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>>;

    /// Sends an explicit `account.updateStatus(offline: true)` packet for Ghost Mode parity.
    fn set_offline_status(&self, account: AccountId) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Enables or disables strict `ReceiveOnlyMode` on outgoing RPCs for `account` (`None` = global).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError`] if policy updates fail.
    fn set_receive_only_mode(
        &self,
        account: Option<AccountId>,
        mode: ToggleState,
    ) -> Result<(), DomainError>;

    /// Subscribes to live Telegram updates (`NewMessage`, `MessageEdited`, `MessagesDeleted`,
    /// `UserStatus`, `UserTyping`) pumped asynchronously for `account`.
    fn subscribe_updates(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>>;

    /// Fetches up to `limit` top dialogs for `account`.
    fn fetch_dialogs(
        &self,
        account: AccountId,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>>;

    /// Fetches custom Telegram chat folder filters (`messages.getDialogFilters`) for `account`.
    fn fetch_folders(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>>;

    /// Signs in a bot session via `BotFather` token (`auth.importBotAuthorization`).
    fn import_bot_token(
        &self,
        session_key: &SessionKeyId,
        bot_token: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>>;

    /// Polls QR token acceptance (`auth.exportLoginToken`) for `session_key`.
    fn poll_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>>;

    /// Uploads and sends a local file or media attachment over `MTProto`.
    #[expect(
        clippy::too_many_arguments,
        reason = "domain TransportPort contract specifies explicit media send parameters"
    )]
    fn send_media_file(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        file_path: &str,
        caption: Option<&str>,
        sound: SendSoundOverride,
        schedule_unix: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>>;

    /// Transmits an explicit server read acknowledgment up to `max_id`.
    fn mark_history_read(
        &self,
        account: AccountId,
        peer: PeerId,
        max_id: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Downloads the attachment of `id` over `MTProto`, streaming optional progress updates.
    fn download_media_file(
        &self,
        account: AccountId,
        id: FullMsgId,
        progress: Option<flume::Sender<TransportTransferProgress>>,
    ) -> BoxFuture<'_, Result<MediaDownloadOutput, DomainError>>;

    /// Fetches the peer's profile/channel avatar bytes if available.
    fn fetch_peer_avatar(
        &self,
        account: AccountId,
        peer: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>>;

    /// Probes latency against `(dc_id, cluster)` over the active transport.
    fn probe_dc_rtt_ms(
        &self,
        dc_id: DcId,
        cluster: DcCluster,
    ) -> BoxFuture<'_, Result<u32, DomainError>>;

    /// Restores persisted `MTProto` sessions from the local vault into active client handles.
    fn restore_sessions(&self) -> BoxFuture<'_, Result<Vec<RestoredSessionInfo>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Encrypted local session & auth-key persistence port implemented by `crates/storage`.
pub trait SessionVaultPort: Send + Sync {
    /// Loads all stored session blobs.
    fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>>;

    /// Atomically persists an encrypted session blob.
    fn save_session(&self, blob: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Deletes a session on logout (`KeysDestroyer` equivalent).
    fn destroy_session(&self, key_id: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>>;
}

/// Anti-Recall, Edit History, Watcher, and Filter persistence port implemented by `crates/storage`.
pub trait ArchiveRepository: Send + Sync {
    /// Persists a batch of deleted messages atomically.
    fn save_deleted_messages(
        &self,
        account: AccountId,
        messages: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Persists a pre-edit revision snapshot.
    fn save_edited_revision(
        &self,
        account: AccountId,
        revision: &MessageRecord,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Reads paginated deleted messages (`ORDER BY message_id DESC LIMIT limit`).
    fn query_deleted_messages(
        &self,
        query: ArchivePageQuery,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>>;

    /// Reads captured edit revisions for a single message (`ORDER BY edit_date DESC`).
    fn query_edit_revisions(
        &self,
        account: AccountId,
        id: FullMsgId,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>>;

    /// Appends a Watcher event and prunes oldest rows beyond 200 per `(account, dialog)`.
    fn record_watcher_event(&self, event: &WatcherEvent) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Appends or closes an online presence session, pruning beyond 200 per `(account, peer)`.
    fn record_online_session(
        &self,
        session: &OnlineSession,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Loads all configured regex filters.
    fn load_filters(&self) -> BoxFuture<'_, Result<Vec<RegexFilterSpec>, DomainError>>;

    /// Persists the regex filter table atomically.
    fn save_filters(&self, filters: &[RegexFilterSpec]) -> BoxFuture<'_, Result<(), DomainError>>;
}

/// Full-text & trigram substring search index port implemented by `crates/storage`.
pub trait SearchIndexPort: Send + Sync {
    /// Indexes or updates message text documents in batch.
    fn index_messages(
        &self,
        account: AccountId,
        messages: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Searches indexed messages matching case-insensitive substring `query`.
    fn search_substrings(
        &self,
        account: AccountId,
        dialog: Option<PeerId>,
        query: &str,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<FullMsgId>, DomainError>>;
}

/// Content-addressed media disk cache & Watched Media ledger port implemented by `crates/storage`.
pub trait MediaCachePort: Send + Sync {
    /// Stores content bytes keyed by `FullMsgId` and returns cache key digest.
    fn put_media(&self, id: FullMsgId, data: Bytes)
    -> BoxFuture<'_, Result<[u8; 32], DomainError>>;

    /// Loads cached bytes for `id` if present.
    fn get_media(&self, id: FullMsgId) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>>;

    /// Purges all cached artifacts belonging to `id` (`Clear Cache` action).
    fn purge_media(&self, id: FullMsgId) -> BoxFuture<'_, Result<(), DomainError>>;
}

/// Atomic settings persistence port (`luxury_settings.json` + `.broken` rescue).
pub trait SettingsRepository: Send + Sync {
    /// Loads validated settings, falling back to defaults while preserving corrupt files as `.broken`.
    fn load_settings(&self) -> BoxFuture<'_, Result<LuxurySettings, DomainError>>;

    /// Persists settings atomically via temp-file + rename.
    fn save_settings(&self, settings: &LuxurySettings) -> BoxFuture<'_, Result<(), DomainError>>;
}

/// Message & chat translation port (`Telegram` / `Google` / `Yandex` / `Native`).
pub trait TranslatorPort: Send + Sync {
    /// Translates `text` into `target_lang` using `provider`.
    fn translate(
        &self,
        provider: TranslatorProvider,
        target_lang: &str,
        text: &str,
    ) -> BoxFuture<'_, Result<String, DomainError>>;
}

/// Audio playback & recording control port implemented over `rodio` + `symphonia` in `crates/core`.
pub trait AudioEnginePort: Send + Sync {
    /// Plays decoded or raw audio bytes for `id` starting at `start_secs`.
    fn play_audio(
        &self,
        id: FullMsgId,
        data: Bytes,
        start_secs: u32,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Toggles pause/resume on the active stream.
    fn set_paused(&self, paused: ToggleState) -> BoxFuture<'_, Result<(), DomainError>>;

    /// Stops playback cleanly.
    fn stop(&self) -> BoxFuture<'_, Result<(), DomainError>>;
}
