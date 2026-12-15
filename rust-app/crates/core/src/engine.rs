//! Central `CoreEngine` command loop wiring Ghost Mode, Anti-Recall, Watcher, Filters,
//! `SoA` timeline, multi-account orchestration, storage writer, and `ArcSwap<UiSnapshot>`.

use core::fmt;
use std::sync::Arc;
use std::thread::JoinHandle;

use compact_str::CompactString;
use foldhash::{HashMap, HashMapExt, HashSet, HashSetExt};
use luxurygram_domain::{
    AccountId, AudioEnginePort, AuthState, ClockPort, CoreCommand, CoreEvent, DomainError,
    FullMsgId, FunStatSnapshot, GeneralToggles, LuxurySettings, MediaCachePort, PeerId, SpyToggles,
    ToggleState, TopicId, TranslatorPort, TransportPort, UiSnapshot,
};
use luxurygram_l10n::Locale;
use parking_lot::Mutex;

use crate::accounts::MultiAccountManager;
use crate::engine_dispatch::handle_command;
use crate::engine_downloads::DownloadsManager;
use crate::engine_features::PlayerController;
use crate::engine_preview::{
    DialogEntry, SnapshotInputs, build_ui_snapshot, proxy_to_webapp_config, resolve_locale,
};
use crate::engine_seed::{PreviewSeedData, seed_preview_workspace};
use crate::engine_updates::{EngineAsyncMsg, apply_async_msg, spawn_account_update_listener};
use crate::error::CoreError;
use crate::filters::FilterEngine;
use crate::funstat::FunStatClient;
use crate::ghost::{GhostEngine, LUXURY_WORKER_INTERVAL, LuxuryWorker, OfflineStatusSender};
use crate::runtime::{
    ComputeBudget, EngineHandles, RuntimePools, SnapshotPublisher, StoragePorts, StorageWriteOp,
    StorageWriterActor, create_engine_buses,
};
use crate::timeline::TimelineManager;
use crate::watcher::AntiRecallAndWatcher;
use crate::webapp_proxy::WebAppLoopbackProxy;

/// Infrastructure port bundle injected into [`CoreEngine::start`].
#[derive(Clone)]
pub struct CorePorts {
    /// Deterministic/wall clock source.
    pub clock: Arc<dyn ClockPort>,
    /// `MTProto` RPC & transport adapter.
    pub transport: Arc<dyn TransportPort>,
    /// Storage adapters bundled for the sequential writer actor.
    pub storage: StoragePorts,
    /// Media cache & purge port.
    pub media_cache: Arc<dyn MediaCachePort>,
    /// Translation provider adapter.
    pub translator: Arc<dyn TranslatorPort>,
    /// Audio playback engine adapter.
    pub audio: Arc<dyn AudioEnginePort>,
}

impl fmt::Debug for CorePorts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CorePorts").finish_non_exhaustive()
    }
}

/// Startup state mode for [`CoreEngine::start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant core startup profile"
)]
pub enum EngineStartMode {
    /// Start cleanly with persisted settings/sessions awaiting Telegram auth.
    Live,
    /// Seed a pre-login inspection workspace so UI panes work before sign-in.
    PreviewWorkspace,
}

struct TransportOfflineSender {
    transport: Arc<dyn TransportPort>,
}

impl OfflineStatusSender for TransportOfflineSender {
    fn send_offline_packet(
        &self,
        account: AccountId,
    ) -> luxurygram_domain::BoxFuture<'_, Result<(), DomainError>> {
        self.transport.set_offline_status(account)
    }
}

