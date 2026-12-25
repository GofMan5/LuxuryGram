//! Mock infrastructure bundle exclusive to `runtime_engine` integration tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_core::{CorePorts, StoragePorts};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, ArchivePageQuery, ArchiveRepository,
    AudioEnginePort, AuthState, BoxFuture, ClockPort, DcCluster, DcId, DomainError, FolderSpec,
    ForwardAttribution, FullMsgId, LuxurySettings, MediaCachePort, MediaDownloadOutput,
    MessageRecord, MsgId, OnlineSession, PeerId, ProxyConfig, RegexFilterSpec, RestoredSessionInfo,
    SearchIndexPort, SendSoundOverride, SessionBlob, SessionKeyId, SessionVaultPort,
    SettingsRepository, ToggleState, TopicId, TranslatorPort, TranslatorProvider, TransportDialog,
    TransportPort, TransportTransferProgress, TransportUpdate, WatcherEvent, WsTransportMode,
};
use parking_lot::Mutex;

pub(crate) fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).unwrap_or_else(|e| panic!("valid account id {raw}: {e}"))
}

pub(crate) fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).unwrap_or_else(|e| panic!("valid msg id {raw}: {e}"))
}

#[derive(Clone)]
pub(crate) struct MockStorageState {
    pub(crate) writes: Arc<Mutex<Vec<&'static str>>>,
    pub(crate) settings: Arc<Mutex<LuxurySettings>>,
    pub(crate) restored_sessions: Arc<Mutex<Vec<RestoredSessionInfo>>>,
    pub(crate) dialogs: Arc<Mutex<Vec<TransportDialog>>>,
    pub(crate) qr_exports: Arc<AtomicU64>,
    pub(crate) send_text_calls: Arc<AtomicU64>,
    pub(crate) edit_calls: Arc<AtomicU64>,
}

struct MockClock(AtomicU64);

impl ClockPort for MockClock {
    fn now_unix_secs(&self) -> i64 {
        i64::try_from(self.0.load(Ordering::Relaxed)).unwrap_or(1_765_000_000)
    }

    fn monotonic_nanos(&self) -> u64 {
        self.0.fetch_add(1_000_000, Ordering::Relaxed)
    }
}

struct MockInfra {
    storage: MockStorageState,
}

impl SessionVaultPort for MockInfra {
    fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_session(&self, _blob: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("save_session");
        Box::pin(async { Ok(()) })
    }
    fn destroy_session(&self, _key: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("destroy_session");
        Box::pin(async { Ok(()) })
    }
}

impl ArchiveRepository for MockInfra {
    fn save_deleted_messages(
        &self,
        _acc: AccountId,
        _msgs: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("save_deleted");
        Box::pin(async { Ok(()) })
    }
    fn save_edited_revision(
        &self,
        _acc: AccountId,
        _rev: &MessageRecord,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("save_edit");
        Box::pin(async { Ok(()) })
    }
    fn query_deleted_messages(
        &self,
        _q: ArchivePageQuery,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn query_edit_revisions(
        &self,
        _acc: AccountId,
        _id: FullMsgId,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn record_watcher_event(&self, _ev: &WatcherEvent) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("watcher_event");
        Box::pin(async { Ok(()) })
    }
    fn record_online_session(&self, _s: &OnlineSession) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("online_session");
        Box::pin(async { Ok(()) })
    }
    fn load_filters(&self) -> BoxFuture<'_, Result<Vec<RegexFilterSpec>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_filters(&self, _filters: &[RegexFilterSpec]) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("save_filters");
        Box::pin(async { Ok(()) })
    }
}

