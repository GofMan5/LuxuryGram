//! CPU-aware execution topology, Tokio/Rayon pools, and wait-free `ArcSwap<UiSnapshot>` bus.

use core::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arc_swap::ArcSwap;
use luxurygram_domain::{CoreCommand, CoreEvent, UiSnapshot};

use crate::error::CoreError;
pub use crate::storage_actor::{
    STORAGE_QUEUE_CAPACITY, StoragePorts, StorageWriteOp, StorageWriterActor,
};

/// Bounded command channel capacity from GPUI UI to `CoreEngine`.
pub const COMMAND_BUS_CAPACITY: usize = 256;

/// Bounded event channel capacity from `CoreEngine` to GPUI UI.
pub const EVENT_BUS_CAPACITY: usize = 1024;

/// One physical CPU core descriptor used to compute performance/efficiency budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreRecord {
    /// Logical hardware threads exposed by this physical core.
    pub logical: usize,
    /// Platform efficiency rank (`0` = efficiency, higher = performance when heterogeneous).
    pub efficiency_class: u8,
}

/// Detected or synthesized CPU core topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topology {
    /// Total logical CPUs usable by the process.
    pub logical: usize,
    /// Physical core count.
    pub physical: usize,
    /// Logical CPUs on performance-class cores.
    pub performance_logical: usize,
    /// Logical CPUs on efficiency-class cores.
    pub efficiency_logical: usize,
    /// Processor groups count.
    pub groups: usize,
}

impl Default for Topology {
    fn default() -> Self {
        Self {
            logical: 1,
            physical: 1,
            performance_logical: 0,
            efficiency_logical: 0,
            groups: 1,
        }
    }
}

impl Topology {
    /// Summarizes heterogeneous/homogeneous core records into a [`Topology`].
    pub fn summarize(cores: &[CoreRecord]) -> Self {
        let mut max_class = 0_u8;
        let mut min_class = u8::MAX;
        for core in cores {
            max_class = max_class.max(core.efficiency_class);
            min_class = min_class.min(core.efficiency_class);
        }

        let mut result = Self {
            logical: 0,
            physical: 0,
            performance_logical: 0,
            efficiency_logical: 0,
            groups: 1,
        };
        for core in cores {
            if core.logical == 0 {
                continue;
            }
            result.physical = result.physical.saturating_add(1);
            result.logical = result.logical.saturating_add(core.logical);
            if max_class == min_class || core.efficiency_class == max_class {
                result.performance_logical =
                    result.performance_logical.saturating_add(core.logical);
            } else {
                result.efficiency_logical = result.efficiency_logical.saturating_add(core.logical);
            }
        }
        if result.logical == 0 {
            return Self::default();
        }
        result
    }

    /// Detects usable logical CPU parallelism from the host runtime environment.
    pub fn detect() -> Self {
        let logical = std::thread::available_parallelism().map_or(1, core::num::NonZeroUsize::get);
        Self {
            logical,
            physical: logical,
            performance_logical: logical,
            efficiency_logical: 0,
            groups: 1,
        }
    }
}

/// CPU-aware execution budget reserving one core for the GPUI UI foreground thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComputeBudget {
    /// Effective background workers (`max(1, effective - 1)`).
    pub workers: usize,
    /// Tokio async network I/O pool threads (`clamp((workers + 1) / 2, 2, 8)`).
    pub io_threads: usize,
    /// Rayon CPU compute pool threads (`workers`).
    pub compute_threads: usize,
    /// Media clip / video reader worker count (`clamp(workers / 2, 8, 16)`).
    pub clip_threads: usize,
    /// Lottie animation renderer worker count (`clamp(workers / 4, 1, 8)`).
    pub lottie_renderers: usize,
    /// Streaming video decode worker count (`clamp(workers, 2, 16)`).
    pub streaming_video_decode: usize,
    /// Transcode decode worker count (`clamp(workers / 2, 1, 8)`).
    pub transcode_decode: usize,
    /// Encoder thread count (`clamp(workers / 2, 1, 8)`).
    pub encoder_threads: usize,
    /// Concurrent `MTProto` file transfer sessions per direction (`clamp((workers + 1) / 2, 1, 4)`).
    pub mtp_file_per_direction: usize,
}

