//! Concrete storage, `MTProto`, translator, audio, and [`CoreEngine`] bootstrap & smoke checks.

use std::io::{self, Write as _};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use luxurygram_core::{
    CoreEngine, CorePorts, EngineStartMode, MultiTranslator, PreviewLocalTransport,
    RodioSymphoniaAudio, StoragePorts,
};
use luxurygram_domain::{
    ClockPort, CoreCommand, GeneralToggles, SessionVaultPort, ToggleState, TransportPort,
};
use luxurygram_l10n::contains_legacy_brand;
use luxurygram_mtproto::{
    LUXURY_PRODUCT_NAME, LUXURY_PRODUCT_VERSION, LuxuryMtprotoAdapter, MtprotoConfig,
};
use luxurygram_storage::{
    DiskMediaCache, JsonSettingsRepository, RedbArchiveRepository, TantivySearchIndex,
    TdesktopSessionVault,
};
use luxurygram_ui::UiBridge;
use serde::Serialize;

use crate::assets::verify_embedded_brand_assets;
use crate::cli::{ExecutionMode, LaunchOptions};
use crate::paths::{AppPaths, DisposableWorkdir, resolve_workdir};

const SNAPSHOT_SYNC_TIMEOUT: Duration = Duration::from_millis(750);
const SNAPSHOT_POLL_STEP: Duration = Duration::from_millis(2);

#[derive(Debug, Clone, Copy)]
struct WallClock {
    started: Instant,
}

impl WallClock {
    fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl ClockPort for WallClock {
    fn now_unix_secs(&self) -> i64 {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0_u64, |d| d.as_secs());
        i64::try_from(secs).unwrap_or(i64::MAX)
    }

