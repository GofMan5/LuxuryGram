//! Criterion benchmarks for `luxurygram-storage` over 100,000-message archives,
//! EN/RU `Tantivy` trigram + `Rayon` 1–2 char search, 200-cap `Watcher` pruning,
//! and `Argon2id` + `ChaCha20-Poly1305` encrypted session roundtrips.

#![forbid(unsafe_code)]

use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use compact_str::CompactString;
use criterion::{BenchmarkGroup, Criterion, measurement::WallTime};
use luxurygram_domain::{
    AccountId, ArchivePageQuery, ArchiveTopicScope, DcId, FullMsgId, MessageRecord, MsgFlags,
    MsgId, PeerId, SessionBlob, SessionKeyId, TopicId, WatcherEvent, WatcherEventKind,
};
use luxurygram_storage::{RedbArchiveRepository, RedbSessionVault, TantivySearchIndex};
use smallvec::SmallVec;

const TOTAL_MESSAGES: i64 = 100_000;
const SETUP_BATCH_SIZE: usize = 5_000;

static BENCH_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempBenchDir {
    path: PathBuf,
}

impl TempBenchDir {
    fn new() -> Self {
        let seq = BENCH_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("luxurygram_storage_bench_{pid}_{seq}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create benchmark temp directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempBenchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn seed_100k_corpus(
    account: AccountId,
    dialog: PeerId,
    archive: &RedbArchiveRepository,
    search: &TantivySearchIndex,
) {
    let mut batch = Vec::with_capacity(SETUP_BATCH_SIZE);
    for idx in 1_i64..=TOTAL_MESSAGES {
        let topic_raw = match idx % 10 {
            0 => 0,
            1..=4 => 7,
            _ => 19,
        };
        let body = match idx % 8 {
            0 => "End-to-end encryption verification and anti-recall sync marker",
            1 => "Полная приватность сообщений и мгновенный поиск без задержек",
            2 => "Статус готов — ок, продолжаем тестирование клиента LuxuryGram",
            3 => "Routine telemetry update across DC cluster nodes",
            _ => "Daily engineering conversation payload stored cleanly in archive",
        };
        batch.push(MessageRecord {
            id: FullMsgId::new(dialog, MsgId::try_new(idx).expect("non-zero message id")),
            topic: TopicId::try_new(topic_raw).expect("valid topic id"),
            sender: dialog,
            sender_name: CompactString::from("BenchAuthor"),
            reply_to: None,
            date_unix: 1_700_000_000_i64.saturating_add(idx),
            edit_date_unix: None,
            flags: MsgFlags::DELETED,
            text: CompactString::from(body),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            media: None,
        });

        if batch.len() == SETUP_BATCH_SIZE {
            archive
                .save_deleted_messages_sync(account, &batch)
                .expect("seed 5k archive batch");
            search
                .index_messages_sync(account, &batch)
                .expect("seed 5k tantivy batch");
            batch.clear();
        }
    }
    if !batch.is_empty() {
        archive
            .save_deleted_messages_sync(account, &batch)
            .expect("seed final archive batch");
        search
            .index_messages_sync(account, &batch)
            .expect("seed final tantivy batch");
    }
}

fn seed_watcher_cap(archive: &RedbArchiveRepository, account: AccountId, peer: PeerId) {
    for idx in 1_i64..=200 {
        let ev = WatcherEvent {
            sequence_id: 0,
            account,
            dialog: peer,
            kind: WatcherEventKind::NameChanged,
            timestamp_unix: 1_700_050_000_i64.saturating_add(idx),
            old_value: CompactString::from("OldName"),
            new_value: CompactString::from("NewName"),
        };
        archive
            .record_watcher_event_sync(&ev)
            .expect("seed 200-cap watcher bucket");
    }
}

fn bench_archive_and_search(
    group: &mut BenchmarkGroup<'_, WallTime>,
    archive: &RedbArchiveRepository,
    search: &TantivySearchIndex,
    account: AccountId,
    dialog: PeerId,
) {
    let topic_query = ArchivePageQuery {
        account,
        dialog,
        topic_scope: ArchiveTopicScope::TopicWithLegacyFallback(
            TopicId::try_new(7).expect("topic 7"),
        ),
        max_msg_id: None,
        limit: 50,
    };

    group.bench_function("archive_100k_paginated_topic_fallback", |b| {
        b.iter(|| {
            let page = archive
                .query_deleted_messages_sync(black_box(topic_query))
                .expect("query 100k paginated topic");
            black_box(page.len())
        });
    });

    group.bench_function("tantivy_100k_en_trigram_search", |b| {
        b.iter(|| {
            let hits = search
                .search_substrings_sync(account, Some(dialog), black_box("encryption"), 50)
                .expect("100k EN trigram search");
            black_box(hits.len())
        });
    });

    group.bench_function("tantivy_100k_ru_trigram_search", |b| {
        b.iter(|| {
            let hits = search
                .search_substrings_sync(account, Some(dialog), black_box("приватность"), 50)
                .expect("100k RU trigram search");
            black_box(hits.len())
        });
    });

    group.bench_function("tantivy_100k_2char_rayon_fallback", |b| {
        b.iter(|| {
            let hits = search
                .search_substrings_sync(account, Some(dialog), black_box("ок"), 50)
                .expect("100k 2-char rayon search");
            black_box(hits.len())
        });
    });
}

fn bench_watcher_and_vault(
    root: &Path,
    criterion: &mut Criterion,
    archive: &RedbArchiveRepository,
    account: AccountId,
    watcher_peer: PeerId,
) {
    let mut fast_group = criterion.benchmark_group("storage_ops");
    fast_group
        .sample_size(25)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_secs(1));

    let mut ts_counter = 1_700_060_000_i64;
    fast_group.bench_function("watcher_200_cap_pruning_append", |b| {
        b.iter(|| {
            ts_counter = ts_counter.saturating_add(1);
            let ev = WatcherEvent {
                sequence_id: 0,
                account,
                dialog: watcher_peer,
                kind: WatcherEventKind::UsernameChanged,
                timestamp_unix: ts_counter,
                old_value: CompactString::from("prev_user"),
                new_value: CompactString::from("next_user"),
            };
            archive
                .record_watcher_event_sync(black_box(&ev))
                .expect("append watcher event under 200-cap");
        });
    });

    let steady_vault_path = root.join("steady_vault.redb");
    let steady_vault =
        RedbSessionVault::open_with_passphrase(&steady_vault_path, b"bench-vault-passphrase")
            .expect("open steady-state session vault");
    let session_key = SessionKeyId::try_new("bench_slot").expect("valid session key");
    let blob = SessionBlob {
        key_id: session_key,
        home_dc: DcId::try_new(2).expect("dc2"),
        payload: Bytes::from(vec![0x5A_u8; 512]),
    };

    fast_group.bench_function("vault_chacha20_session_save_load", |b| {
        b.iter(|| {
            steady_vault
                .save_session_sync(black_box(&blob))
                .expect("save encrypted session blob");
            let loaded = steady_vault
                .load_sessions_sync()
                .expect("load decrypted session blobs");
            black_box(loaded.len())
        });
    });
    fast_group.finish();

    let mut kdf_group = criterion.benchmark_group("vault_argon2id");
    kdf_group
        .sample_size(10)
        .warm_up_time(Duration::from_millis(100))
        .measurement_time(Duration::from_millis(800));
    let kdf_vault_path = root.join("kdf_vault.redb");
    let init_vault = RedbSessionVault::open_with_passphrase(&kdf_vault_path, b"bench-kdf-secret")
        .expect("initialize kdf vault");
    init_vault
        .save_session_sync(&blob)
        .expect("seed initial kdf blob");
    drop(init_vault);

    kdf_group.bench_function("vault_argon2id_open_and_decrypt_roundtrip", |b| {
        b.iter(|| {
            let vault = RedbSessionVault::open_with_passphrase(
                &kdf_vault_path,
                black_box(b"bench-kdf-secret"),
            )
            .expect("verify argon2id vault passphrase");
            let sessions = vault.load_sessions_sync().expect("decrypt stored session");
            black_box(sessions.len())
        });
    });
    kdf_group.finish();
}

fn main() {
    let dir = TempBenchDir::new();
    let account = AccountId::try_new(777).expect("valid account");
    let dialog = PeerId::try_new(-1_001_888_777_666).expect("valid channel");
    let watcher_peer = PeerId::try_new(99_001).expect("valid watcher peer");

    let archive = RedbArchiveRepository::open(dir.path().join("archive_100k.redb"))
        .expect("open 100k archive db");
    let search = TantivySearchIndex::open_in_dir(dir.path().join("tantivy_100k"))
        .expect("open 100k tantivy dir");

    seed_100k_corpus(account, dialog, &archive, &search);
    seed_watcher_cap(&archive, account, watcher_peer);

    let mut criterion = Criterion::default().configure_from_args();
    {
        let mut group = criterion.benchmark_group("storage_100k");
        group
            .sample_size(25)
            .warm_up_time(Duration::from_millis(300))
            .measurement_time(Duration::from_secs(1));
        bench_archive_and_search(&mut group, &archive, &search, account, dialog);
        group.finish();
    }

    bench_watcher_and_vault(dir.path(), &mut criterion, &archive, account, watcher_peer);
    criterion.final_summary();
}
