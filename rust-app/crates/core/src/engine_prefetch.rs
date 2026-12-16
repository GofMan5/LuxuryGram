//! Bounded async background prefetchers (avatars, inline media thumbs),
//! auto-QR login / 2-second poll loop, and measured DC RTT probing.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, AuthState, DcCluster, DcId, FullMsgId,
    GhostFlags, LuxurySettings, MediaAttachmentKind, MediaCachePort, MessageRecord, PeerId,
    RegexFilterSpec, SessionKeyId, SpyToggles, ToggleState, TransportPort,
};
use tokio::sync::{Notify, Semaphore};

use crate::accounts::MultiAccountManager;
use crate::engine::{CorePorts, EngineState};
use crate::engine_folders::detect_system_russian_locale;
use crate::engine_updates::{EngineAsyncMsg, RestoredWorkspaceSync};
use crate::ghost::{LUXURY_WORKER_INTERVAL, LuxuryWorker, OfflineStatusSender};
use crate::runtime::RuntimePools;

/// Loads persisted `LuxurySettings`, regex filters, and syncs initial receive-only policy.
pub(crate) fn load_initial_settings(
    ports: &CorePorts,
    pools: &RuntimePools,
) -> (LuxurySettings, bool, Vec<RegexFilterSpec>) {
    let mut settings = pools
        .tokio_handle()
        .block_on(ports.storage.settings.load_settings())
        .unwrap_or_default();
    let locale_overridden = settings != LuxurySettings::default();
    if !locale_overridden && detect_system_russian_locale() {
        settings.locale_code = CompactString::const_new("ru");
    }
    let loaded_filters = pools
        .tokio_handle()
        .block_on(ports.storage.archive.load_filters())
        .unwrap_or_default();
    let receive_only = if settings.spy.contains(SpyToggles::RECEIVE_ONLY_MODE) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let _ = ports.transport.set_receive_only_mode(None, receive_only);
    (settings, locale_overridden, loaded_filters)
}

/// Restores persisted `MTProto` sessions from [`TransportPort::restore_sessions`] and registers accounts.
pub(crate) fn restore_live_sessions(
    ports: &CorePorts,
    pools: &RuntimePools,
    accounts: &mut MultiAccountManager,
) -> Option<AccountId> {
    let restored = match pools
        .tokio_handle()
        .block_on(ports.transport.restore_sessions())
    {
        Ok(list) => list,
        Err(err) => {
            tracing::warn!(error = %err, "failed restoring persisted MTProto sessions");
            return None;
        }
    };
    let mut first_authorized = None;
    for info in restored {
        let Some(account) = info.account_id else {
            continue;
        };
        if accounts.get(account).is_none() {
            let _ = accounts.upsert_account(AccountProfile {
                id: account,
                session_key: info.session_key,
                display_name: CompactString::from(format!("Account {}", account.get())),
                username: None,
                phone_masked: CompactString::const_new("+***"),
                is_premium: false,
                home_dc: info.home_dc,
                unread_count: 0,
                network_power: AccountNetworkPower::Online,
            });
        }
        if first_authorized.is_none() {
            first_authorized = Some(account);
        }
    }
    if let Some(active) = first_authorized {
        let _ = accounts.select_account(active);
    }
    first_authorized
}

/// Fetches account profile, dialogs, and folders asynchronously with an offline-safe timeout.
pub(crate) fn spawn_restored_workspace_sync(state: &EngineState, account: AccountId) {
    const INITIAL_SYNC_TIMEOUT: Duration = Duration::from_secs(8);
    let transport = Arc::clone(&state.ports.transport);
    let async_tx = state.async_tx.clone();
    state.pools.tokio_handle().spawn(async move {
        let (prof_res, dlg_res, fld_res) = tokio::join!(
            tokio::time::timeout(
                INITIAL_SYNC_TIMEOUT,
                transport.fetch_account_profile(account)
            ),
            tokio::time::timeout(INITIAL_SYNC_TIMEOUT, transport.fetch_dialogs(account, 100)),
            tokio::time::timeout(INITIAL_SYNC_TIMEOUT, transport.fetch_folders(account)),
        );
        let profile = prof_res.ok().and_then(Result::ok);
        let dialogs = dlg_res.ok().and_then(Result::ok).unwrap_or_default();
        let folders = fld_res.ok().and_then(Result::ok).unwrap_or_default();
        let _ = async_tx
            .send_async(EngineAsyncMsg::WorkspaceSynced(Box::new(
                RestoredWorkspaceSync {
                    account,
                    profile,
                    dialogs,
                    folders,
                },
            )))
            .await;
    });
}

