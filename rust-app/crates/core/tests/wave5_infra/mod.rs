//! Wave 5 infrastructure mock supporting live updates, bot login, progress transfers, and guards.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_core::{CoreEngine, CorePorts, EngineStartMode, StoragePorts};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, ArchivePageQuery, ArchiveRepository,
    AudioEnginePort, AuthState, BoxFuture, ClockPort, DcCluster, DcId, DialogFilterFlags,
    DialogRowFlags, DomainError, FolderIcon, FolderSpec, ForwardAttribution, FullMsgId,
    LuxurySettings, MediaCachePort, MediaDownloadOutput, MessageRecord, MsgId, OnlineSession,
    PeerId, ProxyConfig, RegexFilterSpec, SearchIndexPort, SendSoundOverride, SessionBlob,
    SessionKeyId, SessionVaultPort, SettingsRepository, ToggleState, TopicId, TranslatorPort,
    TranslatorProvider, TransportDialog, TransportPort, TransportTransferProgress, TransportUpdate,
    WatcherEvent, WsTransportMode,
};
use parking_lot::Mutex;

pub(crate) fn acc(raw: i64) -> AccountId {
    AccountId::try_new(raw).expect("valid account id")
}

pub(crate) fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).expect("valid peer id")
}

pub(crate) fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).expect("valid msg id")
}

pub(crate) struct Wave5State {
    pub(crate) calls: Mutex<Vec<String>>,
    pub(crate) updates_tx: flume::Sender<TransportUpdate>,
    updates_rx: Mutex<Option<flume::Receiver<TransportUpdate>>>,
    next_msg_id: AtomicI64,
}

impl Wave5State {
    pub(crate) fn new() -> Self {
        let (tx, rx) = flume::bounded(64);
        Self {
            calls: Mutex::new(Vec::new()),
            updates_tx: tx,
            updates_rx: Mutex::new(Some(rx)),
            next_msg_id: AtomicI64::new(9100),
        }
    }

    fn log(&self, entry: impl Into<String>) {
        self.calls.lock().push(entry.into());
    }
}

struct Wave5Clock(AtomicU64);

impl ClockPort for Wave5Clock {
    fn now_unix_secs(&self) -> i64 {
        i64::try_from(self.0.load(Ordering::Relaxed)).unwrap_or(1_765_000_000)
    }
    fn monotonic_nanos(&self) -> u64 {
        self.0.fetch_add(1_000_000, Ordering::Relaxed)
    }
}

struct Wave5Infra {
    state: Arc<Wave5State>,
}

impl SessionVaultPort for Wave5Infra {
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

impl ArchiveRepository for Wave5Infra {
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

impl SearchIndexPort for Wave5Infra {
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

impl SettingsRepository for Wave5Infra {
    fn load_settings(&self) -> BoxFuture<'_, Result<LuxurySettings, DomainError>> {
        Box::pin(async { Ok(LuxurySettings::default()) })
    }
    fn save_settings(&self, _s: &LuxurySettings) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl MediaCachePort for Wave5Infra {
    fn put_media(&self, id: FullMsgId, _d: Bytes) -> BoxFuture<'_, Result<[u8; 32], DomainError>> {
        self.state.log(format!("put_media:{}", id.msg.get()));
        Box::pin(async { Ok([1_u8; 32]) })
    }
    fn get_media(&self, _id: FullMsgId) -> BoxFuture<'_, Result<Option<Bytes>, DomainError>> {
        Box::pin(async { Ok(None) })
    }
    fn purge_media(&self, id: FullMsgId) -> BoxFuture<'_, Result<(), DomainError>> {
        self.state.log(format!("purge_media:{}", id.msg.get()));
        Box::pin(async { Ok(()) })
    }
}

