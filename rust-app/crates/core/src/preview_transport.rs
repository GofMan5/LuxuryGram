//! Local transport wrapper for `--preview` mode synthetic accounts (`> 2^52`).
//!
//! Keeps [`crate::engine::CoreEngine`]'s strict `TransportPort` contract intact while isolating
//! synthetic `--preview` demo accounts from the inner `MTProto` adapter. Demo account IDs live
//! strictly above `2^52` so they cannot collide with real Telegram user IDs.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use bytes::Bytes;
use luxurygram_domain::{
    AccountId, AccountProfile, AuthState, BoxFuture, DcCluster, DcId, DomainError, FolderSpec,
    ForwardAttribution, FullMsgId, MediaDownloadOutput, MessageRecord, MsgId, PeerId, ProxyConfig,
    RestoredSessionInfo, SendSoundOverride, SessionKeyId, ToggleState, TopicId, TransportDialog,
    TransportPort, TransportTransferProgress, TransportUpdate, WsTransportMode,
};

/// Synthetic primary demo account ID seeded in `--preview` mode (`> 2^52`).
pub const PREVIEW_PRIMARY_ACCOUNT_ID: i64 = (1_i64 << 52) + 900_001;
/// Synthetic secondary demo account ID seeded in `--preview` mode (`> 2^52`).
pub const PREVIEW_ALT_ACCOUNT_ID: i64 = (1_i64 << 52) + 900_002;
const FIRST_LOCAL_PREVIEW_MSG_ID: i64 = 900_100;

const fn is_seeded_preview_id(account: AccountId) -> bool {
    matches!(
        account.get(),
        PREVIEW_PRIMARY_ACCOUNT_ID | PREVIEW_ALT_ACCOUNT_ID
    )
}

/// Wraps a real [`TransportPort`] and absorbs all account-scoped operations for synthetic
/// `--preview` demo accounts locally, forwarding auth, global network calls, and real-account
/// operations to the inner transport.
pub struct PreviewLocalTransport {
    inner: Arc<dyn TransportPort>,
    next_msg_id: AtomicI64,
}

