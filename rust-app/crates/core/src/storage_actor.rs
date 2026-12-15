//! Dedicated sequential Storage Writer Actor running off the UI and Tokio I/O pools.

use core::fmt;
use std::sync::Arc;
use std::thread::JoinHandle;

use luxurygram_domain::{
    AccountId, ArchiveRepository, CoreEvent, DomainError, LuxurySettings, MessageRecord,
    OnlineSession, RegexFilterSpec, SearchIndexPort, SessionBlob, SessionKeyId, SessionVaultPort,
    SettingsRepository, WatcherEvent,
};

use crate::error::CoreError;

/// Bounded sequential write-actor queue capacity.
pub const STORAGE_QUEUE_CAPACITY: usize = 4096;

/// Sequential persistence command processed on the dedicated Storage Writer Actor thread.
#[derive(Debug)]
#[non_exhaustive]
pub enum StorageWriteOp {
    /// Persist `LuxurySettings` atomically.
    SaveSettings(Box<LuxurySettings>),
    /// Persist an encrypted session blob.
    SaveSession(SessionBlob),
    /// Destroy a session (`KeysDestroyer`).
    DestroySession(SessionKeyId),
    /// Persist deleted Anti-Recall messages.
    SaveDeletedMessages {
        /// Owning account.
        account: AccountId,
        /// Messages to archive.
        messages: Vec<MessageRecord>,
    },
    /// Persist a pre-edit revision snapshot.
    SaveEditedRevision {
        /// Owning account.
        account: AccountId,
        /// Snapshot prior to edit.
        revision: Box<MessageRecord>,
    },
    /// Append a Watcher profile/message/gift event.
    RecordWatcherEvent(Box<WatcherEvent>),
    /// Append or close a server online session.
    RecordOnlineSession(OnlineSession),
    /// Persist regex filter rules atomically.
    SaveFilters(Vec<RegexFilterSpec>),
    /// Index message text documents in the search port.
    IndexMessages {
        /// Owning account.
        account: AccountId,
        /// Messages to index.
        messages: Vec<MessageRecord>,
    },
    /// Synchronization barrier notifying `ack` once prior writes finish.
    Flush(flume::Sender<()>),
    /// Graceful shutdown signal.
    Shutdown,
}

/// Concrete storage port bundle injected into [`StorageWriterActor`].
#[derive(Clone)]
pub struct StoragePorts {
    /// Encrypted session vault.
    pub sessions: Arc<dyn SessionVaultPort>,
    /// Anti-Recall / Watcher / Filter archive.
    pub archive: Arc<dyn ArchiveRepository>,
    /// Substring search index.
    pub search: Arc<dyn SearchIndexPort>,
    /// Atomic JSON settings repository.
    pub settings: Arc<dyn SettingsRepository>,
}

impl fmt::Debug for StoragePorts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoragePorts").finish_non_exhaustive()
    }
}

/// Dedicated sequential OS thread serializing all storage writes off UI and I/O pools.
pub struct StorageWriterActor {
    tx: flume::Sender<StorageWriteOp>,
    join: Option<JoinHandle<()>>,
}

impl fmt::Debug for StorageWriterActor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StorageWriterActor")
            .field("queued", &self.tx.len())
            .finish_non_exhaustive()
    }
}

impl StorageWriterActor {
    /// Spawns the dedicated `luxury-storage-writer` thread driving `ports` sequentially.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::RuntimeSetup`] if OS thread creation fails.
    pub fn spawn(
        ports: StoragePorts,
        event_tx: flume::Sender<CoreEvent>,
    ) -> Result<Self, CoreError> {
        let (tx, rx) = flume::bounded::<StorageWriteOp>(STORAGE_QUEUE_CAPACITY);
        let join = std::thread::Builder::new()
            .name("luxury-storage-writer".to_owned())
            .spawn(move || run_storage_writer_loop(&ports, &rx, &event_tx))
            .map_err(|err| CoreError::RuntimeSetup {
                component: "storage-writer",
                detail: err.to_string(),
            })?;

        Ok(Self {
            tx,
            join: Some(join),
        })
    }

    /// Enqueues a sequential write without blocking the caller when queue capacity remains.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ChannelUnavailable`] if the actor queue is full or shut down.
    pub fn enqueue(&self, op: StorageWriteOp) -> Result<(), CoreError> {
        self.tx.try_send(op).map_err(|err| match err {
            flume::TrySendError::Full(_) => CoreError::ChannelUnavailable {
                channel: "storage_writer",
                reason: "queue full",
            },
            flume::TrySendError::Disconnected(_) => CoreError::ChannelUnavailable {
                channel: "storage_writer",
                reason: "writer disconnected",
            },
        })
    }

    /// Waits until all previously queued writes complete on the storage thread.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ChannelUnavailable`] if the storage writer terminated.
    pub fn flush(&self) -> Result<(), CoreError> {
        let (ack_tx, ack_rx) = flume::bounded(1);
        self.tx
            .send(StorageWriteOp::Flush(ack_tx))
            .map_err(|_| CoreError::ChannelUnavailable {
                channel: "storage_writer",
                reason: "writer disconnected before flush",
            })?;
        ack_rx.recv().map_err(|_| CoreError::ChannelUnavailable {
            channel: "storage_writer",
            reason: "flush ack dropped",
        })
    }

    /// Requests graceful shutdown and joins the storage writer thread.
    pub fn shutdown(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        let _ = self.tx.send(StorageWriteOp::Shutdown);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for StorageWriterActor {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn run_storage_writer_loop(
    ports: &StoragePorts,
    rx: &flume::Receiver<StorageWriteOp>,
    event_tx: &flume::Sender<CoreEvent>,
) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        tracing::error!("failed to build current-thread runtime for storage writer actor");
        return;
    };

    while let Ok(op) = rx.recv() {
        let outcome: Result<(), DomainError> = match op {
            StorageWriteOp::SaveSettings(settings) => {
                rt.block_on(ports.settings.save_settings(&settings))
            }
            StorageWriteOp::SaveSession(blob) => rt.block_on(ports.sessions.save_session(blob)),
            StorageWriteOp::DestroySession(key_id) => {
                rt.block_on(ports.sessions.destroy_session(&key_id))
            }
            StorageWriteOp::SaveDeletedMessages { account, messages } => {
                rt.block_on(ports.archive.save_deleted_messages(account, &messages))
            }
            StorageWriteOp::SaveEditedRevision { account, revision } => {
                rt.block_on(ports.archive.save_edited_revision(account, &revision))
            }
            StorageWriteOp::RecordWatcherEvent(event) => {
                rt.block_on(ports.archive.record_watcher_event(&event))
            }
            StorageWriteOp::RecordOnlineSession(session) => {
                rt.block_on(ports.archive.record_online_session(&session))
            }
            StorageWriteOp::SaveFilters(filters) => {
                rt.block_on(ports.archive.save_filters(&filters))
            }
            StorageWriteOp::IndexMessages { account, messages } => {
                rt.block_on(ports.search.index_messages(account, &messages))
            }
            StorageWriteOp::Flush(ack) => {
                let _ = ack.send(());
                Ok(())
            }
            StorageWriteOp::Shutdown => break,
        };

        if let Err(err) = outcome {
            tracing::warn!(error = %err, "sequential storage write failed");
            let _ = event_tx.try_send(CoreEvent::RecoverableError {
                summary: err.to_string().into(),
            });
        }
    }
}
