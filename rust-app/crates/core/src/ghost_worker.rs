//! Idle-stopping 3-second offline presence sender (`LuxuryWorker`) for Ghost Mode.

use core::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use foldhash::HashMap;
use luxurygram_domain::{AccountId, BoxFuture, DomainError};
use parking_lot::Mutex;
use tokio::sync::Notify;

/// `LuxuryWorker` offline-packet timer interval (`3000 ms`).
pub const LUXURY_WORKER_INTERVAL: Duration = Duration::from_millis(3000);

/// Async transport hook invoked by [`LuxuryWorker`] to send `account.updateStatus(offline: true)`.
pub trait OfflineStatusSender: Send + Sync {
    /// Sends an explicit offline status packet for `account`.
    fn send_offline_packet(&self, account: AccountId) -> BoxFuture<'_, Result<(), DomainError>>;
}

#[derive(Debug, Default)]
struct WorkerAccounts {
    owed: HashMap<AccountId, bool>,
}

/// 3-second idle-stopping offline-packet sender matching `LuxuryWorker`.
///
/// Sleeps indefinitely with zero timer wake-ups until [`Self::mark_as_online`] or
/// [`Self::wake`] signals an account that wants `SEND_OFFLINE_AFTER_ONLINE`.
pub struct LuxuryWorker {
    state: Arc<Mutex<WorkerAccounts>>,
    notify: Arc<Notify>,
    timer_armed: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

impl fmt::Debug for LuxuryWorker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LuxuryWorker")
            .field("timer_armed", &self.timer_armed.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl Default for LuxuryWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl LuxuryWorker {
    /// Creates a new idle [`LuxuryWorker`].
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(WorkerAccounts::default())),
            notify: Arc::new(Notify::new()),
            timer_armed: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Marks `account` as having leaked an online state and arms the 3-second offline timer.
    pub fn mark_as_online(&self, account: AccountId) {
        self.state.lock().owed.insert(account, true);
        self.timer_armed.store(true, Ordering::Release);
        self.notify.notify_one();
    }

    /// Wakes the worker (for example after enabling `SEND_OFFLINE_AFTER_ONLINE`).
    pub fn wake(&self) {
        self.timer_armed.store(true, Ordering::Release);
        self.notify.notify_one();
    }

    /// Returns `true` while the 3-second idle-stopping timer has pending work.
    pub fn is_timer_armed(&self) -> bool {
        self.timer_armed.load(Ordering::Acquire)
    }

    /// Signals background worker loop shutdown.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    /// Runs the idle-stopping worker loop on the Tokio runtime with custom poll `interval`.
    pub async fn run_loop<F>(
        &self,
        interval: Duration,
        should_send: F,
        sender: Arc<dyn OfflineStatusSender>,
    ) where
        F: Fn(AccountId) -> bool + Send + Sync,
    {
        while !self.stopped.load(Ordering::Acquire) {
            if !self.is_timer_armed() {
                self.notify.notified().await;
                continue;
            }
            tokio::select! {
                () = tokio::time::sleep(interval) => {},
                () = self.notify.notified() => {
                    if self.stopped.load(Ordering::Acquire) {
                        break;
                    }
                    continue;
                }
            }

            let due = self.collect_due_accounts(&should_send);
            if due.is_empty() {
                self.timer_armed.store(false, Ordering::Release);
                continue;
            }
            for account in due {
                if let Err(err) = sender.send_offline_packet(account).await {
                    tracing::debug!(%account, error = %err, "offline packet dispatch failed");
                    self.state.lock().owed.insert(account, true);
                }
            }
            let still_owed = self
                .state
                .lock()
                .owed
                .iter()
                .any(|(&acc, &owed)| owed && should_send(acc));
            self.timer_armed.store(still_owed, Ordering::Release);
        }
    }

    fn collect_due_accounts<F>(&self, should_send: &F) -> Vec<AccountId>
    where
        F: Fn(AccountId) -> bool,
    {
        let mut guard = self.state.lock();
        let mut due = Vec::new();
        for (&acc, owed) in &mut guard.owed {
            if *owed && should_send(acc) {
                *owed = false;
                due.push(acc);
            }
        }
        due
    }
}
