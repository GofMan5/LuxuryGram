#![forbid(unsafe_code)]
//! Exhaustive test matrix for [`PreviewLocalTransport`] across all 24 `TransportPort` methods:
//! demo account IDs above `2^52`, demo account isolation, real/auth/global forwarding with exact
//! arguments, and honest demo media errors (no fake success).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use bytes::Bytes;
use luxurygram_core::{PREVIEW_ALT_ACCOUNT_ID, PREVIEW_PRIMARY_ACCOUNT_ID, PreviewLocalTransport};
use luxurygram_domain::{
    AccountId, AccountProfile, AuthState, BoxFuture, DcCluster, DcId, DomainError, FolderSpec,
    ForwardAttribution, FullMsgId, MediaDownloadOutput, MessageRecord, MsgId, PeerId, ProxyConfig,
    RestoredSessionInfo, SendSoundOverride, SessionKeyId, ToggleState, TopicId, TransportDialog,
    TransportPort, TransportTransferProgress, TransportUpdate, WsTransportMode,
};
use parking_lot::Mutex;

#[derive(Default)]
struct RecordingTransport {
    calls: Mutex<Vec<String>>,
    auth_result: Mutex<Option<AuthState>>,
    restored: Mutex<Vec<RestoredSessionInfo>>,
}

impl RecordingTransport {
    fn record(&self, entry: impl Into<String>) {
        self.calls.lock().push(entry.into());
    }

    fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock())
    }
}