struct TransportOfflineSender {
    transport: Arc<dyn TransportPort>,
}

impl OfflineStatusSender for TransportOfflineSender {
    fn send_offline_packet(
        &self,
        account: AccountId,
    ) -> luxurygram_domain::BoxFuture<'_, Result<(), luxurygram_domain::DomainError>> {
        self.transport.set_offline_status(account)
    }
}

pub(crate) fn spawn_luxury_worker(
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
                move |_acc| fallback_flags.contains(GhostFlags::SEND_OFFLINE_AFTER_ONLINE),
                sender,
            )
            .await;
    });
}

const AVATAR_PREFETCH_CONCURRENCY: usize = 6;
const MEDIA_PREFETCH_CONCURRENCY: usize = 4;
const MAX_MEDIA_PREFETCH_PER_BATCH: usize = 32;
const QR_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Spawns a bounded-concurrency (`6`) async fetch for uncached dialog/sender avatars.
pub(crate) fn spawn_avatar_prefetch(
    state: &mut EngineState,
    account: AccountId,
    peers: Vec<PeerId>,
) {
    let pending: Vec<PeerId> = peers
        .into_iter()
        .filter(|peer| !state.avatars.contains_key(peer) && state.avatar_attempted.insert(*peer))
        .take(100)
        .collect();
    if pending.is_empty() {
        return;
    }

    let transport: Arc<dyn TransportPort> = Arc::clone(&state.ports.transport);
    let async_tx = state.async_tx.clone();
    state.pools.tokio_handle().spawn(async move {
        let sem = Arc::new(Semaphore::new(AVATAR_PREFETCH_CONCURRENCY));
        let mut tasks = Vec::with_capacity(pending.len());
        for peer in pending {
            let permit_sem = Arc::clone(&sem);
            let tp = Arc::clone(&transport);
            let tx = async_tx.clone();
            tasks.push(tokio::spawn(async move {
                let Ok(_permit) = permit_sem.acquire_owned().await else {
                    return;
                };
                let bytes = tp.fetch_peer_avatar(account, peer).await.ok().flatten();
                let _ = tx
                    .send_async(EngineAsyncMsg::AvatarLoaded { peer, bytes })
                    .await;
            }));
        }
        for handle in tasks {
            let _ = handle.await;
        }
    });
}