impl TranslatorPort for Wave5Infra {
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

impl AudioEnginePort for Wave5Infra {
    fn play_audio(
        &self,
        _id: FullMsgId,
        _d: Bytes,
        _s: u32,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn set_paused(&self, p: ToggleState) -> BoxFuture<'_, Result<(), DomainError>> {
        self.state.log(format!("audio_set_paused:{p:?}"));
        Box::pin(async { Ok(()) })
    }
    fn stop(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

impl TransportPort for Wave5Infra {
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
        Box::pin(async { Ok(AuthState::LoggedOut) })
    }
    fn verify_auth_code(
        &self,
        _k: &SessionKeyId,
        _c: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(700_001),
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
                account: acc(700_001),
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
                display_name: CompactString::const_new("Luxury Bot"),
                username: Some(CompactString::const_new("LuxuryTestBot")),
                phone_masked: CompactString::const_new("bot"),
                is_premium: true,
                home_dc: DcId::DC1,
                unread_count: 2,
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
        _s: SendSoundOverride,
        _sch: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        self.state.log(format!("send_text:{text}"));
        let next = self.state.next_msg_id.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move { Ok(msg(next)) })
    }
    fn edit_message(
        &self,
        _a: AccountId,
        id: FullMsgId,
        _t: &str,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.state.log(format!("edit_message:{}", id.msg.get()));
        Box::pin(async { Ok(()) })
    }
    fn delete_messages(
        &self,
        _a: AccountId,
        _p: PeerId,
        _ids: &[MsgId],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.state.log("delete_messages");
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
        self.state.log("forward_messages");
        Box::pin(async { Ok(vec![msg(9150)]) })
    }
    fn set_offline_status(&self, _a: AccountId) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
    fn set_receive_only_mode(
        &self,
        _a: Option<AccountId>,
        mode: ToggleState,
    ) -> Result<(), DomainError> {
        self.state.log(format!("set_receive_only_mode:{mode:?}"));
        Ok(())
    }
    fn subscribe_updates(
        &self,
        a: AccountId,
    ) -> BoxFuture<'_, Result<flume::Receiver<TransportUpdate>, DomainError>> {
        self.state.log(format!("subscribe_updates:{}", a.get()));
        let maybe_rx = self.state.updates_rx.lock().take();
        Box::pin(async move {
            Ok(maybe_rx.unwrap_or_else(|| {
                let (_tx, rx) = flume::bounded(1);
                rx
            }))
        })
    }
    fn fetch_dialogs(
        &self,
        a: AccountId,
        _l: u16,
    ) -> BoxFuture<'_, Result<Vec<TransportDialog>, DomainError>> {
        self.state.log(format!("fetch_dialogs:{}", a.get()));
        Box::pin(async {
            Ok(vec![
                TransportDialog {
                    peer: peer(501),
                    topic: TopicId::NONE,
                    title: CompactString::const_new("Live Unread Admin Group"),
                    username: Some(CompactString::const_new("live_admin")),
                    preview: CompactString::const_new("Incoming live item"),
                    last_message_unix: 1_765_000_200,
                    top_message_id: Some(msg(12)),
                    unread_count: 3,
                    unread_mentions: 1,
                    is_pinned: false,
                    is_muted: false,
                    is_online: true,
                    admin: ToggleState::Enabled,
                    folder_ids: vec![0, 5],
                    status_label: CompactString::const_new("142 members"),
                    dialog_flags: DialogRowFlags::ONLINE,
                },
                TransportDialog {
                    peer: peer(502),
                    topic: TopicId::NONE,
                    title: CompactString::const_new("Older Read Chat"),
                    username: None,
                    preview: CompactString::const_new("Read earlier"),
                    last_message_unix: 1_765_000_100,
                    top_message_id: Some(msg(8)),
                    unread_count: 0,
                    unread_mentions: 0,
                    is_pinned: true,
                    is_muted: false,
                    is_online: false,
                    admin: ToggleState::Disabled,
                    folder_ids: vec![0],
                    status_label: CompactString::const_new("last seen recently"),
                    dialog_flags: DialogRowFlags::PINNED | DialogRowFlags::IS_CONTACT,
                },
            ])
        })
    }
    fn fetch_folders(&self, a: AccountId) -> BoxFuture<'_, Result<Vec<FolderSpec>, DomainError>> {
        self.state.log(format!("fetch_folders:{}", a.get()));
        Box::pin(async {
            Ok(vec![FolderSpec {
                id: 5,
                title: CompactString::const_new("Admin"),
                icon: FolderIcon::Groups,
                unread_count: 3,
                has_unmuted_unread: true,
                flags: DialogFilterFlags::GROUPS,
                pinned_peers: Vec::new(),
                include_peers: vec![peer(501)],
                exclude_peers: Vec::new(),
                color_id: Some(1),
            }])
        })
    }
    fn import_bot_token(
        &self,
        _k: &SessionKeyId,
        token: &str,
    ) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.state.log(format!("import_bot_token:{token}"));
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(700_001),
            })
        })
    }
    fn poll_qr_login(&self, _k: &SessionKeyId) -> BoxFuture<'_, Result<AuthState, DomainError>> {
        self.state.log("poll_qr_login");
        Box::pin(async {
            Ok(AuthState::Authorized {
                account: acc(700_001),
            })
        })
    }
    fn send_media_file(
        &self,
        _a: AccountId,
        _p: PeerId,
        _t: TopicId,
        fp: &str,
        _c: Option<&str>,
        _s: SendSoundOverride,
        _sch: Option<i64>,
    ) -> BoxFuture<'_, Result<MsgId, DomainError>> {
        self.state.log(format!("send_media_file:{fp}"));
        let next = self.state.next_msg_id.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move { Ok(msg(next)) })
    }
    fn mark_history_read(
        &self,
        _a: AccountId,
        p: PeerId,
        m: MsgId,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.state
            .log(format!("mark_history_read:{}:{}", p.get(), m.get()));
        Box::pin(async { Ok(()) })
    }
    fn download_media_file(
        &self,
        _a: AccountId,
        id: FullMsgId,
        progress: Option<flume::Sender<TransportTransferProgress>>,
    ) -> BoxFuture<'_, Result<MediaDownloadOutput, DomainError>> {
        Box::pin(async move {
            if let Some(tx) = progress {
                let _ = tx
                    .send_async(TransportTransferProgress {
                        id,
                        bytes_done: 5,
                        bytes_total: Some(11),
                    })
                    .await;
            }
            Ok(MediaDownloadOutput {
                id,
                bytes: Bytes::from_static(b"hello-media"),
                file_name: Some(CompactString::const_new("clip.mp4")),
                mime_type: Some(CompactString::const_new("video/mp4")),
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
        Box::pin(async { Ok(18) })
    }
}

pub(crate) fn start_wave5_engine(mode: EngineStartMode) -> (CoreEngine, Arc<Wave5State>) {
    let state = Arc::new(Wave5State::new());
    let infra = Arc::new(Wave5Infra {
        state: Arc::clone(&state),
    });
    let ports = CorePorts {
        clock: Arc::new(Wave5Clock(AtomicU64::new(1_765_000_000))),
        transport: Arc::<Wave5Infra>::clone(&infra),
        storage: StoragePorts {
            sessions: Arc::<Wave5Infra>::clone(&infra),
            archive: Arc::<Wave5Infra>::clone(&infra),
            search: Arc::<Wave5Infra>::clone(&infra),
            settings: Arc::<Wave5Infra>::clone(&infra),
        },
        media_cache: Arc::<Wave5Infra>::clone(&infra),
        translator: Arc::<Wave5Infra>::clone(&infra),
        audio: infra,
    };
    let engine = CoreEngine::start(ports, mode).expect("start wave5 engine");
    (engine, state)
}