pub(crate) struct EngineState {
    pub(crate) ports: CorePorts,
    pub(crate) pools: RuntimePools,
    pub(crate) publisher: SnapshotPublisher,
    pub(crate) storage_actor: Option<StorageWriterActor>,
    pub(crate) luxury_worker: Arc<LuxuryWorker>,
    pub(crate) webapp_proxy: Option<WebAppLoopbackProxy>,
    pub(crate) async_tx: flume::Sender<EngineAsyncMsg>,
    pub(crate) subscribed_accounts: HashSet<AccountId>,
    pub(crate) downloads: DownloadsManager,
    pub(crate) player: PlayerController,
    pub(crate) funstat: FunStatSnapshot,
    pub(crate) funstat_client: FunStatClient,
    pub(crate) hidden_entries_revealed: ToggleState,
    pub(crate) selected_messages: Vec<FullMsgId>,
    pub(crate) auth: AuthState,
    pub(crate) accounts: MultiAccountManager,
    pub(crate) ghost: GhostEngine,
    pub(crate) timeline: TimelineManager,
    pub(crate) watcher: AntiRecallAndWatcher,
    pub(crate) filters: FilterEngine,
    pub(crate) settings: LuxurySettings,
    pub(crate) folders: Vec<luxurygram_domain::FolderSpec>,
    pub(crate) dialogs: Vec<DialogEntry>,
    pub(crate) active_folder_id: i32,
    pub(crate) active_chat: Option<PeerId>,
    pub(crate) active_topic: TopicId,
    pub(crate) revision_counts: HashMap<FullMsgId, u16>,
    pub(crate) translations: HashMap<FullMsgId, CompactString>,
    pub(crate) pending_msg_seq: i64,
    pub(crate) last_rtt_ms: u32,
    pub(crate) last_db_read_us: u64,
    pub(crate) last_search_us: u64,
}

/// Running `LuxuryGram` application engine with wait-free `ArcSwap<UiSnapshot>` publishing.
pub struct CoreEngine {
    handles: EngineHandles,
    worker_join: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for CoreEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreEngine")
            .field("generation", &self.handles.load_snapshot().generation)
            .finish_non_exhaustive()
    }
}

impl CoreEngine {
    /// Initializes runtime pools, loads persisted state, and starts the command loop thread.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if Tokio/Rayon pools, storage actor, engine thread creation,
    /// or preview workspace seeding fails.
    pub fn start(ports: CorePorts, mode: EngineStartMode) -> Result<Self, CoreError> {
        let budget = ComputeBudget::detect();
        let pools = RuntimePools::build(budget)?;
        let (cmd_tx, cmd_rx, evt_tx, evt_rx) = create_engine_buses();
        let storage_actor = StorageWriterActor::spawn(ports.storage.clone(), evt_tx.clone())?;
        let publisher = SnapshotPublisher::new(UiSnapshot::default(), evt_tx);
        let handles = EngineHandles {
            command_tx: cmd_tx,
            event_rx: evt_rx,
            snapshot: publisher.snapshot_arc(),
            budget,
        };
        let (async_tx, async_rx) = flume::bounded::<EngineAsyncMsg>(512);
        let mut state =
            build_initial_engine_state(ports, pools, publisher, storage_actor, async_tx, mode)?;
        if mode == EngineStartMode::Live
            && let Some(active_acc) = state.accounts.active_account()
        {
            spawn_account_update_listener(&mut state, active_acc);
        }
        state.publish_snapshot(0);

        let loop_handles = handles.clone();
        let worker_join = std::thread::Builder::new()
            .name("luxury-core-engine".to_owned())
            .spawn(move || run_command_loop(&cmd_rx, &async_rx, &loop_handles, &mut state))
            .map_err(|err| CoreError::RuntimeSetup {
                component: "core-engine",
                detail: err.to_string(),
            })?;

        Ok(Self {
            handles,
            worker_join: Mutex::new(Some(worker_join)),
        })
    }

    /// Returns wait-free UI/application handles (`command_tx`, `event_rx`, `ArcSwap<UiSnapshot>`).
    #[must_use]
    pub fn handles(&self) -> EngineHandles {
        self.handles.clone()
    }

    /// Dispatches one command non-blockingly over the bounded command bus.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ChannelUnavailable`] if the bounded command queue is full or closed.
    pub fn try_send(&self, cmd: CoreCommand) -> Result<(), CoreError> {
        self.handles.try_send(cmd)
    }

    /// Loads the latest immutable [`UiSnapshot`] in wait-free fashion.
    #[must_use]
    pub fn load_snapshot(&self) -> Arc<UiSnapshot> {
        self.handles.load_snapshot()
    }

    /// Requests graceful engine shutdown and waits for the command thread to exit.
    pub fn shutdown(&self) {
        let _ = self.handles.command_tx.send(CoreCommand::Shutdown);
        if let Some(join) = self.worker_join.lock().take() {
            let _ = join.join();
        }
    }
}