    fn monotonic_nanos(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

/// Live application engine, transport handle, and lock-free UI bridge produced at startup.
#[derive(Debug)]
pub(crate) struct BootstrappedRuntime {
    pub(crate) engine: Arc<CoreEngine>,
    pub(crate) transport: Arc<LuxuryMtprotoAdapter>,
    pub(crate) ui_bridge: UiBridge,
    pub(crate) plugins_enabled: ToggleState,
    pub(crate) paths: AppPaths,
    _temp_guard: Option<DisposableWorkdir>,
}

/// Structured summary emitted by `--headless-smoke` after exercising real core/UI wiring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SmokeReport {
    pub(crate) product: &'static str,
    pub(crate) version: &'static str,
    pub(crate) profile_key: String,
    pub(crate) plugins_enabled: ToggleState,
    pub(crate) start_mode: &'static str,
    pub(crate) cli_ghost_forced: ToggleState,
    pub(crate) ui_scale_percent: u16,
    pub(crate) effective_ghost_suppressed: ToggleState,
    pub(crate) snapshot_generation: u64,
    pub(crate) dialog_count: usize,
    pub(crate) icon_dimensions: [u32; 2],
    pub(crate) icon_bytes: usize,
    pub(crate) brand_clean: bool,
}

/// Wires concrete `storage`, `mtproto`, translator, and audio adapters into [`CoreEngine`].
///
/// # Errors
///
/// Returns an error if directories, encrypted `redb` databases, `Tantivy` index, or `CoreEngine`
/// runtime pools fail to initialize.
pub(crate) fn boot_runtime(launch: &LaunchOptions) -> Result<BootstrappedRuntime> {
    let (workdir, temp_guard) = resolve_workdir(launch)?;
    let paths = AppPaths::from_workdir(workdir, launch.profile_key.clone());
    paths.ensure_directories()?;

    let (ports, transport) = open_core_ports(&paths, launch.start_mode)?;
    let engine = Arc::new(
        CoreEngine::start(ports, launch.start_mode).context("failed starting CoreEngine")?,
    );

    apply_cli_overrides(&engine, launch)?;

    tracing::info!(
        product = LUXURY_PRODUCT_NAME,
        version = LUXURY_PRODUCT_VERSION,
        profile = paths.profile_key.as_str(),
        plugins_enabled = launch.plugins_enabled.is_enabled(),
        preview = launch.start_mode == EngineStartMode::PreviewWorkspace,
        ghost_override = launch.ghost_override.is_enabled(),
        scale_override = ?launch.scale_percent,
        "LuxuryGram core engine booted"
    );

    let handles = engine.handles();
    let ui_bridge = UiBridge::new(handles.snapshot, handles.command_tx, handles.event_rx);

    Ok(BootstrappedRuntime {
        engine,
        transport,
        ui_bridge,
        plugins_enabled: launch.plugins_enabled,
        paths,
        _temp_guard: temp_guard,
    })
}

fn open_core_ports(
    paths: &AppPaths,
    start_mode: EngineStartMode,
) -> Result<(CorePorts, Arc<LuxuryMtprotoAdapter>)> {
    let vault = Arc::new(
        TdesktopSessionVault::open(&paths.tdata_dir).with_context(|| {
            format!(
                "failed opening tdesktop tdata vault at {}",
                paths.tdata_dir.display()
            )
        })?,
    );
    let archive = Arc::new(
        RedbArchiveRepository::open(&paths.archive_path).with_context(|| {
            format!(
                "failed opening archive database at {}",
                paths.archive_path.display()
            )
        })?,
    );
    let search = Arc::new(
        TantivySearchIndex::open_in_dir(&paths.search_dir).with_context(|| {
            format!(
                "failed opening Tantivy search index at {}",
                paths.search_dir.display()
            )
        })?,
    );
    let settings_repo = Arc::new(JsonSettingsRepository::new(&paths.settings_path));
    let initial_settings = settings_repo
        .load_sync()
        .context("failed loading LuxurySettings JSON")?;

    let media_cache = Arc::new(DiskMediaCache::open(&paths.media_cache_dir).with_context(
        || {
            format!(
                "failed opening media cache at {}",
                paths.media_cache_dir.display()
            )
        },
    )?);

    let vault_for_storage: Arc<dyn SessionVaultPort> = Arc::<TdesktopSessionVault>::clone(&vault);
    let vault_for_mtproto: Arc<dyn SessionVaultPort> = vault;
    let transport = Arc::new(LuxuryMtprotoAdapter::new(
        MtprotoConfig::from_env_optional(),
        Some(vault_for_mtproto),
    ));
    let raw_transport: Arc<dyn TransportPort> = Arc::<LuxuryMtprotoAdapter>::clone(&transport);
    let transport_port: Arc<dyn TransportPort> = if start_mode == EngineStartMode::PreviewWorkspace
    {
        Arc::new(PreviewLocalTransport::new(raw_transport))
    } else {
        raw_transport
    };

    let remember_audio = if initial_settings
        .general
        .contains(GeneralToggles::REMEMBER_ALL_PLAYBACK_POSITIONS)
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let ports = CorePorts {
        clock: Arc::new(WallClock::new()),
        transport: transport_port,
        storage: StoragePorts {
            sessions: vault_for_storage,
            archive,
            search,
            settings: settings_repo,
        },
        media_cache,
        translator: Arc::new(MultiTranslator::default()),
        audio: Arc::new(RodioSymphoniaAudio::new(remember_audio)),
    };
    Ok((ports, transport))
}

fn apply_cli_overrides(engine: &CoreEngine, launch: &LaunchOptions) -> Result<()> {
    let want_ghost = launch.ghost_override == ToggleState::Enabled;
    if !want_ghost && launch.scale_percent.is_none() {
        return Ok(());
    }

    let current = engine.load_snapshot();
    let base_gen = current.generation;
    let mut next_settings = current.control_center.settings.clone();
    if want_ghost {
        next_settings.ghost.cli_forced = true;
    }
    if let Some(scale) = launch.scale_percent {
        next_settings.ui_scale_percent = scale;
    }

    engine
        .try_send(CoreCommand::UpdateSettings(next_settings))
        .context("failed dispatching CLI startup overrides to CoreEngine")?;
    wait_for_snapshot_bump(engine, base_gen)?;
    Ok(())
}

fn wait_for_snapshot_bump(engine: &CoreEngine, base_gen: u64) -> Result<()> {
    let deadline = Instant::now() + SNAPSHOT_SYNC_TIMEOUT;
    while Instant::now() < deadline {
        if engine.load_snapshot().generation > base_gen {
            return Ok(());
        }
        thread::sleep(SNAPSHOT_POLL_STEP);
    }
    bail!("timed out waiting for CoreEngine snapshot generation advance past {base_gen}");
}

/// Runs non-GUI end-to-end verification across brand assets, storage, `MTProto`, `CoreEngine`,
/// and `UiBridge`.
///
/// # Errors
///
/// Returns an error if embedded brand assets fail verification, runtime wiring fails,
/// command dispatch fails, or `UiSnapshot` fails to advance cleanly.
pub(crate) fn run_headless_smoke(launch: &LaunchOptions) -> Result<SmokeReport> {
    let icon_meta = verify_embedded_brand_assets()?;
    let mut smoke_launch = launch.clone();
    smoke_launch.execution = ExecutionMode::HeadlessSmoke;

    let runtime = boot_runtime(&smoke_launch)?;
    let _transport_sessions = runtime.transport.transfer_tuning().sessions_per_dc;

    let pre_snap = runtime.ui_bridge.snapshot().clone();
    let base_gen = pre_snap.generation;
    runtime
        .ui_bridge
        .try_send(CoreCommand::SelectFolder { folder_id: 0 })
        .context("UiBridge command bus failed during headless smoke")?;
    wait_for_snapshot_bump(&runtime.engine, base_gen)?;

    let post_snap = runtime.ui_bridge.snapshot().clone();
    let _drained_events = runtime.ui_bridge.drain_pending_events();

    runtime.engine.shutdown();

    let brand_clean = !contains_legacy_brand(LUXURY_PRODUCT_NAME) && icon_meta.manifest_brand_clean;
    let start_mode = match smoke_launch.start_mode {
        EngineStartMode::PreviewWorkspace => "preview",
        EngineStartMode::Live => "live",
    };
    let cli_ghost_forced = if post_snap.control_center.settings.ghost.cli_forced {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let effective_ghost_suppressed = if post_snap
        .control_center
        .effective_ghost
        .any_packet_suppressed()
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };

    Ok(SmokeReport {
        product: LUXURY_PRODUCT_NAME,
        version: LUXURY_PRODUCT_VERSION,
        profile_key: runtime.paths.profile_key.as_str().to_owned(),
        plugins_enabled: runtime.plugins_enabled,
        start_mode,
        cli_ghost_forced,
        ui_scale_percent: post_snap.control_center.settings.ui_scale_percent,
        effective_ghost_suppressed,
        snapshot_generation: post_snap.generation,
        dialog_count: post_snap.dialogs.len(),
        icon_dimensions: [icon_meta.width, icon_meta.height],
        icon_bytes: icon_meta.ico_bytes,
        brand_clean,
    })
}

/// Writes the JSON `--headless-smoke` report cleanly to stdout without `print_stdout!`.
///
/// # Errors
///
/// Returns an error if serialization or stdout write fails.
pub(crate) fn write_smoke_report(report: &SmokeReport) -> Result<()> {
    let json = serde_json::to_string_pretty(report).context("failed encoding smoke report")?;
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    writeln!(handle, "{json}").context("failed writing smoke report to stdout")
}

#[cfg(test)]
mod tests {
    use std::{env, fs};

