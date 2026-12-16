//! Integration tests for pure-Rust `Telegram Desktop` (`tdata`) compatibility:
//! `key_datas`, `<file_part>s` (`dbiMtpAuthorization`), encrypted `session_state.dat`,
//! bare C++ `tdata` import synthesis, passcode lock, multi-account slots, and `settingss` sync.

use std::fs;
use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::path::PathBuf;
use std::pin::pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Waker};

use bytes::Bytes;
use grammers_session::types::{DcOption, PeerId, PeerInfo, UpdatesState};
use luxurygram_domain::{
    DcId, LuxurySettings, SessionBlob, SessionKeyId, SessionVaultPort, SettingsRepository,
    ThemePreset,
};
use luxurygram_storage::tdata_crypto::{
    TDATA_KEY_LEN, TDATA_SALT_LEN, compute_data_name_key, create_local_key, prepare_encrypted,
    to_file_part,
};
use luxurygram_storage::tdata_format::{
    DBI_MTP_AUTHORIZATION, K_KEY_DATA_FORMAT_VERSION, K_KEY_DATA_MAGIC, MtpAuthorizationBlob,
    QDataWriter, TDF_APP_VERSION, parse_tdf_bytes, write_tdf_file_atomic,
};
use luxurygram_storage::{JsonSettingsRepository, TdesktopSessionVault, load_tdata_settings};
use serde::{Deserialize, Serialize};

static SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "luxurygram_tdata_it_{label}_{}_{}",
            std::process::id(),
            id
        ));
        fs::create_dir_all(&path).expect("create integration test temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn block_on_ready<F: Future>(fut: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut pinned = pin!(fut);
    match pinned.as_mut().poll(&mut cx) {
        Poll::Ready(out) => out,
        Poll::Pending => panic!("unexpected Pending future in synchronous tdata storage call"),
    }
}

#[derive(Serialize, Deserialize)]
struct SnapshotJson {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<(PeerId, PeerInfo)>,
    updates_state: UpdatesState,
}

fn sample_snapshot_json(home_dc: i32, user_id: i64, auth_byte: u8) -> Bytes {
    let peer_id = PeerId::user(user_id).expect("valid user id");
    let snap = SnapshotJson {
        home_dc,
        dc_options: vec![DcOption {
            id: home_dc,
            ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 50), 443),
            ipv6: SocketAddrV6::new(Ipv6Addr::LOCALHOST, 443, 0, 0),
            auth_key: Some([auth_byte; TDATA_KEY_LEN]),
        }],
        peer_infos: vec![(
            peer_id,
            PeerInfo::User {
                id: user_id,
                auth: None,
                bot: None,
                is_self: Some(true),
            },
        )],
        updates_state: UpdatesState::default(),
    };
    Bytes::from(serde_json::to_vec(&snap).expect("serialize snapshot json"))
}

#[test]
fn tdata_vault_roundtrip_writes_authentic_tdf_without_vault_key() {
    let dir = TempDirGuard::new("roundtrip");
    let tdata = dir.path.join("tdata");
    let vault = TdesktopSessionVault::open(&tdata).expect("open tdata vault");

    let payload = sample_snapshot_json(2, 424_242, 0x5A);
    let blob = SessionBlob {
        key_id: SessionKeyId::default_profile(),
        home_dc: DcId::try_new(2).expect("dc2"),
        payload,
    };
    block_on_ready(vault.save_session(blob.clone())).expect("save tdata session");

    let key_datas = tdata.join("key_datas");
    let map_file = tdata.join("D877F783D5D3EF8Cs");
    let state_file = tdata.join("D877F783D5D3EF8C").join("session_state.dat");
    assert!(key_datas.exists(), "key_datas must be created");
    assert!(map_file.exists(), "D877F783D5D3EF8Cs must be created");
    assert!(state_file.exists(), "session_state.dat must be created");
    assert!(
        !tdata.join("vault.key").exists(),
        "plaintext vault.key must not exist"
    );

    let kd_bytes = fs::read(&key_datas).expect("read key_datas");
    let (ver, _) = parse_tdf_bytes(&kd_bytes).expect("verify key_datas TDF$");
    assert_eq!(ver, TDF_APP_VERSION, "key_datas TDF version mismatch");

    let map_bytes = fs::read(&map_file).expect("read map file");
    let (map_ver, _) = parse_tdf_bytes(&map_bytes).expect("verify map TDF$");
    assert_eq!(map_ver, TDF_APP_VERSION, "map file TDF version mismatch");

    drop(vault);
    let reopened = TdesktopSessionVault::open(&tdata).expect("reopen tdata vault");
    let loaded = block_on_ready(reopened.load_sessions()).expect("reload tdata sessions");
    assert_eq!(
        loaded,
        vec![blob],
        "reloaded SessionBlob must match bit-for-bit"
    );
}