impl Drop for CoreEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn build_initial_engine_state(
    ports: CorePorts,
    pools: RuntimePools,
    publisher: SnapshotPublisher,
    storage_actor: StorageWriterActor,
    async_tx: flume::Sender<EngineAsyncMsg>,
    mode: EngineStartMode,
) -> Result<EngineState, CoreError> {
    let settings = pools
        .tokio_handle()
        .block_on(ports.storage.settings.load_settings())
        .unwrap_or_default();
    let loaded_filters = pools
        .tokio_handle()
        .block_on(ports.storage.archive.load_filters())
        .unwrap_or_default();
    let mut accounts = MultiAccountManager::new();
    let mut ghost = GhostEngine::new(settings.ghost.clone());
    ghost.force_cli_ghost(ToggleState::Disabled);
    let mut timeline = TimelineManager::new();
    let mut watcher = AntiRecallAndWatcher::new();
    let mut filters = FilterEngine::new();
    configure_filters_from_settings(&mut filters, &settings);
    if !loaded_filters.is_empty() {
        filters.reload_rules(loaded_filters);
    }
    let mut folders = Vec::new();
    let mut dialogs = Vec::new();
    let mut revision_counts = HashMap::new();
    let seed_data = if mode == EngineStartMode::PreviewWorkspace {
        seed_preview_workspace(
            &mut accounts,
            &mut timeline,
            &mut watcher,
            &mut filters,
            &mut folders,
            &mut dialogs,
            &mut revision_counts,
        )?
    } else {
        PreviewSeedData::default()
    };
    let receive_only = if settings.spy.contains(SpyToggles::RECEIVE_ONLY_MODE) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let _ = ports.transport.set_receive_only_mode(None, receive_only);
    let remember_all = if settings
        .general
        .contains(GeneralToggles::REMEMBER_ALL_PLAYBACK_POSITIONS)
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let mut downloads = DownloadsManager::default();
    downloads.seed_items(seed_data.downloads);
    let mut player = PlayerController::new(remember_all);
    player.seed_snapshot(seed_data.player);
    let webapp_proxy = if settings
        .general
        .contains(GeneralToggles::WEBAPP_PROXY_BYPASS)
    {
        WebAppLoopbackProxy::start_on(&pools.tokio_handle(), proxy_to_webapp_config(&settings)).ok()
    } else {
        None
    };
    let luxury_worker = Arc::new(LuxuryWorker::new());
    spawn_luxury_worker(&pools, &luxury_worker, &ports.transport, &settings);
    Ok(EngineState {
        ports,
        pools,
        publisher,
        storage_actor: Some(storage_actor),
        luxury_worker,
        webapp_proxy,
        async_tx,
        subscribed_accounts: HashSet::new(),
        downloads,
        player,
        funstat: seed_data.funstat,
        funstat_client: FunStatClient::default(),
        hidden_entries_revealed: ToggleState::Disabled,
        selected_messages: Vec::new(),
        auth: AuthState::LoggedOut,
        accounts,
        ghost,
        timeline,
        watcher,
        filters,
        settings,
        folders,
        dialogs,
        active_folder_id: 0,
        active_chat: seed_data.active_chat,
        active_topic: TopicId::NONE,
        revision_counts,
        translations: HashMap::new(),
        pending_msg_seq: -1,
        last_rtt_ms: 42,
        last_db_read_us: 0,
        last_search_us: 0,
    })
}

fn spawn_luxury_worker(
    pools: &RuntimePools,
    worker: &Arc<LuxuryWorker>,
    transport: &Arc<dyn TransportPort>,
    settings: &LuxurySettings,
) {
    let worker_arc = Arc::clone(worker);
    let sender: Arc<dyn OfflineStatusSender> = Arc::new(TransportOfflineSender {
        transport: Arc::clone(transport),
    });
    let fallback_flags = settings.ghost.global.flags;
    pools.tokio_handle().spawn(async move {
        worker_arc
            .run_loop(
                LUXURY_WORKER_INTERVAL,
                move |_acc| {
                    fallback_flags
                        .contains(luxurygram_domain::GhostFlags::SEND_OFFLINE_AFTER_ONLINE)
                },
                sender,
            )
            .await;
    });
}

