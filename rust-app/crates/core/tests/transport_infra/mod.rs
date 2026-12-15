//! Recording infrastructure mock exclusive to `transport_wiring` integration tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_core::{CoreEngine, CorePorts, EngineStartMode, StoragePorts};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, ArchivePageQuery, ArchiveRepository,
    AudioEnginePort, AuthState, BoxFuture, ClockPort, DcCluster, DcId, DomainError, FolderSpec,
    ForwardAttribution, FullMsgId, LuxurySettings, MediaCachePort, MediaDownloadOutput,
    MessageRecord, MsgId, OnlineSession, PeerId, ProxyConfig, RegexFilterSpec, SearchIndexPort,
    SendSoundOverride, SessionBlob, SessionKeyId, SessionVaultPort, SettingsRepository,
    ToggleState, TopicId, TranslatorPort, TranslatorProvider, TransportDialog, TransportPort,
    TransportTransferProgress, TransportUpdate, WatcherEvent, WsTransportMode,
};
use parking_lot::Mutex;

pub(crate) fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).expect("valid account id")
}

pub(crate) fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).expect("valid msg id")
}

#[derive(Default)]
pub(crate) struct RpcLog {
    pub(crate) calls: Mutex<Vec<String>>,
    pub(crate) next_server_id: AtomicI64,
}

impl RpcLog {
    fn push(&self, label: impl Into<String>) {
        self.calls.lock().push(label.into());
    }
}

struct RecordingClock(AtomicU64);

impl ClockPort for RecordingClock {
    fn now_unix_secs(&self) -> i64 {
        i64::try_from(self.0.load(Ordering::Relaxed)).unwrap_or(1_765_000_000)
    }
    fn monotonic_nanos(&self) -> u64 {
        self.0.fetch_add(1_000_000, Ordering::Relaxed)
    }
}

struct RecordingInfra {
    log: Arc<RpcLog>,
}