#[test]
fn imports_bare_cpp_tdata_without_session_state_file() {
    let dir = TempDirGuard::new("cpp_import");
    let tdata = dir.path.join("tdata");
    fs::create_dir_all(&tdata).expect("mkdir tdata");

    let open_salt = [0x17_u8; TDATA_SALT_LEN];
    let local_key = [0x9E_u8; TDATA_KEY_LEN];
    let pass_key = create_local_key(b"", &open_salt);
    let open_key_enc = prepare_encrypted(&local_key, &pass_key).expect("encrypt localKey");

    let mut info = QDataWriter::new();
    info.write_i32(1);
    info.write_i32(0);
    info.write_i32(0);
    let info_enc = prepare_encrypted(&info.into_bytes(), &local_key).expect("encrypt info");

    let mut trailer = QDataWriter::new();
    trailer.write_u32(K_KEY_DATA_MAGIC);
    trailer.write_u32(K_KEY_DATA_FORMAT_VERSION);
    trailer.write_u32(1);
    trailer.write_u32(0);

    let mut kd_outer = QDataWriter::new();
    kd_outer.write_bytes(Some(&open_salt));
    kd_outer.write_bytes(Some(&open_key_enc));
    kd_outer.write_bytes(Some(&info_enc));
    kd_outer.write_bytes(Some(&trailer.into_bytes()));
    write_tdf_file_atomic(&tdata, "key_data", TDF_APP_VERSION, &kd_outer.into_bytes())
        .expect("write C++ key_datas");

    let auth = MtpAuthorizationBlob {
        user_id: 777_888_999,
        main_dc_id: 4,
        keys: vec![(4, [0xA5_u8; TDATA_KEY_LEN])],
        keys_to_destroy: Vec::new(),
    };
    let mut mtp_inner = QDataWriter::new();
    mtp_inner.write_u32(DBI_MTP_AUTHORIZATION);
    mtp_inner.write_bytes(Some(&auth.encode()));
    let mtp_enc = prepare_encrypted(&mtp_inner.into_bytes(), &local_key).expect("encrypt mtp");
    let mut mtp_outer = QDataWriter::new();
    mtp_outer.write_bytes(Some(&mtp_enc));
    let slot0_part = to_file_part(compute_data_name_key("data"));
    write_tdf_file_atomic(
        &tdata,
        &slot0_part,
        TDF_APP_VERSION,
        &mtp_outer.into_bytes(),
    )
    .expect("write C++ account map");

    let vault = TdesktopSessionVault::open(&tdata).expect("open bare cpp tdata");
    let sessions =
        block_on_ready(vault.load_sessions()).expect("synthesize session from cpp tdata");
    assert_eq!(sessions.len(), 1, "expected 1 synthesized account");
    assert_eq!(
        sessions[0].key_id,
        SessionKeyId::default_profile(),
        "slot 0 uses default data key_id"
    );
    assert_eq!(
        sessions[0].home_dc,
        DcId::try_new(4).expect("dc4"),
        "main_dc_id preserved"
    );

    let parsed: SnapshotJson = serde_json::from_slice(&sessions[0].payload)
        .expect("synthesized payload must parse as SerializableSessionSnapshot");
    assert_eq!(parsed.home_dc, 4, "snapshot home_dc mismatch");
    let dc4 = parsed
        .dc_options
        .iter()
        .find(|dc| dc.id == 4)
        .expect("synthesized DC 4 option");
    assert_eq!(
        dc4.auth_key,
        Some([0xA5_u8; TDATA_KEY_LEN]),
        "DC 4 auth key preserved"
    );
    let has_self = parsed.peer_infos.iter().any(|(_, info)| {
        matches!(
            info,
            PeerInfo::User {
                id: 777_888_999,
                is_self: Some(true),
                ..
            }
        )
    });
    assert!(has_self, "synthesized self user PeerInfo missing");
}