impl TransportPort for RecordingTransport {
    fn configure_network(
        &self,
        proxy: ProxyConfig,
        ws_mode: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.record(format!("configure_network:{proxy:?}:{ws_mode:?}"));
        Box::pin(async { Ok(()) })
    }
    fn export_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.record(format!("export_qr_login:{}", session_key.as_str()));
        let auth = self
            .auth_result
            .lock()
            .clone()
            .unwrap_or(AuthState::LoggedOut);
        Box::pin(async move { Ok(auth) })
    }
    fn request_login_code(
        &self,
        session_key: &SessionKeyId,
        phone: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.record(format!(
            "request_login_code:{}:{phone}",
            session_key.as_str()
        ));
        let auth = self
            .auth_result
            .lock()
            .clone()
            .unwrap_or(AuthState::LoggedOut);
        Box::pin(async move { Ok(auth) })
    }
    fn verify_auth_code(
        &self,
        session_key: &SessionKeyId,
        code: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.record(format!("verify_auth_code:{}:{code}", session_key.as_str()));
        let auth = self
            .auth_result
            .lock()
            .clone()
            .unwrap_or(AuthState::LoggedOut);
        Box::pin(async move { Ok(auth) })
    }
    fn verify_2fa_password(
        &self,
        session_key: &SessionKeyId,
        password: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.record(format!(
            "verify_2fa_password:{}:{password}",
            session_key.as_str()
        ));
        let auth = self
            .auth_result
            .lock()
            .clone()
            .unwrap_or(AuthState::LoggedOut);
        Box::pin(async move { Ok(auth) })
    }
    fn fetch_account_profile(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<AccountProfile, DomainError>> {
        self.record(format!("fetch_account_profile:{account}"));
        Box::pin(async {
            Err(DomainError::Unsupported {
                reason: "mock profile",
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
        self.record(format!(
            "fetch_history_page:{account}:{peer}:{topic:?}:{offset_id:?}:{limit}"
        ));
        Box::pin(async { Ok(Vec::new()) })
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
        self.record(format!(
            "send_text_message:{account}:{peer}:{topic:?}:{text}:{reply_to:?}:{sound:?}:{schedule_unix:?}"
        ));
        Box::pin(async { Ok(MsgId::try_new(77).expect("77")) })
    }
    fn edit_message(
        &self,
        account: AccountId,
        id: FullMsgId,
        new_text: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.record(format!("edit_message:{account}:{}:{new_text}", id.msg));
        Box::pin(async { Ok(()) })
    }
    fn delete_messages(
        &self,
        account: AccountId,
        peer: PeerId,
        ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.record(format!("delete_messages:{account}:{peer}:{}", ids.len()));
        Box::pin(async { Ok(()) })
    }
    fn forward_messages(
        &self,
        account: AccountId,
        ids: &[FullMsgId],
        to_peer: PeerId,
        to_topic: TopicId,
        attribution: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>> {
        self.record(format!(
            "forward_messages:{account}:{}:{to_peer}:{to_topic:?}:{attribution:?}",
            ids.len()
        ));
        Box::pin(async { Ok(vec![MsgId::try_new(88).expect("88")]) })
    }
    fn set_offline_status(&self, account: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        self.record(format!("set_offline_status:{account}"));
        Box::pin(async { Ok(()) })
    }
    fn set_receive_only_mode(
        &self,
        account: Option<AccountId>,
        mode: ToggleState,
    ) -> Result<(), DomainError> {
        self.record(format!("set_receive_only_mode:{account:?}:{mode:?}"));
        Ok(())
    }
    fn subscribe_updates(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>> {
        self.record(format!("subscribe_updates:{account}"));
        let (_tx, rx) = flume::bounded(1);
        Box::pin(async move { Ok(rx) })
    }
    fn fetch_dialogs(
        &self,
        account: AccountId,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>> {
        self.record(format!("fetch_dialogs:{account}:{limit}"));
        Box::pin(async { Ok(Vec::new()) })
    }
    fn fetch_folders(
        &self,
        account: AccountId,
    ) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        self.record(format!("fetch_folders:{account}"));
        Box::pin(async { Ok(Vec::new()) })
    }
    fn import_bot_token(
        &self,
        session_key: &SessionKeyId,
        bot_token: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.record(format!(
            "import_bot_token:{}:{bot_token}",
            session_key.as_str()
        ));
        let auth = self
            .auth_result
            .lock()
            .clone()
            .unwrap_or(AuthState::LoggedOut);
        Box::pin(async move { Ok(auth) })
    }
    fn poll_qr_login(
        &self,
        session_key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.record(format!("poll_qr_login:{}", session_key.as_str()));
        let auth = self
            .auth_result
            .lock()
            .clone()
            .unwrap_or(AuthState::LoggedOut);
        Box::pin(async move { Ok(auth) })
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
        self.record(format!(
            "send_media_file:{account}:{peer}:{topic:?}:{file_path}:{caption:?}:{sound:?}:{schedule_unix:?}"
        ));
        Box::pin(async { Ok(MsgId::try_new(99).expect("99")) })
    }
    fn mark_history_read(
        &self,
        account: AccountId,
        peer: PeerId,
        max_id: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.record(format!("mark_history_read:{account}:{peer}:{max_id}"));
        Box::pin(async { Ok(()) })
    }
    fn download_media_file(
        &self,
        account: AccountId,
        id: FullMsgId,
        _progress: Option<flume::Sender<TransportTransferProgress>>,
    ) -> BoxFuture<'_, Result<MediaDownloadOutput, DomainError>> {
        self.record(format!("download_media_file:{account}:{}", id.msg));
        Box::pin(async {
            Err(DomainError::Unsupported {
                reason: "mock download",
            })
        })
    }
    fn fetch_peer_avatar(
        &self,
        account: AccountId,
        peer: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        self.record(format!("fetch_peer_avatar:{account}:{peer}"));
        Box::pin(async { Ok(None) })
    }
    fn probe_dc_rtt_ms(
        &self,
        dc_id: DcId,
        cluster: DcCluster,
    ) -> BoxFuture<'_, Result<u32, DomainError>> {
        self.record(format!("probe_dc_rtt_ms:{dc_id:?}:{cluster:?}"));
        Box::pin(async { Ok(12) })
    }
    fn restore_sessions(&self) -> BoxFuture<'_, Result<Vec<RestoredSessionInfo>, DomainError>> {
        self.record("restore_sessions");
        let list = self.restored.lock().clone();
        Box::pin(async move { Ok(list) })
    }
}

fn block_ready<T>(mut fut: BoxFuture<'_, T>) -> T {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    match Pin::as_mut(&mut fut).poll(&mut cx) {
        Poll::Ready(val) => val,
        Poll::Pending => panic!("expected immediate ready future"),
    }
}

#[test]
fn demo_accounts_never_reach_inner_and_media_fails_honestly() {
    let inner = Arc::new(RecordingTransport::default());
    let wrapper = PreviewLocalTransport::new(Arc::<RecordingTransport>::clone(&inner));
    let peer = PeerId::try_new(100_042).expect("peer");
    let m1 = MsgId::try_new(101).expect("m1");
    let full = FullMsgId::new(peer, m1);

    for raw_acc in [PREVIEW_PRIMARY_ACCOUNT_ID, PREVIEW_ALT_ACCOUNT_ID] {
        let demo = AccountId::try_new(raw_acc).expect("demo");

        let sent = block_ready(wrapper.send_text_message(
            demo,
            peer,
            TopicId::NONE,
            "hi",
            None,
            SendSoundOverride::ForceSilent,
            None,
        ))
        .expect("demo send");
        let media = block_ready(wrapper.send_media_file(
            demo,
            peer,
            TopicId::NONE,
            "pic.png",
            Some("cap"),
            SendSoundOverride::UseDefault,
            None,
        ))
        .expect("demo media send");
        assert!(media.get() > sent.get());

        block_ready(wrapper.edit_message(demo, full, "edited")).expect("demo edit");
        block_ready(wrapper.delete_messages(demo, peer, &[m1])).expect("demo delete");
        let fwd = block_ready(wrapper.forward_messages(
            demo,
            &[full],
            peer,
            TopicId::NONE,
            ForwardAttribution::PreserveAuthor,
        ))
        .expect("demo forward");
        assert_eq!(fwd.len(), 1);
        block_ready(wrapper.set_offline_status(demo)).expect("demo offline");
        wrapper
            .set_receive_only_mode(Some(demo), ToggleState::Enabled)
            .expect("demo receive-only");
        block_ready(wrapper.mark_history_read(demo, peer, m1)).expect("demo read");

        assert_eq!(
            block_ready(wrapper.fetch_history_page(demo, peer, TopicId::NONE, None, 20))
                .expect("hist"),
            Vec::<MessageRecord>::new()
        );
        assert_eq!(
            block_ready(wrapper.fetch_dialogs(demo, 50)).expect("dialogs"),
            Vec::<TransportDialog>::new()
        );
        assert_eq!(
            block_ready(wrapper.fetch_folders(demo)).expect("folders"),
            Vec::<FolderSpec>::new()
        );
        assert!(
            block_ready(wrapper.fetch_peer_avatar(demo, peer))
                .expect("avatar")
                .is_none()
        );

        assert!(matches!(
            block_ready(wrapper.fetch_account_profile(demo)),
            Err(DomainError::Unsupported { .. })
        ));
        assert!(matches!(
            block_ready(wrapper.subscribe_updates(demo)),
            Err(DomainError::Unsupported { .. })
        ));
        assert!(matches!(
            block_ready(wrapper.download_media_file(demo, full, None)),
            Err(DomainError::Unsupported { .. })
        ));
    }

    assert!(
        inner.take_calls().is_empty(),
        "zero demo account-scoped calls may reach inner transport"
    );
}

#[test]
fn real_accounts_auth_and_global_calls_delegate_with_exact_args() {
    let inner = Arc::new(RecordingTransport::default());
    let wrapper = PreviewLocalTransport::new(Arc::<RecordingTransport>::clone(&inner));
    let real = AccountId::try_new(42).expect("real");
    let peer = PeerId::try_new(100_042).expect("peer");
    let m1 = MsgId::try_new(10).expect("m1");
    let full = FullMsgId::new(peer, m1);
    let key = SessionKeyId::try_new("slot-real").expect("key");

    block_ready(wrapper.configure_network(ProxyConfig::System, WsTransportMode::Always))
        .expect("net");
    block_ready(wrapper.export_qr_login(&key)).expect("qr");
    block_ready(wrapper.request_login_code(&key, "+15550001")).expect("code req");
    block_ready(wrapper.verify_auth_code(&key, "12345")).expect("code verify");
    block_ready(wrapper.verify_2fa_password(&key, "secret")).expect("2fa");
    block_ready(wrapper.import_bot_token(&key, "1:abc")).expect("bot");
    block_ready(wrapper.poll_qr_login(&key)).expect("qr poll");
    wrapper
        .set_receive_only_mode(None, ToggleState::Enabled)
        .expect("global ro");
    let _ = block_ready(wrapper.probe_dc_rtt_ms(DcId::DC1, DcCluster::Main)).expect("rtt");
    let _ = block_ready(wrapper.restore_sessions()).expect("restore");

    let _ = block_ready(wrapper.fetch_account_profile(real));
    let _ = block_ready(wrapper.fetch_history_page(real, peer, TopicId::NONE, Some(m1), 25));
    let _ = block_ready(wrapper.send_text_message(
        real,
        peer,
        TopicId::NONE,
        "hello",
        Some(m1),
        SendSoundOverride::ForceWithSound,
        Some(999),
    ));
    let _ = block_ready(wrapper.edit_message(real, full, "upd"));
    let _ = block_ready(wrapper.delete_messages(real, peer, &[m1]));
    let _ = block_ready(wrapper.forward_messages(
        real,
        &[full],
        peer,
        TopicId::NONE,
        ForwardAttribution::HideAuthor,
    ));
    let _ = block_ready(wrapper.set_offline_status(real));
    wrapper
        .set_receive_only_mode(Some(real), ToggleState::Disabled)
        .expect("real ro");
    let _ = block_ready(wrapper.subscribe_updates(real));
    let _ = block_ready(wrapper.fetch_dialogs(real, 40));
    let _ = block_ready(wrapper.fetch_folders(real));
    let _ = block_ready(wrapper.send_media_file(
        real,
        peer,
        TopicId::NONE,
        "doc.pdf",
        Some("cap"),
        SendSoundOverride::ForceSilent,
        Some(1000),
    ));
    let _ = block_ready(wrapper.mark_history_read(real, peer, m1));
    let _ = block_ready(wrapper.download_media_file(real, full, None));
    let _ = block_ready(wrapper.fetch_peer_avatar(real, peer));

    let calls = inner.take_calls();
    for expected in [
        "configure_network:System:Always",
        "export_qr_login:slot-real",
        "request_login_code:slot-real:+15550001",
        "verify_auth_code:slot-real:12345",
        "verify_2fa_password:slot-real:secret",
        "import_bot_token:slot-real:1:abc",
        "poll_qr_login:slot-real",
        "set_receive_only_mode:None:Enabled",
        "probe_dc_rtt_ms:DcId(1):Main",
        "restore_sessions",
        "fetch_account_profile:42",
        "fetch_history_page:42:100042:TopicId(0):Some(MsgId(10)):25",
        "send_text_message:42:100042:TopicId(0):hello:Some(MsgId(10)):ForceWithSound:Some(999)",
        "edit_message:42:10:upd",
        "delete_messages:42:100042:1",
        "forward_messages:42:1:100042:TopicId(0):HideAuthor",
        "set_offline_status:42",
        "set_receive_only_mode:Some(AccountId(42)):Disabled",
        "subscribe_updates:42",
        "fetch_dialogs:42:40",
        "fetch_folders:42",
        "send_media_file:42:100042:TopicId(0):doc.pdf:Some(\"cap\"):ForceSilent:Some(1000)",
        "mark_history_read:42:100042:10",
        "download_media_file:42:10",
        "fetch_peer_avatar:42:100042",
    ] {
        assert!(
            calls.iter().any(|c| c == expected),
            "missing delegated call `{expected}` in {calls:?}"
        );
    }
}

#[test]
fn preview_demo_account_ids_exceed_2_pow_52() {
    let threshold = 1_i64 << 52;
    assert!(PREVIEW_PRIMARY_ACCOUNT_ID > threshold);
    assert!(PREVIEW_ALT_ACCOUNT_ID > threshold);
    assert_ne!(PREVIEW_PRIMARY_ACCOUNT_ID, PREVIEW_ALT_ACCOUNT_ID);
    assert!(AccountId::try_new(PREVIEW_PRIMARY_ACCOUNT_ID).is_ok());
    assert!(AccountId::try_new(PREVIEW_ALT_ACCOUNT_ID).is_ok());
}