impl SearchIndexPort for MockInfra {
    fn index_messages(
        &self,
        _acc: AccountId,
        _msgs: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("index_messages");
        Box::pin(async { Ok(()) })
    }
    fn search_substrings(
        &self,
        _acc: AccountId,
        _d: Option<PeerId>,
        _q: &str,
        _l: u16,
    ) -> BoxFuture<'_, Result<Vec<FullMsgId>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl SettingsRepository for MockInfra {
    fn load_settings(&self) -> BoxFuture<'_, Result<LuxurySettings, DomainError>> {
        let s = self.storage.settings.lock().clone();
        Box::pin(async move { Ok(s) })
    }
    fn save_settings(&self, settings: &LuxurySettings) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.writes.lock().push("save_settings");
        *self.storage.settings.lock() = settings.clone();
        Box::pin(async { Ok(()) })
    }
}

impl TransportPort for MockInfra {
    fn configure_network(
        &self,
        _proxy: ProxyConfig,
        _ws_mode: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn export_qr_login(
        &self,
        _key: &SessionKeyId,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.storage.qr_exports.fetch_add(1, Ordering::Relaxed);
        Box::pin(async {
            Ok(AuthState::QrTokenPending {
                login_url: "tg://login?token=mock".to_owned(),
                expires_at_unix: 1_765_000_030,
            })
        })
    }
    fn request_login_code(
        &self,
        _key: &SessionKeyId,
        _phone: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::AwaitingCode {
                phone_masked: CompactString::from("+1 *** **99"),
                code_length: 5,
            })
        })
    }
    fn verify_auth_code(
        &self,
        _key: &SessionKeyId,
        _code: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(900_001),
            })
        })
    }
    fn verify_2fa_password(
        &self,
        _key: &SessionKeyId,
        _password: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(900_001),
            })
        })
    }
    fn fetch_account_profile(
        &self,
        id: AccountId,
    ) -> BoxFuture<'_, Result<AccountProfile, DomainError>> {
        Box::pin(async move {
            Ok(AccountProfile {
                id,
                session_key: SessionKeyId::default_profile(),
                display_name: CompactString::from("Tester"),
                username: None,
                phone_masked: CompactString::from("+1 *** **99"),
                is_premium: false,
                home_dc: DcId::DC1,
                unread_count: 0,
                network_power: AccountNetworkPower::Online,
            })
        })
    }
    fn fetch_history_page(
        &self,
        _acc: AccountId,
        _peer: PeerId,
        _topic: TopicId,
        _off: Option<MsgId>,
        _limit: u16,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn send_text_message(
        &self,
        _acc: AccountId,
        _peer: PeerId,
        _topic: TopicId,
        _text: &str,
        _reply_to: Option<MsgId>,
        _sound: SendSoundOverride,
        _schedule_unix: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        self.storage.send_text_calls.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(msg(7001)) })
    }
    fn edit_message(
        &self,
        _acc: AccountId,
        _id: FullMsgId,
        _new_text: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.storage.edit_calls.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(()) })
    }
    fn delete_messages(
        &self,
        _acc: AccountId,
        _peer: PeerId,
        _ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn forward_messages(
        &self,
        _acc: AccountId,
        ids: &[FullMsgId],
        _to_peer: PeerId,
        _to_topic: TopicId,
        _attr: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>> {
        let len = ids.len();
        Box::pin(async move {
            Ok((0..len)
                .map(|ix| msg(8001 + i64::try_from(ix).unwrap_or(0)))
                .collect())
        })
    }
    fn set_offline_status(&self, _acc: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn set_receive_only_mode(
        &self,
        _acc: Option<AccountId>,
        _mode: ToggleState,
    ) -> Result<(), DomainError> {
        Ok(())
    }
    fn subscribe_updates(
        &self,
        _acc: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>> {
        let (_tx, rx) = flume::bounded(2);
        Box::pin(async move { Ok(rx) })
    }
    fn fetch_dialogs(
        &self,
        _acc: AccountId,
        _limit: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>> {
        let items = self.storage.dialogs.lock().clone();
        Box::pin(async move { Ok(items) })
    }
    fn fetch_folders(
        &self,
        _acc: AccountId,
    ) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn import_bot_token(
        &self,
        _key: &SessionKeyId,
        _token: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(900_001),
            })
        })
    }
    fn poll_qr_login(&self, _key: &SessionKeyId) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::QrTokenPending {
                login_url: "tg://login?token=mock".to_owned(),
                expires_at_unix: 1_765_000_030,
            })
        })
    }
    fn send_media_file(
        &self,
        _acc: AccountId,
        _peer: PeerId,
        _topic: TopicId,
        _file_path: &str,
        _caption: Option<&str>,
        _sound: SendSoundOverride,
        _schedule_unix: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        Box::pin(async { Ok(msg(7002)) })
    }
    fn mark_history_read(
        &self,
        _acc: AccountId,
        _peer: PeerId,
        _max_id: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn download_media_file(
        &self,
        _acc: AccountId,
        id: FullMsgId,
        _progress: Option<flume::Sender<TransportTransferProgress>>,
    ) -> BoxFuture<'_, Result<MediaDownloadOutput, DomainError>> {
        Box::pin(async move {
            Ok(MediaDownloadOutput {
                id,
                bytes: Bytes::from_static(b"mock"),
                file_name: None,
                mime_type: None,
            })
        })
    }
    fn fetch_peer_avatar(
        &self,
        _acc: AccountId,
        _peer: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        Box::pin(async { Ok(None) })
    }
    fn probe_dc_rtt_ms(&self, _dc: DcId, _c: DcCluster) -> BoxFuture<'_, Result<u32, DomainError>> {
        Box::pin(async { Ok(24) })
    }
    fn restore_sessions(&self) -> BoxFuture<'_, Result<Vec<RestoredSessionInfo>, DomainError>> {
        let sessions = self.storage.restored_sessions.lock().clone();
        Box::pin(async move { Ok(sessions) })
    }
}