/// Spawns a bounded-concurrency (`4`) async fetch for inline `Photo`/`Video`/`Sticker` thumbs.
pub(crate) fn spawn_media_prefetch(
    state: &mut EngineState,
    account: AccountId,
    records: &[MessageRecord],
) {
    let candidates: Vec<FullMsgId> = records
        .iter()
        .rev()
        .filter(|rec| is_inline_prefetch_media(rec))
        .map(|rec| rec.id)
        .filter(|id| !state.media_thumbs.contains_key(id) && state.media_attempted.insert(*id))
        .take(MAX_MEDIA_PREFETCH_PER_BATCH)
        .collect();
    if candidates.is_empty() {
        return;
    }

    let transport: Arc<dyn TransportPort> = Arc::clone(&state.ports.transport);
    let cache: Arc<dyn MediaCachePort> = Arc::clone(&state.ports.media_cache);
    let async_tx = state.async_tx.clone();
    state.pools.tokio_handle().spawn(async move {
        let sem = Arc::new(Semaphore::new(MEDIA_PREFETCH_CONCURRENCY));
        let mut tasks = Vec::with_capacity(candidates.len());
        for id in candidates {
            let permit_sem = Arc::clone(&sem);
            let tp = Arc::clone(&transport);
            let mc = Arc::clone(&cache);
            let tx = async_tx.clone();
            tasks.push(tokio::spawn(async move {
                let Ok(_permit) = permit_sem.acquire_owned().await else {
                    return;
                };
                let bytes = if let Ok(Some(cached)) = mc.get_media(id).await {
                    Some(cached)
                } else if let Ok(dl) = tp.download_media_file(account, id, None).await {
                    let _ = mc.put_media(id, Bytes::clone(&dl.bytes)).await;
                    Some(dl.bytes)
                } else {
                    None
                };
                let _ = tx
                    .send_async(EngineAsyncMsg::MediaThumbLoaded { id, bytes })
                    .await;
            }));
        }
        for handle in tasks {
            let _ = handle.await;
        }
    });
}

const fn is_inline_prefetch_media(rec: &MessageRecord) -> bool {
    let Some(meta) = &rec.media else {
        return false;
    };
    matches!(
        meta.kind,
        MediaAttachmentKind::Photo
            | MediaAttachmentKind::Sticker
            | MediaAttachmentKind::Video
            | MediaAttachmentKind::VideoNote
    )
}

/// Immediately triggers non-blocking QR token export when launching in `Live` mode logged out.
pub(crate) fn spawn_auto_qr_login(state: &EngineState) {
    let transport = Arc::clone(&state.ports.transport);
    let async_tx = state.async_tx.clone();
    let key = state.current_session_key();
    state.pools.tokio_handle().spawn(async move {
        let res = transport.export_qr_login(&key).await;
        let _ = async_tx
            .send_async(EngineAsyncMsg::QrLoginResult(Box::new(res)))
            .await;
    });
}

/// Starts a single 2-second interruptible background `poll_qr_login` task while `QrTokenPending`.
pub(crate) fn ensure_qr_poller(state: &EngineState) {
    if state
        .qr_poll_running
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let running = Arc::clone(&state.qr_poll_running);
    let stop_notify = Arc::clone(&state.qr_stop_notify);
    let transport = Arc::clone(&state.ports.transport);
    let async_tx = state.async_tx.clone();
    let key: SessionKeyId = state.current_session_key();

    state.pools.tokio_handle().spawn(async move {
        while running.load(Ordering::Acquire) {
            tokio::select! {
                () = stop_notify.notified() => break,
                () = tokio::time::sleep(QR_POLL_INTERVAL) => {}
            }
            if !running.load(Ordering::Acquire) {
                break;
            }
            let res = transport.poll_qr_login(&key).await;
            let done = matches!(&res, Ok(AuthState::Authorized { .. }));
            if async_tx
                .send_async(EngineAsyncMsg::QrLoginResult(Box::new(res)))
                .await
                .is_err()
                || done
            {
                break;
            }
        }
        running.store(false, Ordering::Release);
    });
}

/// Stops any active background QR polling task immediately.
pub(crate) fn stop_qr_poller(running: &AtomicBool, notify: &Notify) {
    running.store(false, Ordering::Release);
    notify.notify_waiters();
}

/// Probes real DC latency asynchronously and updates `last_rtt_ms`.
pub(crate) fn spawn_rtt_probe(state: &EngineState, dc_id: DcId) {
    let transport = Arc::clone(&state.ports.transport);
    let async_tx = state.async_tx.clone();
    state.pools.tokio_handle().spawn(async move {
        let started = Instant::now();
        if let Ok(reported) = transport.probe_dc_rtt_ms(dc_id, DcCluster::Main).await {
            let elapsed_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
            let rtt = reported.max(elapsed_ms).max(1);
            let _ = async_tx.send_async(EngineAsyncMsg::ProbeRttMs(rtt)).await;
        }
    });
}