impl ComputeBudget {
    /// Derives all executor and media worker budgets from `topology`.
    ///
    /// Mirrors `Core::Threads::ComputeBudget`: an efficiency logical thread counts as half
    /// a performance thread, and one logical CPU is always left free for the GPUI UI thread.
    pub fn from_topology(topology: Topology) -> Self {
        let logical = topology.logical.max(1);
        let effective = if topology.efficiency_logical > 0 {
            topology
                .performance_logical
                .saturating_add(topology.efficiency_logical / 2)
                .clamp(1, logical)
        } else {
            logical
        };
        let workers = effective.saturating_sub(1).max(1);
        Self {
            workers,
            io_threads: workers.saturating_add(1).div_ceil(2).clamp(2, 8),
            compute_threads: workers,
            clip_threads: (workers / 2).clamp(8, 16),
            lottie_renderers: (workers / 4).clamp(1, 8),
            streaming_video_decode: workers.clamp(2, 16),
            transcode_decode: (workers / 2).clamp(1, 8),
            encoder_threads: (workers / 2).clamp(1, 8),
            mtp_file_per_direction: workers.saturating_add(1).div_ceil(2).clamp(1, 4),
        }
    }

    /// Detects host topology and computes the active [`ComputeBudget`].
    pub fn detect() -> Self {
        Self::from_topology(Topology::detect())
    }
}

/// Owned Tokio multi-thread I/O pool and Rayon CPU compute pool sized by [`ComputeBudget`].
pub struct RuntimePools {
    budget: ComputeBudget,
    tokio_rt: tokio::runtime::Runtime,
    rayon_pool: rayon::ThreadPool,
}

impl fmt::Debug for RuntimePools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuntimePools")
            .field("budget", &self.budget)
            .finish_non_exhaustive()
    }
}

impl RuntimePools {
    /// Builds Tokio multi-thread I/O and Rayon compute pools according to `budget`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::RuntimeSetup`] if either executor fails OS thread creation.
    pub fn build(budget: ComputeBudget) -> Result<Self, CoreError> {
        let tokio_rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(budget.io_threads)
            .thread_name("luxury-io")
            .enable_all()
            .build()
            .map_err(|err| CoreError::RuntimeSetup {
                component: "tokio",
                detail: err.to_string(),
            })?;

        let rayon_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(budget.compute_threads)
            .thread_name(|idx| format!("luxury-cpu-{idx}"))
            .build()
            .map_err(|err| CoreError::RuntimeSetup {
                component: "rayon",
                detail: err.to_string(),
            })?;

        Ok(Self {
            budget,
            tokio_rt,
            rayon_pool,
        })
    }

    /// Returns the active [`ComputeBudget`].
    pub const fn budget(&self) -> ComputeBudget {
        self.budget
    }

    /// Returns a handle to the Tokio multi-thread I/O runtime.
    pub fn tokio_handle(&self) -> tokio::runtime::Handle {
        self.tokio_rt.handle().clone()
    }

    /// Runs CPU-bound work inside the dedicated Rayon compute pool.
    pub fn install_compute<F, R>(&self, op: F) -> R
    where
        F: FnOnce() -> R + Send,
        R: Send,
    {
        self.rayon_pool.install(op)
    }

    /// Returns a shared reference to the Rayon thread pool.
    pub fn rayon_pool(&self) -> &rayon::ThreadPool {
        &self.rayon_pool
    }
}

/// Wait-free `ArcSwap<UiSnapshot>` publisher paired with coalesced `CoreEvent` notifications.
#[derive(Debug)]
pub struct SnapshotPublisher {
    snapshot: Arc<ArcSwap<UiSnapshot>>,
    event_tx: flume::Sender<CoreEvent>,
    generation: AtomicU64,
}