#[test]
fn multi_account_passcode_and_destroy_session_parity() {
    let dir = TempDirGuard::new("multi_pass");
    let tdata = dir.path.join("tdata");
    let vault = TdesktopSessionVault::open_with_passcode(&tdata, b"pass-1").expect("open locked");

    let work_id = SessionKeyId::try_new("alt-work").expect("valid key_id");
    block_on_ready(vault.save_session(SessionBlob {
        key_id: SessionKeyId::default_profile(),
        home_dc: DcId::try_new(2).expect("dc2"),
        payload: sample_snapshot_json(2, 1001, 0x11),
    }))
    .expect("save slot 0");
    block_on_ready(vault.save_session(SessionBlob {
        key_id: work_id.clone(),
        home_dc: DcId::try_new(1).expect("dc1"),
        payload: sample_snapshot_json(1, 2002, 0x22),
    }))
    .expect("save slot 1");

    let slot1_part = to_file_part(compute_data_name_key("data#2"));
    assert!(
        tdata.join("D877F783D5D3EF8Cs").exists(),
        "slot 0 map missing"
    );
    assert!(
        tdata.join(format!("{slot1_part}s")).exists(),
        "slot 1 data#2 map missing"
    );
    drop(vault);

    assert!(
        TdesktopSessionVault::open_with_passcode(&tdata, b"wrong-pass").is_err(),
        "wrong passcode must be rejected"
    );
    let unlocked = TdesktopSessionVault::open_with_passcode(&tdata, b"pass-1").expect("unlock");
    let loaded = block_on_ready(unlocked.load_sessions()).expect("load 2 accounts");
    assert_eq!(loaded.len(), 2, "expected 2 stored accounts");

    block_on_ready(unlocked.destroy_session(&work_id)).expect("destroy slot 1");
    assert!(
        !tdata.join(format!("{slot1_part}s")).exists(),
        "destroyed map must be deleted"
    );
    assert!(
        !tdata.join(&slot1_part).exists(),
        "destroyed slot dir must be deleted"
    );
    assert!(
        tdata.join("D877F783D5D3EF8Cs").exists(),
        "slot 0 must survive destroy of slot 1"
    );

    let remaining = block_on_ready(unlocked.load_sessions()).expect("load remaining account");
    assert_eq!(remaining.len(), 1, "only slot 0 should remain");
    assert_eq!(
        remaining[0].key_id,
        SessionKeyId::default_profile(),
        "remaining key mismatch"
    );
}

#[test]
fn settings_repo_syncs_tdata_settingss_and_imports_when_json_missing() {
    let dir = TempDirGuard::new("settings_sync");
    let json_path = dir.path.join("luxury_settings.json");
    let repo = JsonSettingsRepository::new(&json_path);

    let prefs = LuxurySettings {
        theme_preset: ThemePreset::Daylight,
        ui_scale_percent: 135,
        ..LuxurySettings::default()
    };
    block_on_ready(repo.save_settings(&prefs)).expect("save settings + settingss");

    assert!(json_path.exists(), "luxury_settings.json must exist");
    let tdata_settings = dir.path.join("settingss");
    assert!(tdata_settings.exists(), "tdata settingss must be synced");

    let overlay = load_tdata_settings(&dir.path)
        .expect("decode tdata settingss")
        .expect("overlay present");
    assert_eq!(
        overlay.theme_preset,
        Some(ThemePreset::Daylight),
        "theme mismatch in settingss"
    );
    assert_eq!(
        overlay.ui_scale_percent,
        Some(135),
        "scale mismatch in settingss"
    );

    fs::remove_file(&json_path).expect("remove json to test fresh import");
    let imported = block_on_ready(repo.load_settings()).expect("import from settingss");
    assert_eq!(
        imported.theme_preset,
        ThemePreset::Daylight,
        "imported theme mismatch"
    );
    assert_eq!(
        imported.ui_scale_percent, 135,
        "imported ui_scale_percent mismatch"
    );
}
