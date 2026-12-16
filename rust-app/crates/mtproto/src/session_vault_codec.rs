//! `VaultBackedSession` and `SerializableSessionSnapshot` codec for encrypted local vault persistence.

use core::fmt;
use std::sync::Arc;

use bytes::Bytes;
use grammers_session::types::{
    DcOption, PeerId as SessionPeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{Session, SessionData};
use luxurygram_domain::ports::{SessionBlob, SessionVaultPort};
use luxurygram_domain::{AccountId, DcCluster, DcId, SessionKeyId};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::MtprotoError;
use crate::config::{Environment, builtin_dc_endpoints};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SerializableSessionSnapshot {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<(SessionPeerId, PeerInfo)>,
    updates_state: UpdatesState,
}

impl From<&SessionData> for SerializableSessionSnapshot {
    fn from(data: &SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data
                .peer_infos
                .iter()
                .map(|(&k, v)| (k, v.clone()))
                .collect(),
            updates_state: data.updates_state.clone(),
        }
    }
}

/// Pure-Rust `grammers_session::Session` adapter backed by in-memory state + [`SessionVaultPort`].
///
/// Never pulls `libsql` or C SQLite (`grammers-session` uses `default-features = false`).
pub struct VaultBackedSession {
    key_id: SessionKeyId,
    data: Mutex<SessionData>,
    vault: Option<Arc<dyn SessionVaultPort>>,
}

impl fmt::Debug for VaultBackedSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let home_dc = self.data.lock().home_dc;
        f.debug_struct("VaultBackedSession")
            .field("key_id", &self.key_id)
            .field("home_dc", &home_dc)
            .field("has_vault", &self.vault.is_some())
            .finish()
    }
}

impl VaultBackedSession {
    /// Creates an in-memory session seeded with built-in DC options for `env`.
    pub fn new(
        key_id: SessionKeyId,
        env: Environment,
        vault: Option<Arc<dyn SessionVaultPort>>,
    ) -> Self {
        let mut data = SessionData::default();
        if env == Environment::Test {
            data.dc_options.clear();
            for ep in builtin_dc_endpoints(Environment::Test, DcCluster::Main) {
                if let (Some(ipv4), Some(ipv6)) = (ep.ipv4, ep.ipv6) {
                    let id = i32::from(ep.dc.get());
                    data.dc_options.insert(
                        id,
                        DcOption {
                            id,
                            ipv4,
                            ipv6,
                            auth_key: None,
                        },
                    );
                }
            }
        }
        Self {
            key_id,
            data: Mutex::new(data),
            vault,
        }
    }

    /// Serializes session state into an opaque domain [`SessionBlob`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::Session`] if JSON serialization fails or `home_dc` is out of range.
    pub fn export_blob(&self) -> Result<SessionBlob, MtprotoError> {
        let guard = self.data.lock();
        let raw_dc = u16::try_from(guard.home_dc)
            .ok()
            .and_then(|v| DcId::try_new(v).ok())
            .unwrap_or(DcId::DC1);
        let snapshot = SerializableSessionSnapshot::from(&*guard);
        drop(guard);

        let bytes =
            serde_json::to_vec(&snapshot).map_err(|err| MtprotoError::Session(err.to_string()))?;
        Ok(SessionBlob {
            key_id: self.key_id.clone(),
            home_dc: raw_dc,
            payload: Bytes::from(bytes),
        })
    }

    /// Imports a persisted [`SessionBlob`], preserving built-in DC endpoints when blob IPs are unspecified.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::Session`] if `blob.payload` cannot be decoded.
    pub fn import_blob(
        blob: &SessionBlob,
        vault: Option<Arc<dyn SessionVaultPort>>,
    ) -> Result<Self, MtprotoError> {
        let snap: SerializableSessionSnapshot = serde_json::from_slice(&blob.payload)
            .map_err(|err| MtprotoError::Session(err.to_string()))?;
        let mut data = SessionData::default();
        if snap.home_dc > 0 {
            data.home_dc = snap.home_dc;
        }
        for dc in snap.dc_options {
            if let Some(existing) = data.dc_options.get_mut(&dc.id) {
                if !dc.ipv4.ip().is_unspecified() {
                    existing.ipv4 = dc.ipv4;
                }
                if !dc.ipv6.ip().is_unspecified() {
                    existing.ipv6 = dc.ipv6;
                }
                existing.auth_key = dc.auth_key;
            } else {
                data.dc_options.insert(dc.id, dc);
            }
        }
        data.peer_infos = snap.peer_infos.into_iter().collect();
        data.updates_state = snap.updates_state;
        Ok(Self {
            key_id: blob.key_id.clone(),
            data: Mutex::new(data),
            vault,
        })
    }

    /// Restores a [`VaultBackedSession`] from a persisted [`SessionBlob`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::Session`] if `blob.payload` cannot be decoded.
    pub fn from_blob(
        blob: &SessionBlob,
        vault: Option<Arc<dyn SessionVaultPort>>,
    ) -> Result<Self, MtprotoError> {
        Self::import_blob(blob, vault)
    }