impl SnapshotPublisher {
    /// Creates a publisher initialized with `initial` snapshot.
    pub fn new(initial: UiSnapshot, event_tx: flume::Sender<CoreEvent>) -> Self {
        let generation = AtomicU64::new(initial.generation);
        Self {
            snapshot: Arc::new(ArcSwap::from_pointee(initial)),
            event_tx,
            generation,
        }
    }

    /// Returns the shared wait-free [`ArcSwap<UiSnapshot>`] handle for GPUI readers.
    pub fn snapshot_arc(&self) -> Arc<ArcSwap<UiSnapshot>> {
        Arc::clone(&self.snapshot)
    }

    /// Atomically publishes a new immutable [`UiSnapshot`] and notifies GPUI asynchronously.
    pub fn publish(&self, mut next: UiSnapshot) -> u64 {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        next.generation = generation;
        self.snapshot.store(Arc::new(next));
        let _ = self
            .event_tx
            .try_send(CoreEvent::SnapshotReady { generation });
        generation
    }

    /// Emits a non-blocking [`CoreEvent`] to the UI event pump.
    pub fn emit(&self, event: CoreEvent) {
        let _ = self.event_tx.try_send(event);
    }

    /// Loads the current snapshot without locking.
    pub fn load(&self) -> Arc<UiSnapshot> {
        self.snapshot.load_full()
    }
}

/// Public UI/application bridge handles connecting GPUI (`crates/ui`) to `CoreEngine`.
#[derive(Debug, Clone)]
pub struct EngineHandles {
    /// Bounded command sender (`capacity = 256`).
    pub command_tx: flume::Sender<CoreCommand>,
    /// Bounded push-driven event receiver (`capacity = 1024`).
    pub event_rx: flume::Receiver<CoreEvent>,
    /// Wait-free atomic UI snapshot cell.
    pub snapshot: Arc<ArcSwap<UiSnapshot>>,
    /// Execution budget computed at startup.
    pub budget: ComputeBudget,
}

impl EngineHandles {
    /// Sends a command non-blockingly over the bounded `flume` command bus.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ChannelUnavailable`] if the bus is full or engine shut down.
    pub fn try_send(&self, cmd: CoreCommand) -> Result<(), CoreError> {
        self.command_tx.try_send(cmd).map_err(|err| match err {
            flume::TrySendError::Full(_) => CoreError::ChannelUnavailable {
                channel: "command_bus",
                reason: "queue full",
            },
            flume::TrySendError::Disconnected(_) => CoreError::ChannelUnavailable {
                channel: "command_bus",
                reason: "engine stopped",
            },
        })
    }

    /// Sends a command asynchronously over the bounded `flume` command bus.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ChannelUnavailable`] if the engine stopped.
    pub async fn send_async(&self, cmd: CoreCommand) -> Result<(), CoreError> {
        self.command_tx
            .send_async(cmd)
            .await
            .map_err(|_| CoreError::ChannelUnavailable {
                channel: "command_bus",
                reason: "engine stopped",
            })
    }

    /// Loads the latest immutable [`UiSnapshot`] in wait-free fashion (`ArcSwap::load_full`).
    pub fn load_snapshot(&self) -> Arc<UiSnapshot> {
        self.snapshot.load_full()
    }

    /// Returns the number of commands currently buffered in the command bus.
    pub fn pending_commands(&self) -> usize {
        self.command_tx.len()
    }
}

/// Creates a paired bounded `command` (`256`) and `event` (`1024`) channel set.
pub fn create_engine_buses() -> (
    flume::Sender<CoreCommand>,
    flume::Receiver<CoreCommand>,
    flume::Sender<CoreEvent>,
    flume::Receiver<CoreEvent>,
) {
    let (cmd_tx, cmd_rx) = flume::bounded(COMMAND_BUS_CAPACITY);
    let (evt_tx, evt_rx) = flume::bounded(EVENT_BUS_CAPACITY);
    (cmd_tx, cmd_rx, evt_tx, evt_rx)
}

/// Installs the workspace `ring` crypto provider for `rustls` / `reqwest` once per process.
#[expect(
    deprecated,
    reason = "workspace Cargo.toml explicitly enables rustls ring provider"
)]
pub(crate) fn ensure_rustls_provider() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}
