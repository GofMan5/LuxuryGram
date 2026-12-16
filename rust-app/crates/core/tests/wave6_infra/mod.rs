//! Infrastructure mock exclusive to `wave6_parity` integration tests.

mod fixtures;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_core::{CoreEngine, CorePorts, EngineStartMode, StoragePorts};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, ArchivePageQuery, ArchiveRepository,
    AudioEnginePort, AuthState, BoxFuture, ClockPort, DcCluster, DcId, DialogFilterFlags,
    DomainError, FolderIcon, FolderSpec, ForwardAttribution, FullMsgId, LuxurySettings,
    MediaCachePort, MediaDownloadOutput, MessageRecord, MsgId, OnlineSession, PeerId, ProxyConfig,
    RegexFilterSpec, SearchIndexPort, SendSoundOverride, SessionBlob, SessionKeyId,
    SessionVaultPort, SettingsRepository, ToggleState, TopicId, TranslatorPort, TranslatorProvider,
    TransportDialog, TransportPort, TransportTransferProgress, TransportUpdate, WatcherEvent,
    WsTransportMode,
};
use parking_lot::Mutex;

pub(crate) use self::fixtures::peer;
use self::fixtures::{dummy_bytes, msg, sample_dialogs, sample_history};

pub(crate) fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).expect("valid account id")
}

pub(crate) struct Wave6State {
    pub(crate) calls: Mutex<Vec<String>>,
    pub(crate) poll_calls: AtomicU32,
}

impl Wave6State {
    fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            poll_calls: AtomicU32::new(0),
        }
    }

    fn log(&self, entry: impl Into<String>) {
        self.calls.lock().push(entry.into());
    }
}

struct Wave6Clock(AtomicU64);

impl ClockPort for Wave6Clock {
    fn now_unix_secs(&self) -> i64 {
        i64::try_from(self.0.load(Ordering::Relaxed)).unwrap_or(1_765_000_000)
    }
    fn monotonic_nanos(&self) -> u64 {
        self.0.fetch_add(1_000_000, Ordering::Relaxed)
    }
}

struct Wave6Infra {
    state: Arc<Wave6State>,
}