pub(crate) fn configure_filters_from_settings(
    filters: &mut FilterEngine,
    settings: &LuxurySettings,
) {
    let hide_blocked = if settings.general.contains(GeneralToggles::HIDE_FROM_BLOCKED) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let zalgo = if settings.general.contains(GeneralToggles::FILTER_ZALGO) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    filters.configure_switches(
        ToggleState::Enabled,
        ToggleState::Enabled,
        hide_blocked,
        zalgo,
    );
}

fn run_command_loop(
    cmd_rx: &flume::Receiver<CoreCommand>,
    async_rx: &flume::Receiver<EngineAsyncMsg>,
    handles: &EngineHandles,
    state: &mut EngineState,
) {
    enum LoopEvent {
        Cmd(Result<Box<CoreCommand>, flume::RecvError>),
        Async(Result<EngineAsyncMsg, flume::RecvError>),
    }

    loop {
        let next = flume::Selector::new()
            .recv(cmd_rx, |res| LoopEvent::Cmd(res.map(Box::new)))
            .recv(async_rx, LoopEvent::Async)
            .wait();
        let queue_depth = handles.pending_commands();
        match next {
            LoopEvent::Cmd(Ok(cmd)) => {
                if handle_command(state, *cmd, queue_depth) {
                    break;
                }
            }
            LoopEvent::Cmd(Err(_)) => break,
            LoopEvent::Async(Ok(msg)) => {
                apply_async_msg(state, msg);
                for _ in 0..64 {
                    match async_rx.try_recv() {
                        Ok(extra) => apply_async_msg(state, extra),
                        Err(_) => break,
                    }
                }
                state.publish_snapshot(queue_depth);
            }
            LoopEvent::Async(Err(_)) => {}
        }
    }
    state.luxury_worker.stop();
    if let Some(proxy) = state.webapp_proxy.take() {
        proxy.shutdown();
    }
    if let Some(actor) = state.storage_actor.take() {
        let _ = actor.flush();
        actor.shutdown();
    }
}

impl EngineState {
    pub(crate) fn publish_snapshot(&mut self, queue_depth: usize) {
        let rekeys = self.timeline.drain_rekeys();
        let downloads = self.downloads.snapshot(self.accounts.active_account());
        let player = self.player.snapshot();
        let funstat = self.funstat.clone();
        let snapshot = build_ui_snapshot(SnapshotInputs {
            auth: &self.auth,
            accounts: &self.accounts,
            ghost: &self.ghost,
            timeline: &self.timeline,
            watcher: &self.watcher,
            filters: &self.filters,
            settings: &self.settings,
            folders: &self.folders,
            dialogs: &self.dialogs,
            active_folder_id: self.active_folder_id,
            active_chat: self.active_chat,
            active_topic: self.active_topic,
            revision_counts: &self.revision_counts,
            translations: &self.translations,
            rekeys,
            downloads,
            player,
            funstat,
            hidden_entries_revealed: self.hidden_entries_revealed,
            telemetry: luxurygram_domain::TelemetrySnapshot {
                last_frame_us: 0,
                rendered_feed_rows: 0,
                total_feed_rows: 0,
                core_queue_depth: queue_depth,
                db_read_us: self.last_db_read_us,
                search_us: self.last_search_us,
                rss_kib: 0,
            },
            last_rtt_ms: self.last_rtt_ms,
        });
        let _ = self.publisher.publish(snapshot);
    }

    pub(crate) fn persist_settings(&self) {
        if let Some(actor) = &self.storage_actor {
            let _ = actor.enqueue(StorageWriteOp::SaveSettings(Box::new(
                self.settings.clone(),
            )));
        }
    }

    pub(crate) fn emit_toast(&self, msg: CompactString) {
        self.publisher.emit(CoreEvent::Toast { message: msg });
    }

    pub(crate) fn emit_error(&self, err: &dyn core::fmt::Display) {
        self.publisher.emit(CoreEvent::RecoverableError {
            summary: CompactString::from(err.to_string()),
        });
    }

    pub(crate) fn locale(&self) -> Locale {
        resolve_locale(&self.settings)
    }

    pub(crate) fn current_session_key(&self) -> luxurygram_domain::SessionKeyId {
        self.accounts
            .active_account()
            .and_then(|id| self.accounts.get(id))
            .map_or_else(
                || luxurygram_domain::SessionKeyId::try_new("data").expect("valid default key"),
                |p| p.session_key.clone(),
            )
    }
}
