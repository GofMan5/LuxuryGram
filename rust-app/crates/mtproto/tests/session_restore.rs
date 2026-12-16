#![forbid(unsafe_code)]
//! Integration tests for `VaultBackedSession::import_blob` and `LuxuryMtprotoAdapter::restore_sessions`.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::sync::Arc;

use bytes::Bytes;
use grammers_session::Session as _;
use grammers_session::types::{DcOption, PeerId as SessionPeerId, PeerInfo, UpdatesState};
use luxurygram_domain::ports::{
    BoxFuture, RestoredSessionInfo, SessionBlob, SessionVaultPort, TransportPort as _,
};
use luxurygram_domain::{AccountId, AccountNetworkPower, DcId, DomainError, SessionKeyId};
use luxurygram_mtproto::{LuxuryMtprotoAdapter, MtprotoConfig, VaultBackedSession};
use parking_lot::Mutex;
use serde::Serialize;

struct StaticVault {
    blobs: Mutex<HashMap<SessionKeyId, SessionBlob>>,
}

impl StaticVault {
    fn with_blob(blob: SessionBlob) -> Self {
        let mut blobs = HashMap::new();
        blobs.insert(blob.key_id.clone(), blob);
        Self {
            blobs: Mutex::new(blobs),
        }
    }
}

impl SessionVaultPort for StaticVault {
    fn load_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionBlob>, DomainError>> {
        Box::pin(async move { Ok(self.blobs.lock().values().cloned().collect()) })
    }

    fn save_session(&self, blob: SessionBlob) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            self.blobs.lock().insert(blob.key_id.clone(), blob);
            Ok(())
        })
    }

    fn destroy_session(&self, key_id: &SessionKeyId) -> BoxFuture<'_, Result<(), DomainError>> {
        let key = key_id.clone();
        Box::pin(async move {
            self.blobs.lock().remove(&key);
            Ok(())
        })
    }
}

#[derive(Serialize)]
struct SynthesizedTdesktopSnapshot {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<(SessionPeerId, PeerInfo)>,
    updates_state: UpdatesState,
}

#[tokio::test]
async fn restore_sessions_merges_builtin_dc_ips_and_binds_account_id() {
    let uid = 424_242_777_i64;
    let account = AccountId::try_new(uid).expect("valid account id");
    let session_peer = SessionPeerId::user(uid).expect("valid user peer");
    let auth_key = [0x5C_u8; 256];
    let dc2 = DcId::try_new(2).expect("dc2");

    let snap = SynthesizedTdesktopSnapshot {
        home_dc: 2,
        dc_options: vec![DcOption {
            id: 2,
            ipv4: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 443),
            ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
            auth_key: Some(auth_key),
        }],
        peer_infos: vec![(
            session_peer,
            PeerInfo::User {
                id: uid,
                auth: None,
                bot: None,
                is_self: Some(true),
            },
        )],
        updates_state: UpdatesState::default(),
    };
    let blob = SessionBlob {
        key_id: SessionKeyId::default_profile(),
        home_dc: dc2,
        payload: Bytes::from(serde_json::to_vec(&snap).expect("serialize snapshot")),
    };

    let restored_session = VaultBackedSession::import_blob(&blob, None).expect("import blob");
    let restored_dc2 = restored_session
        .dc_option(2)
        .expect("dc2 lookup")
        .expect("dc2 present");
    assert!(
        !restored_dc2.ipv4.ip().is_unspecified(),
        "synthesized 0.0.0.0:443 must retain builtin DC2 IPv4"
    );
    assert_eq!(
        restored_dc2.auth_key,
        Some(auth_key),
        "auth key must survive import_blob"
    );

    let vault: Arc<dyn SessionVaultPort> = Arc::new(StaticVault::with_blob(blob));
    let adapter = LuxuryMtprotoAdapter::new(MtprotoConfig::default(), Some(vault));
    let sessions = adapter
        .restore_sessions()
        .await
        .expect("restore_sessions succeeds");
    assert_eq!(
        sessions,
        vec![RestoredSessionInfo {
            session_key: SessionKeyId::default_profile(),
            account_id: Some(account),
            home_dc: dc2,
        }],
        "restore_sessions returns synthesized session key, account_id, and home_dc"
    );

    adapter.set_account_network_power(account, AccountNetworkPower::PoweredOff);
    let err = adapter
        .fetch_account_profile(account)
        .await
        .expect_err("restored session binding must route account lookups");
    assert!(
        err.to_string().contains("Account turned off"),
        "expected powered-off refusal proving restored binding, got: {err}"
    );
}