impl std::fmt::Debug for PreviewLocalTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewLocalTransport")
            .field("next_msg_id", &self.next_msg_id.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl PreviewLocalTransport {
    /// Constructs a preview-safe wrapper around `inner`.
    #[must_use]
    pub fn new(inner: Arc<dyn TransportPort>) -> Self {
        Self {
            inner,
            next_msg_id: AtomicI64::new(FIRST_LOCAL_PREVIEW_MSG_ID),
        }
    }

    fn alloc_local_msg_id(&self) -> Result<MsgId, DomainError> {
        let raw = self.next_msg_id.fetch_add(1, Ordering::Relaxed);
        MsgId::try_new(raw)
    }
}

impl TransportPort for PreviewLocalTransport {
    fn configure_network(
        &self,
        proxy: ProxyConfig,
        ws_mode: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.inner.configure_network(proxy, ws_mode)
    }

    fn export_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.inner.export_qr_login(session_key)
    }

    fn request_login_code(
        &self,
        session_key: &SessionKeyId,
        phone: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.inner.request_login_code(session_key, phone)
    }

    fn verify_auth_code(
        &self,
        session_key: &SessionKeyId,
        code: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.inner.verify_auth_code(session_key, code)
    }

    fn verify_2fa_password(
        &self,
        session_key: &SessionKeyId,
        password: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.inner.verify_2fa_password(session_key, password)
    }

    fn fetch_account_profile(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<AccountProfile, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async {
                Err(DomainError::Unsupported {
                    reason: "preview demo account has no remote profile",
                })
            });
        }
        self.inner.fetch_account_profile(account)
    }

    fn fetch_history_page(
        &self,
        account: AccountId,
        peer: PeerId,
        topic: TopicId,
        offset_id: Option<MsgId>,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(Vec::new()) });
        }
        self.inner
            .fetch_history_page(account, peer, topic, offset_id, limit)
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
        if is_seeded_preview_id(account) {
            let res = self.alloc_local_msg_id();
            return Box::pin(async move { res });
        }
        self.inner
            .send_text_message(account, peer, topic, text, reply_to, sound, schedule_unix)
    }

    fn edit_message(
        &self,
        account: AccountId,
        id: FullMsgId,
        new_text: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(()) });
        }
        self.inner.edit_message(account, id, new_text)
    }

    fn delete_messages(
        &self,
        account: AccountId,
        peer: PeerId,
        ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(()) });
        }
        self.inner.delete_messages(account, peer, ids)
    }

    fn forward_messages(
        &self,
        account: AccountId,
        ids: &[FullMsgId],
        to_peer: PeerId,
        to_topic: TopicId,
        attribution: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>> {
        if is_seeded_preview_id(account) {
            let mut allocated = Vec::with_capacity(ids.len());
            for _ in ids {
                match self.alloc_local_msg_id() {
                    Ok(id) => allocated.push(id),
                    Err(err) => return Box::pin(async move { Err(err) }),
                }
            }
            return Box::pin(async move { Ok(allocated) });
        }
        self.inner
            .forward_messages(account, ids, to_peer, to_topic, attribution)
    }

    fn set_offline_status(&self, account: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(()) });
        }
        self.inner.set_offline_status(account)
    }

    fn set_receive_only_mode(
        &self,
        account: Option<AccountId>,
        mode: ToggleState,
    ) -> Result<(), DomainError> {
        if account.is_some_and(is_seeded_preview_id) {
            return Ok(());
        }
        self.inner.set_receive_only_mode(account, mode)
    }

    fn subscribe_updates(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async {
                Err(DomainError::Unsupported {
                    reason: "preview demo account has no live update stream",
                })
            });
        }
        self.inner.subscribe_updates(account)
    }

    fn fetch_dialogs(
        &self,
        account: AccountId,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(Vec::new()) });
        }
        self.inner.fetch_dialogs(account, limit)
    }

    fn fetch_folders(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(Vec::new()) });
        }
        self.inner.fetch_folders(account)
    }

    fn import_bot_token(
        &self,
        session_key: &SessionKeyId,
        bot_token: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.inner.import_bot_token(session_key, bot_token)
    }

    fn poll_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.inner.poll_qr_login(session_key)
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
        if is_seeded_preview_id(account) {
            let res = self.alloc_local_msg_id();
            return Box::pin(async move { res });
        }
        self.inner.send_media_file(
            account,
            peer,
            topic,
            file_path,
            caption,
            sound,
            schedule_unix,
        )
    }

    fn mark_history_read(
        &self,
        account: AccountId,
        peer: PeerId,
        max_id: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(()) });
        }
        self.inner.mark_history_read(account, peer, max_id)
    }

    fn download_media_file(
        &self,
        account: AccountId,
        id: FullMsgId,
        progress: Option<flume::Sender<TransportTransferProgress>>,
    ) -> BoxFuture<'_, Result<MediaDownloadOutput, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async {
                Err(DomainError::Unsupported {
                    reason: "remote media download unavailable for preview demo account",
                })
            });
        }
        self.inner.download_media_file(account, id, progress)
    }

    fn fetch_peer_avatar(
        &self,
        account: AccountId,
        peer: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        if is_seeded_preview_id(account) {
            return Box::pin(async { Ok(None) });
        }
        self.inner.fetch_peer_avatar(account, peer)
    }

    fn probe_dc_rtt_ms(
        &self,
        dc_id: DcId,
        cluster: DcCluster,
    ) -> BoxFuture<'_, Result<u32, DomainError>> {
        self.inner.probe_dc_rtt_ms(dc_id, cluster)
    }

    fn restore_sessions(&self) -> BoxFuture<'_, Result<Vec<RestoredSessionInfo>, DomainError>> {
        self.inner.restore_sessions()
    }
}