impl SessionVaultPort for Wave6Infra {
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

impl ArchiveRepository for Wave6Infra {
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

impl SearchIndexPort for Wave6Infra {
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

impl SettingsRepository for Wave6Infra {
    fn load_settings(&self) -> BoxFuture<'_, Result<LuxurySettings, DomainError>> {
        Box::pin(async { Ok(LuxurySettings::default()) })
    }
    fn save_settings(&self, _s: &LuxurySettings) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl MediaCachePort for Wave6Infra {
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

impl TranslatorPort for Wave6Infra {
    fn translate(
        &self,
        _p: TranslatorProvider,
        _l: &str,
        t: &str,
    ) -> BoxFuture<'_, Result<String, DomainError>> {
        let out = t.to_owned();
        Box::pin(async move { Ok(out) })
    }
}

impl AudioEnginePort for Wave6Infra {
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

impl TransportPort for Wave6Infra {
    fn configure_network(
        &self,
        _p: ProxyConfig,
        _ws: WsTransportMode,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn export_qr_login(&self, _k: &SessionKeyId) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.state.log("export_qr_login");
        Box::pin(async {
            Ok(AuthState::QrTokenPending {
                login_url: "tg://login?token=auto".to_owned(),
                expires_at_unix: 1_765_000_030,
            })
        })
    }
    fn request_login_code(
        &self,
        _k: &SessionKeyId,
        _p: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async { Ok(AuthState::LoggedOut) })
    }
    fn verify_auth_code(
        &self,
        _k: &SessionKeyId,
        _c: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(800_001),
            })
        })
    }
    fn verify_2fa_password(
        &self,
        _k: &SessionKeyId,
        _pw: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(800_001),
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
                display_name: CompactString::const_new("Андрей"),
                username: Some(CompactString::const_new("andrey")),
                phone_masked: CompactString::const_new("+7 *** **11"),
                is_premium: true,
                home_dc: DcId::try_new(2).unwrap_or(DcId::DC1),
                unread_count: 8,
                network_power: AccountNetworkPower::Online,
            })
        })
    }
    fn fetch_history_page(
        &self,
        _a: AccountId,
        p: PeerId,
        _t: TopicId,
        _o: Option<MsgId>,
        _l: u16,
    ) -> BoxFuture<'_, Result<Vec<MessageRecord>, DomainError>> {
        Box::pin(async move { Ok(sample_history(p)) })
    }
    fn send_text_message(
        &self,
        _a: AccountId,
        _p: PeerId,
        _t: TopicId,
        _tx: &str,
        _r: Option<MsgId>,
        _s: SendSoundOverride,
        _sc: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        Box::pin(async { Ok(msg(50)) })
    }
    fn edit_message(
        &self,
        _a: AccountId,
        _id: FullMsgId,
        _t: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn delete_messages(
        &self,
        _a: AccountId,
        _p: PeerId,
        _ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn forward_messages(
        &self,
        _a: AccountId,
        _ids: &[FullMsgId],
        _tp: PeerId,
        _tt: TopicId,
        _at: ForwardAttribution,
    ) -> BoxFuture<'_, Result<Vec<MsgId>, DomainError>> {
        Box::pin(async { Ok(vec![msg(51)]) })
    }
    fn set_offline_status(&self, _a: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn set_receive_only_mode(
        &self,
        _a: Option<AccountId>,
        _mode: ToggleState,
    ) -> Result<(), DomainError> {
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
        Box::pin(async { Ok(sample_dialogs()) })
    }
    fn fetch_folders(&self, _a: AccountId) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        Box::pin(async {
            Ok(vec![FolderSpec {
                id: 10,
                title: CompactString::const_new("Личные"),
                icon: FolderIcon::Contacts,
                unread_count: 0,
                has_unmuted_unread: false,
                flags: DialogFilterFlags::CONTACTS
                    | DialogFilterFlags::EXCLUDE_MUTED
                    | DialogFilterFlags::EXCLUDE_ARCHIVED,
                pinned_peers: Vec::new(),
                include_peers: Vec::new(),
                exclude_peers: Vec::new(),
                color_id: Some(3),
            }])
        })
    }
    fn import_bot_token(
        &self,
        _k: &SessionKeyId,
        _t: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async { Ok(AuthState::LoggedOut) })
    }
    fn poll_qr_login(&self, _k: &SessionKeyId) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.state.poll_calls.fetch_add(1, Ordering::Relaxed);
        self.state.log("poll_qr_login");
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(800_001),
            })
        })
    }
    fn send_media_file(
        &self,
        _a: AccountId,
        _p: PeerId,
        _t: TopicId,
        _fp: &str,
        _c: Option<&str>,
        _s: SendSoundOverride,
        _sc: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        Box::pin(async { Ok(msg(52)) })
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
        self.state
            .log(format!("download_media_file:{}", id.msg.get()));
        Box::pin(async move {
            Ok(MediaDownloadOutput {
                id,
                bytes: dummy_bytes(),
                file_name: None,
                mime_type: Some(CompactString::const_new("image/jpeg")),
            })
        })
    }
    fn fetch_peer_avatar(
        &self,
        _a: AccountId,
        p: PeerId,
    ) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        self.state.log(format!("fetch_peer_avatar:{}", p.get()));
        Box::pin(async move { Ok(Some(Bytes::from(format!("avatar-{}", p.get())))) })
    }
    fn probe_dc_rtt_ms(&self, _dc: DcId, _c: DcCluster) -> BoxFuture<'_, Result<u32, DomainError>> {
        Box::pin(async { Ok(27) })
    }
}

pub(crate) fn start_wave6_live_engine() -> (CoreEngine, Arc<Wave6State>) {
    let state = Arc::new(Wave6State::new());
    let infra = Arc::new(Wave6Infra {
        state: Arc::clone(&state),
    });
    let ports = CorePorts {
        clock: Arc::new(Wave6Clock(AtomicU64::new(1_765_000_000))),
        transport: Arc::<Wave6Infra>::clone(&infra),
        storage: StoragePorts {
            sessions: Arc::<Wave6Infra>::clone(&infra),
            archive: Arc::<Wave6Infra>::clone(&infra),
            search: Arc::<Wave6Infra>::clone(&infra),
            settings: Arc::<Wave6Infra>::clone(&infra),
        },
        media_cache: Arc::<Wave6Infra>::clone(&infra),
        translator: Arc::<Wave6Infra>::clone(&infra),
        audio: infra,
    };
    let engine = CoreEngine::start(ports, EngineStartMode::Live).expect("start wave6 engine");
    (engine, state)
}