    pub(crate) fn ensure_self_peer_info(&self, account: AccountId) {
        let Some(peer_id) = SessionPeerId::user(account.get()) else {
            return;
        };
        let mut guard = self.data.lock();
        match guard.peer_infos.get_mut(&peer_id) {
            Some(PeerInfo::User { is_self, .. }) => {
                if !matches!(*is_self, Some(true)) {
                    *is_self = Some(true);
                }
            }
            _ => {
                guard.peer_infos.insert(
                    peer_id,
                    PeerInfo::User {
                        id: account.get(),
                        auth: None,
                        bot: None,
                        is_self: Some(true),
                    },
                );
            }
        }
    }

    #[must_use]
    pub(crate) fn self_account_id(&self) -> Option<AccountId> {
        self.data
            .lock()
            .peer_infos
            .values()
            .find_map(|info| match info {
                PeerInfo::User {
                    id,
                    is_self: Some(true),
                    ..
                } => AccountId::try_new(*id).ok(),
                _ => None,
            })
    }

    pub(crate) async fn flush_to_vault(&self) -> Result<(), MtprotoError> {
        let Some(vault) = &self.vault else {
            return Ok(());
        };
        let blob = self.export_blob()?;
        vault
            .save_session(blob)
            .await
            .map_err(|err| MtprotoError::Session(err.to_string()))
    }
}

impl Session for VaultBackedSession {
    type Error = MtprotoError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.data.lock().home_dc)
    }

    fn set_home_dc_id(
        &self,
        dc_id: i32,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.data.lock().home_dc = dc_id;
            self.flush_to_vault().await
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.data.lock().dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(
        &self,
        dc_option: &DcOption,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        let opt = dc_option.clone();
        Box::pin(async move {
            self.data.lock().dc_options.insert(opt.id, opt);
            self.flush_to_vault().await
        })
    }

    fn peer(
        &self,
        peer: SessionPeerId,
    ) -> grammers_session::BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move { Ok(self.data.lock().peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(
        &self,
        peer: PeerInfo,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            {
                let mut guard = self.data.lock();
                guard
                    .peer_infos
                    .entry(peer.id())
                    .or_insert_with(|| peer.clone())
                    .extend_info(&peer);
            }
            self.flush_to_vault().await
        })
    }

    fn updates_state(&self) -> grammers_session::BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move { Ok(self.data.lock().updates_state.clone()) })
    }

    fn set_update_state(
        &self,
        update: UpdateState,
    ) -> grammers_session::BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            {
                let mut guard = self.data.lock();
                match update {
                    UpdateState::All(all) => guard.updates_state = all,
                    UpdateState::Primary { pts, date, seq } => {
                        guard.updates_state.pts = pts;
                        guard.updates_state.date = date;
                        guard.updates_state.seq = seq;
                    }
                    UpdateState::Secondary { qts } => guard.updates_state.qts = qts,
                    UpdateState::Channel { id, pts } => {
                        guard.updates_state.channels.retain(|c| c.id != id);
                        guard
                            .updates_state
                            .channels
                            .push(grammers_session::types::ChannelState { id, pts });
                    }
                }
            }
            self.flush_to_vault().await
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};

    use super::*;

    #[test]
    fn import_blob_preserves_builtin_dc_ips_and_ensure_self_peer_preserves_fields() {
        let uid = 777_424_242_i64;
        let account = AccountId::try_new(uid).expect("valid account id");
        let auth_key = [0xAB_u8; 256];
        let snap = SerializableSessionSnapshot {
            home_dc: 2,
            dc_options: vec![DcOption {
                id: 2,
                ipv4: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 443),
                ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
                auth_key: Some(auth_key),
            }],
            peer_infos: Vec::new(),
            updates_state: UpdatesState::default(),
        };
        let blob = SessionBlob {
            key_id: SessionKeyId::default_profile(),
            home_dc: DcId::try_new(2).expect("dc2"),
            payload: Bytes::from(serde_json::to_vec(&snap).expect("serialize snapshot")),
        };
        let session =
            VaultBackedSession::import_blob(&blob, None).expect("import synthesized blob");
        let dc2 = session
            .dc_option(2)
            .expect("dc lookup")
            .expect("dc2 must remain present");
        assert!(
            !dc2.ipv4.ip().is_unspecified(),
            "builtin IPv4 must be preserved when synthesized blob IPv4 is 0.0.0.0"
        );
        assert!(
            !dc2.ipv6.ip().is_unspecified(),
            "builtin IPv6 must be preserved when synthesized blob IPv6 is ::"
        );
        assert_eq!(dc2.auth_key, Some(auth_key), "256-byte auth_key kept");
        assert_eq!(session.self_account_id(), None, "no self peer yet");

        let peer_id = SessionPeerId::user(uid).expect("valid user peer");
        session.data.lock().peer_infos.insert(
            peer_id,
            PeerInfo::User {
                id: uid,
                auth: None,
                bot: Some(true),
                is_self: None,
            },
        );
        session.ensure_self_peer_info(account);
        assert_eq!(
            session.self_account_id(),
            Some(account),
            "ensure_self_peer_info sets is_self = Some(true)"
        );
        assert!(
            matches!(
                session.data.lock().peer_infos.get(&peer_id),
                Some(PeerInfo::User {
                    bot: Some(true),
                    is_self: Some(true),
                    ..
                })
            ),
            "ensure_self_peer_info must preserve existing User fields"
        );
    }
}
