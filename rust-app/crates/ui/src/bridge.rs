//! Lock-free `ArcSwap` snapshot bridge and bounded `flume` command/event bus.
//!
//! `crates/ui` never blocks on async executors, sockets, or database locks inside
//! `render()`. Snapshots are published atomically by `crates/core` into an [`ArcSwap`],
//! while typed [`CoreCommand`] messages flow back over a bounded `flume` queue.

use std::sync::Arc;

use arc_swap::{ArcSwap, Guard};
use flume::{Receiver, Sender, TrySendError};
use luxurygram_domain::{CoreCommand, CoreEvent, FullMsgId, UiSnapshot, fold_rekey_anchor};
use tracing::warn;

use crate::error::UiError;

/// Default bounded capacity for UI-to-core command dispatch.
pub const DEFAULT_COMMAND_CAPACITY: usize = 256;
/// Default bounded capacity for core-to-UI wakeup events.
pub const DEFAULT_EVENT_CAPACITY: usize = 256;

/// Lock-free bridge connecting GPUI views to `crates/core`.
#[derive(Debug)]
pub struct UiBridge {
    snapshot: Arc<ArcSwap<UiSnapshot>>,
    cmd_tx: Sender<CoreCommand>,
    event_rx: Option<Receiver<CoreEvent>>,
}

impl UiBridge {
    /// Builds a bridge from core-owned `ArcSwap<UiSnapshot>` and `flume` channels.
    #[must_use]
    pub const fn new(
        snapshot: Arc<ArcSwap<UiSnapshot>>,
        cmd_tx: Sender<CoreCommand>,
        event_rx: Receiver<CoreEvent>,
    ) -> Self {
        Self {
            snapshot,
            cmd_tx,
            event_rx: Some(event_rx),
        }
    }

    /// Creates an isolated in-memory bridge for tests and offline component previews.
    ///
    /// Returns `(bridge, core_cmd_rx, core_event_tx)` so tests can inspect dispatched
    /// commands and inject core events deterministically.
    #[must_use]
    pub fn standalone(initial: UiSnapshot) -> (Self, Receiver<CoreCommand>, Sender<CoreEvent>) {
        let snapshot = Arc::new(ArcSwap::from_pointee(initial));
        let (cmd_tx, cmd_rx) = flume::bounded(DEFAULT_COMMAND_CAPACITY);
        let (event_tx, event_rx) = flume::bounded(DEFAULT_EVENT_CAPACITY);
        (Self::new(snapshot, cmd_tx, event_rx), cmd_rx, event_tx)
    }

    /// Reads the latest immutable [`UiSnapshot`] without locking or blocking.
    #[must_use]
    pub fn snapshot(&self) -> Guard<Arc<UiSnapshot>> {
        self.snapshot.load()
    }

    /// Atomically publishes a replacement [`UiSnapshot`] (primarily useful in tests/previews).
    pub fn store_snapshot(&self, next: UiSnapshot) {
        self.snapshot.store(Arc::new(next));
    }

    /// Dispatches a typed [`CoreCommand`] without blocking the UI thread.
    ///
    /// # Errors
    ///
    /// Returns [`UiError::CommandQueueFull`] under backpressure or
    /// [`UiError::CoreDisconnected`] once the core loop shuts down.
    pub fn try_send(&self, cmd: CoreCommand) -> Result<(), UiError> {
        match self.cmd_tx.try_send(cmd) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                warn!("ui->core command queue full; dropping command under backpressure");
                Err(UiError::CommandQueueFull)
            }
            Err(TrySendError::Disconnected(_)) => Err(UiError::CoreDisconnected),
        }
    }

    /// Dispatches a [`CoreCommand`] and logs recoverable backpressure instead of panicking.
    pub fn dispatch(&self, cmd: CoreCommand) {
        if let Err(err) = self.try_send(cmd) {
            warn!(error = %err, "failed to dispatch UI command");
        }
    }

    /// Takes ownership of the [`CoreEvent`] receiver once for the foreground GPUI task.
    pub fn take_event_receiver(&mut self) -> Option<Receiver<CoreEvent>> {
        self.event_rx.take()
    }

    /// Drains any pending [`CoreEvent`] items currently buffered without waiting.
    #[must_use]
    pub fn drain_pending_events(&self) -> Vec<CoreEvent> {
        let Some(rx) = &self.event_rx else {
            return Vec::new();
        };
        rx.try_iter().collect()
    }
}

/// Folds snapshot `rekeys` into a pending UI message anchor so temp -> real server IDs
/// preserve scroll position smoothly across snapshots.
#[must_use]
pub fn resolve_rekeyed_anchor(anchor: FullMsgId, rekeys: &[(FullMsgId, FullMsgId)]) -> FullMsgId {
    fold_rekey_anchor(anchor, rekeys)
}