impl SessionVaultPort for RecordingInfra {
    fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_session(&self, _b: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn destroy_session(&self, _k: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl ArchiveRepository for RecordingInfra {
    fn save_deleted_messages(
        &self,
        _a: AccountId,
        _m: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn save_edited_revision(
        &self,
        _a: AccountId,
        _r: &MessageRecord,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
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
        _a: AccountId,
        _id: FullMsgId,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn record_watcher_event(&self, _e: &WatcherEvent) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn record_online_session(&self, _s: &OnlineSession) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn load_filters(&self) -> BoxFuture<'_, Result<Vec<RegexFilterSpec>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_filters(&self, _f: &[RegexFilterSpec]) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl SearchIndexPort for RecordingInfra {
    fn index_messages(
        &self,
        _a: AccountId,
        _m: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn search_substrings(
        &self,
        _a: AccountId,
        _d: Option<PeerId>,
        _q: &str,
        _l: u16,
    ) -> BoxFuture<'_, Result<Vec<FullMsgId>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl SettingsRepository for RecordingInfra {
    fn load_settings(&self) -> BoxFuture<'_, Result<LuxurySettings, DomainError>> {
        Box::pin(async { Ok(LuxurySettings::default()) })
    }
    fn save_settings(&self, _s: &LuxurySettings) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl MediaCachePort for RecordingInfra {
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

impl TranslatorPort for RecordingInfra {
    fn translate(
        &self,
        _p: TranslatorProvider,
        _l: &str,
        text: &str,
    ) -> BoxFuture<'_, Result<String, DomainError>> {
        let out = text.to_owned();
        Box::pin(async move { Ok(out) })
    }
}

impl AudioEnginePort for RecordingInfra {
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

impl TransportPort for RecordingInfra {
    fn configure_network(
        &self,
        _p: ProxyConfig,
        _ws: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn export_qr_login(&self, _k: &SessionKeyId) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async { Ok(AuthState::LoggedOut) })
    }
    fn request_login_code(
        &self,
        _k: &SessionKeyId,
        _p: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::AwaitingCode {
                phone_masked: CompactString::const_new("+1"),
                code_length: 5,
            })
        })
    }
    fn verify_auth_code(
        &self,
        _k: &SessionKeyId,
        code: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.log.push(format!("verify_auth_code:{code}"));
        Box::pin(async {
            Ok(AuthState::AwaitingPassword {
                hint: Some(CompactString::const_new("pet")),
            })
        })
    }
    fn verify_2fa_password(
        &self,
        _k: &SessionKeyId,
        _pw: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.log.push("verify_2fa_password");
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
        self.log.push(format!("fetch_account_profile:{}", id.get()));
        Box::pin(async move {
            Ok(AccountProfile {
                id,
                session_key: SessionKeyId::default_profile(),
                display_name: CompactString::const_new("Live User"),
                username: Some(CompactString::const_new("live_user")),
                phone_masked: CompactString::const_new("+1 *** **77"),
                is_premium: true,
                home_dc: DcId::DC203,
                unread_count: 0,
                network_power: AccountNetworkPower::Online,
            })
        })
    }
    fn fetch_history_page(
        &self,
        _a: AccountId,
        _p: PeerId,
        _t: TopicId,
        _o: Option<MsgId>,
        _l: u16,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn send_text_message(
        &self,
        _a: AccountId,
        _p: PeerId,
        _t: TopicId,
        text: &str,
        _r: Option<MsgId>,
        sound: SendSoundOverride,
        _sched: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        self.log.push(format!("send_text_message:{text}:{sound:?}"));
        let id = self.log.next_server_id.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move { Ok(msg(id)) })
    }
    fn edit_message(
        &self,
        _a: AccountId,
        id: FullMsgId,
        new_text: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.log
            .push(format!("edit_message:{}:{new_text}", id.msg.get()));
        Box::pin(async { Ok(()) })
    }
    fn delete_messages(
        &self,
        _a: AccountId,
        _p: PeerId,
        ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.log.push(format!("delete_messages:{}", ids.len()));
        Box::pin(async { Ok(()) })
    }
    fn forward_messages(
        &self,
        _a: AccountId,
        ids: &[FullMsgId],
        _to_p: PeerId,
        _to_t: TopicId,
        attr: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>> {
        self.log
            .push(format!("forward_messages:{}:{attr:?}", ids.len()));
        let base = self
            .log
            .next_server_id
            .fetch_add(i64::try_from(ids.len()).unwrap_or(1), Ordering::Relaxed);
        let out: Vec<MsgId> = (0..ids.len())
            .map(|ix| msg(base + i64::try_from(ix).unwrap_or(0)))
            .collect();
        Box::pin(async move { Ok(out) })
    }
    fn set_offline_status(&self, a: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        self.log.push(format!("set_offline_status:{}", a.get()));
        Box::pin(async { Ok(()) })
    }
    fn set_receive_only_mode(
        &self,
        _a: Option<AccountId>,
        mode: ToggleState,
    ) -> Result<(), DomainError> {
        self.log.push(format!("set_receive_only_mode:{mode:?}"));
        Ok(())
    }
    fn subscribe_updates(
        &self,
        _a: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>> {
        let (_tx, rx) = flume::bounded(2);
        Box::pin(async move { Ok(rx) })
    }
    fn fetch_dialogs(
        &self,
        _a: AccountId,
        _l: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn fetch_folders(&self, _a: AccountId) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn import_bot_token(
        &self,
        _k: &SessionKeyId,
        _t: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(900_001),
            })
        })
    }
    fn poll_qr_login(&self, _k: &SessionKeyId) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async { Ok(AuthState::LoggedOut) })
    }
    fn send_media_file(
        &self,
        _a: AccountId,
        _p: PeerId,
        _t: TopicId,
        _fp: &str,
        _c: Option<&str>,
        _s: SendSoundOverride,
        _sch: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        let id = self.log.next_server_id.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move { Ok(msg(id)) })
    }
    fn mark_history_read(
        &self,
        _a: AccountId,
        _p: PeerId,
        _m: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn download_media_file(
        &self,
        _a: AccountId,
        id: FullMsgId,
        _p: Option<flume::Sender<TransportTransferProgress>>,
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
        _a: AccountId,
        _p: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        Box::pin(async { Ok(None) })
    }
    fn probe_dc_rtt_ms(&self, _dc: DcId, _c: DcCluster) -> BoxFuture<'_, Result<u32, DomainError>> {
        Box::pin(async { Ok(12) })
    }
}

pub(crate) fn start_recording_engine() -> (CoreEngine, Arc<RpcLog>) {
    let log = Arc::new(RpcLog {
        calls: Mutex::new(Vec::new()),
        next_server_id: AtomicI64::new(5000),
    });
    let infra = Arc::new(RecordingInfra {
        log: Arc::<RpcLog>::clone(&log),
    });
    let transport: Arc<dyn TransportPort> = Arc::<RecordingInfra>::clone(&infra);
    let sessions: Arc<dyn SessionVaultPort> = Arc::<RecordingInfra>::clone(&infra);
    let archive: Arc<dyn ArchiveRepository> = Arc::<RecordingInfra>::clone(&infra);
    let search: Arc<dyn SearchIndexPort> = Arc::<RecordingInfra>::clone(&infra);
    let settings: Arc<dyn SettingsRepository> = Arc::<RecordingInfra>::clone(&infra);
    let media_cache: Arc<dyn MediaCachePort> = Arc::<RecordingInfra>::clone(&infra);
    let translator: Arc<dyn TranslatorPort> = Arc::<RecordingInfra>::clone(&infra);
    let audio: Arc<dyn AudioEnginePort> = infra;
    let ports = CorePorts {
        clock: Arc::new(RecordingClock(AtomicU64::new(1_765_000_000))),
        transport,
        storage: StoragePorts {
            sessions,
            archive,
            search,
            settings,
        },
        media_cache,
        translator,
        audio,
    };
    let engine = CoreEngine::start(ports, EngineStartMode::PreviewWorkspace).expect("start engine");
    (engine, log)
}