    use luxurygram_domain::SessionKeyId;

    use super::*;

    #[test]
    fn headless_smoke_verifies_live_wiring_ghost_and_scale_overrides() {
        let launch = LaunchOptions {
            workdir: None,
            profile_key: SessionKeyId::try_new("smoke_test").expect("valid key"),
            ghost_override: ToggleState::Enabled,
            plugins_enabled: ToggleState::Disabled,
            scale_percent: Some(135),
            start_mode: EngineStartMode::PreviewWorkspace,
            execution: ExecutionMode::HeadlessSmoke,
        };

        let report = run_headless_smoke(&launch).expect("headless smoke must succeed end-to-end");
        assert_eq!(report.product, "LuxuryGram Desktop");
        assert_eq!(report.version, "0.0.1");
        assert_eq!(report.profile_key, "smoke_test");
        assert_eq!(report.plugins_enabled, ToggleState::Disabled);
        assert_eq!(report.start_mode, "preview");
        assert_eq!(report.cli_ghost_forced, ToggleState::Enabled);
        assert_eq!(report.effective_ghost_suppressed, ToggleState::Enabled);
        assert_eq!(report.ui_scale_percent, 135);
        assert!(report.snapshot_generation >= 3);
        assert!(report.dialog_count >= 1);
        assert!(report.brand_clean);
        assert_eq!(report.icon_bytes, 128_880);
    }

    #[test]
    fn explicit_workdir_smoke_preserves_vault_across_reopen() {
        let root = env::temp_dir().join(format!("luxurygram-reopen-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        let first_launch = LaunchOptions {
            workdir: Some(root.clone()),
            profile_key: SessionKeyId::default_profile(),
            ghost_override: ToggleState::Disabled,
            plugins_enabled: ToggleState::Enabled,
            scale_percent: Some(115),
            start_mode: EngineStartMode::Live,
            execution: ExecutionMode::HeadlessSmoke,
        };
        let second_launch = LaunchOptions {
            scale_percent: None,
            ..first_launch.clone()
        };

        let first =
            run_headless_smoke(&first_launch).expect("first launch initializes tdata workspace");
        let second = run_headless_smoke(&second_launch)
            .expect("second launch reopens existing tdata workspace");

        assert!(
            first.snapshot_generation >= 2,
            "first launch must advance snapshot generation"
        );
        assert!(
            second.snapshot_generation >= 2,
            "second launch must advance snapshot generation"
        );
        assert_eq!(
            second.cli_ghost_forced,
            ToggleState::Disabled,
            "ghost override must remain disabled"
        );
        assert_eq!(
            second.ui_scale_percent, 115,
            "persisted scale override must reload cleanly across restart"
        );

        let tdata = root.join("tdata");
        assert!(
            tdata
                .join("D877F783D5D3EF8C")
                .join("archive.redb")
                .is_file(),
            "archive.redb must live under tdata/D877F783D5D3EF8C"
        );
        assert!(
            !tdata.join("D877F783D5D3EF8C").join("vault.key").exists(),
            "legacy plaintext vault.key must not be created"
        );
        assert!(
            !tdata.join("D877F783D5D3EF8C").join("vault.redb").exists(),
            "legacy vault.redb must not be created"
        );
        assert!(
            tdata.join("luxury_settings.json").is_file(),
            "luxury_settings.json must be written inside tdata/"
        );
        assert!(
            tdata.join("settingss").is_file(),
            "tdesktop tdata/settingss must be written alongside luxury_settings.json"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