impl MediaCachePort for MockInfra {
    fn put_media(&self, _id: FullMsgId, _d: Bytes) -> BoxFuture<'_, Result<[u8; 32], DomainError>> {
        Box::pin(async { Ok([0_u8; 32]) })
    }
    fn get_media(&self, _id: FullMsgId) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        Box::pin(async { Ok(None) })
    }
    fn purge_media(&self, _id: FullMsgId) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl TranslatorPort for MockInfra {
    fn translate(
        &self,
        _p: TranslatorProvider,
        _lang: &str,
        text: &str,
    ) -> BoxFuture<'_, Result<String, DomainError>> {
        let out = format!("[en] {text}");
        Box::pin(async move { Ok(out) })
    }
}

impl AudioEnginePort for MockInfra {
    fn play_audio(
        &self,
        _id: FullMsgId,
        _d: Bytes,
        _s: u32,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn set_paused(&self, _p: ToggleState) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn stop(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

pub(crate) fn mock_core_ports() -> (CorePorts, MockStorageState) {
    let storage = MockStorageState {
        writes: Arc::new(Mutex::new(Vec::new())),
        settings: Arc::new(Mutex::new(LuxurySettings::default())),
        restored_sessions: Arc::new(Mutex::new(Vec::new())),
        dialogs: Arc::new(Mutex::new(Vec::new())),
        qr_exports: Arc::new(AtomicU64::new(0)),
        send_text_calls: Arc::new(AtomicU64::new(0)),
        edit_calls: Arc::new(AtomicU64::new(0)),
    };
    let infra = Arc::new(MockInfra {
        storage: storage.clone(),
    });
    let ports = CorePorts {
        clock: Arc::new(MockClock(AtomicU64::new(1_765_000_000))),
        transport: Arc::<MockInfra>::clone(&infra),
        storage: StoragePorts {
            sessions: Arc::<MockInfra>::clone(&infra),
            archive: Arc::<MockInfra>::clone(&infra),
            search: Arc::<MockInfra>::clone(&infra),
            settings: Arc::<MockInfra>::clone(&infra),
        },
        media_cache: Arc::<MockInfra>::clone(&infra),
        translator: Arc::<MockInfra>::clone(&infra),
        audio: infra,
    };
    (ports, storage)
}
