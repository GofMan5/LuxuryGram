//! Integration tests for `luxurygram-storage` across encrypted sessions,
//! anti-recall archives, 200-cap Watcher pruning, trigram + short search,
//! content-addressed media + Watched Media isolation, atomic settings rescue,
//! and optional `legacy-import` SQLite migration.

use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Waker};

use bytes::Bytes;
use compact_str::CompactString;
use grammers_session::Session;
use grammers_session::types::{PeerId as GrammersPeerId, PeerInfo, UpdateState};
use luxurygram_domain::{
    AccountId, ArchivePageQuery, ArchiveRepository, ArchiveTopicScope, DcId, FullMsgId,
    LuxurySettings, MAX_SETTINGS_BYTES, MediaCachePort, MessageRecord, MsgFlags, MsgId,
    OnlineSession, PeerId, RegexFilterSpec, SearchIndexPort, SessionBlob, SessionKeyId,
    SessionVaultPort, SettingsRepository, ThemePreset, TopicId, WatcherEvent, WatcherEventKind,
};
use luxurygram_storage::{
    DiskMediaCache, JsonSettingsRepository, MAX_WATCHER_ROWS_PER_PEER, PACK_MIN_BYTES,
    RedbArchiveRepository, RedbSessionVault, StorageError, TantivySearchIndex,
};
use smallvec::SmallVec;

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("luxurygram_storage_{prefix}_{pid}_{seq}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create isolated temp dir for storage test");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn block_on_ready<F: Future>(fut: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut pinned = std::pin::pin!(fut);
    match pinned.as_mut().poll(&mut cx) {
        Poll::Ready(val) => val,
        Poll::Pending => panic!("storage port future unexpectedly returned Poll::Pending"),
    }
}

fn make_account(raw: i64) -> AccountId {
    AccountId::try_new(raw).expect("valid AccountId")
}

fn make_peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).expect("valid PeerId")
}

fn make_msg(
    peer: PeerId,
    msg_raw: i64,
    topic_raw: i32,
    date_unix: i64,
    text: &str,
) -> MessageRecord {
    MessageRecord {
        id: FullMsgId::new(peer, MsgId::try_new(msg_raw).expect("valid MsgId")),
        topic: TopicId::try_new(topic_raw).expect("valid TopicId"),
        sender: peer,
        sender_name: CompactString::from("Tester"),
        reply_to: None,
        date_unix,
        edit_date_unix: None,
        flags: MsgFlags::DELETED,
        text: CompactString::from(text),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: None,
    }
}

#[test]
fn encrypted_vault_roundtrip_wrong_key_rejection_and_grammers_session() {
    let dir = TempDirGuard::new("vault");
    let vault_path = dir.path.join("vault.redb");
    let key_id = SessionKeyId::try_new("main_slot").expect("valid session key");

    {
        let vault = Arc::new(
            RedbSessionVault::open_with_passphrase(&vault_path, b"correct-horse-battery-staple")
                .expect("create encrypted vault"),
        );

        let blob = SessionBlob {
            key_id: key_id.clone(),
            home_dc: DcId::try_new(2).expect("dc2"),
            payload: Bytes::from_static(b"secret-auth-key-material-256"),
        };
        block_on_ready(vault.save_session(blob.clone())).expect("save session blob");

        let loaded = block_on_ready(vault.load_sessions()).expect("load saved sessions");
        assert_eq!(loaded, vec![blob], "decrypted session blob mismatch");

        let grammers = vault
            .open_grammers_session(key_id.clone())
            .expect("open encrypted grammers bridge");
        block_on_ready(grammers.set_home_dc_id(4)).expect("persist home dc");
        block_on_ready(grammers.cache_peer(PeerInfo::User {
            id: 42_000,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        }))
        .expect("cache self peer info");
        block_on_ready(grammers.set_update_state(UpdateState::Primary {
            pts: 99,
            date: 1_700_000_000,
            seq: 5,
        }))
        .expect("persist updates state");
    }

    let wrong = RedbSessionVault::open_with_passphrase(&vault_path, b"wrong-passphrase");
    assert!(
        matches!(wrong, Err(StorageError::Crypto { .. })),
        "opening existing vault with wrong passphrase must fail AEAD verification"
    );

    let reopened = Arc::new(
        RedbSessionVault::open_with_passphrase(&vault_path, b"correct-horse-battery-staple")
            .expect("reopen vault with right passphrase"),
    );
    let grammers_reopened = reopened
        .open_grammers_session(key_id.clone())
        .expect("reopen encrypted grammers session");
    assert_eq!(
        grammers_reopened.home_dc_id().expect("read home dc"),
        4,
        "grammers home_dc_id must survive encrypted reopen"
    );
    let updates = block_on_ready(grammers_reopened.updates_state()).expect("read updates state");
    assert_eq!(updates.pts, 99, "grammers pts must persist");
    assert!(
        block_on_ready(grammers_reopened.peer(GrammersPeerId::user(42_000).expect("peer id")))
            .expect("read cached peer")
            .is_some(),
        "cached self user peer must survive encrypted reopen"
    );

    block_on_ready(reopened.destroy_session(&key_id)).expect("destroy session slot");
    let remaining = block_on_ready(reopened.load_sessions()).expect("reload after destroy");
    assert!(remaining.is_empty(), "destroyed session must be erased");
}

#[test]
fn archive_topic_legacy_fallback_and_edit_revisions() {
    let dir = TempDirGuard::new("archive");
    let db_path = dir.path.join("archive.redb");
    let archive = RedbArchiveRepository::open(&db_path).expect("open archive db");
    let account = make_account(1001);
    let chat = make_peer(-1_001_555_123_456);

    // Mix small payloads and >128B compressible payloads + topic 0 fallback + topic 10 + topic 20.
    let long_compressible = "LuxuryGram anti-recall compression check. ".repeat(12);
    assert!(
        long_compressible.len() > PACK_MIN_BYTES,
        "long message must exercise LZ4 packing path"
    );

    let m1 = make_msg(chat, 10, 0, 1_700_000_010, "legacy topic 0 msg");
    let m2 = make_msg(chat, 20, 10, 1_700_000_020, &long_compressible);
    let m3 = make_msg(chat, 30, 20, 1_700_000_030, "other topic 20 msg");
    let m4 = make_msg(chat, 40, 10, 1_700_000_040, "newest topic 10 msg");

    block_on_ready(archive.save_deleted_messages(account, &[m1, m2, m3, m4]))
        .expect("save deleted messages batch");

    assert_eq!(
        archive.dialog_message_count(account, chat).expect("count"),
        4,
        "dialog message counter mismatch"
    );

    let topic10 = block_on_ready(archive.query_deleted_messages(ArchivePageQuery {
        account,
        dialog: chat,
        topic_scope: ArchiveTopicScope::TopicWithLegacyFallback(
            TopicId::try_new(10).expect("topic 10"),
        ),
        max_msg_id: None,
        limit: 10,
    }))
    .expect("query TopicWithLegacyFallback(10)");

    let ids: Vec<i64> = topic10.iter().map(|m| m.id.msg.get()).collect();
    assert_eq!(
        ids,
        vec![40, 20, 10],
        "TopicWithLegacyFallback(10) must return topic 10 + legacy topic 0 in DESC message_id order"
    );
    assert_eq!(
        topic10[1].text.as_str(),
        long_compressible,
        "LZ4 compressed message body must roundtrip losslessly"
    );

    let paged = block_on_ready(archive.query_deleted_messages(ArchivePageQuery {
        account,
        dialog: chat,
        topic_scope: ArchiveTopicScope::TopicWithLegacyFallback(
            TopicId::try_new(10).expect("topic 10"),
        ),
        max_msg_id: Some(MsgId::try_new(40).expect("cursor 40")),
        limit: 1,
    }))
    .expect("query paginated cursor");
    assert_eq!(
        paged.len(),
        1,
        "limit=1 pagination must return exactly 1 row"
    );
    assert_eq!(
        paged[0].id.msg.get(),
        20,
        "cursor < 40 must yield msg 20 next"
    );

    // Edit revisions & PendingRevisions probe.
    let target_id = FullMsgId::new(chat, MsgId::try_new(40).expect("msg 40"));
    assert!(
        !archive
            .has_revisions(account, target_id)
            .expect("probe before edit"),
        "has_revisions must initially be false"
    );
    let mut rev1 = make_msg(chat, 40, 10, 1_700_000_040, "first revision");
    rev1.edit_date_unix = Some(1_700_000_050);
    let mut rev2 = make_msg(chat, 40, 10, 1_700_000_040, "second revision");
    rev2.edit_date_unix = Some(1_700_000_060);
    block_on_ready(archive.save_edited_revision(account, &rev1)).expect("save rev1");
    block_on_ready(archive.save_edited_revision(account, &rev2)).expect("save rev2");
    assert!(
        archive
            .has_revisions(account, target_id)
            .expect("probe after edit"),
        "has_revisions must return true once revisions exist"
    );
    let stored_revisions = block_on_ready(archive.query_edit_revisions(account, target_id))
        .expect("query edit revisions");
    assert_eq!(stored_revisions.len(), 2, "must return both revisions");
    assert_eq!(
        stored_revisions[0].text.as_str(),
        "second revision",
        "revisions must be ordered by edit_date DESC"
    );
}

#[test]
fn archive_watcher_online_sessions_200_cap_and_filters() {
    let dir = TempDirGuard::new("watcher");
    let db_path = dir.path.join("watcher.redb");
    let archive = RedbArchiveRepository::open(&db_path).expect("open archive db");
    let account = make_account(1002);

    // Same-second Watcher events + strict 200-row pruning.
    let watcher_peer = make_peer(77_777);
    for i in 1_u64..=205 {
        let ts = 1_700_001_000_i64 + i64::try_from((i - 1) / 3).unwrap_or(0);
        let ev = WatcherEvent {
            sequence_id: 0,
            account,
            dialog: watcher_peer,
            kind: WatcherEventKind::NameChanged,
            timestamp_unix: ts,
            old_value: CompactString::from(format!("old_{i}")),
            new_value: CompactString::from(format!("new_{i}")),
        };
        block_on_ready(archive.record_watcher_event(&ev)).expect("record watcher event");
    }
    let stored_events = archive
        .query_watcher_events(account, watcher_peer, 250)
        .expect("query watcher events");
    assert_eq!(
        stored_events.len(),
        MAX_WATCHER_ROWS_PER_PEER,
        "watcher events must be capped at 200 per (account, dialog)"
    );
    assert_eq!(
        stored_events[0].new_value.as_str(),
        "new_205",
        "newest event must remain first"
    );
    assert_eq!(
        stored_events[199].new_value.as_str(),
        "new_6",
        "oldest 5 events (1..=5) must have been pruned"
    );

    // OnlineSession append + close + 200-cap pruning.
    for i in 1_i64..=203 {
        let start = 1_700_010_000 + i * 10;
        let open_s = OnlineSession {
            sequence_id: 0,
            account,
            peer: watcher_peer,
            start_unix: start,
            end_unix: None,
            start_known: true,
            end_known: false,
        };
        block_on_ready(archive.record_online_session(&open_s)).expect("open online session");
        let close_s = OnlineSession {
            sequence_id: 0,
            account,
            peer: watcher_peer,
            start_unix: start,
            end_unix: Some(start + 5),
            start_known: true,
            end_known: true,
        };
        block_on_ready(archive.record_online_session(&close_s)).expect("close online session");
    }
    let sessions = archive
        .query_online_sessions(account, watcher_peer, 250)
        .expect("query online sessions");
    assert_eq!(
        sessions.len(),
        MAX_WATCHER_ROWS_PER_PEER,
        "online sessions must update in place on close and cap at 200"
    );
    assert_eq!(
        sessions[0].end_unix,
        Some(1_700_010_000 + 203 * 10 + 5),
        "latest closed session end_unix mismatch"
    );

    // Regex filter roundtrip.
    let filter = RegexFilterSpec {
        id: 1,
        dialog_scope: None,
        pattern: "(?i)spam".to_owned(),
        case_insensitive: true,
        reversed: false,
        enabled: true,
        excluded_dialogs: vec![watcher_peer],
    };
    block_on_ready(archive.save_filters(std::slice::from_ref(&filter))).expect("save filters");
    let loaded_filters = block_on_ready(archive.load_filters()).expect("load filters");
    assert_eq!(
        loaded_filters,
        vec![filter],
        "regex filter roundtrip mismatch"
    );
}

#[test]
fn tantivy_search_supports_short_rayon_and_long_trigram_on_disk() {
    let dir = TempDirGuard::new("search");
    let search_dir = dir.path.join("tantivy_index");
    let account = make_account(1);
    let peer_a = make_peer(100);
    let peer_b = make_peer(200);

    {
        let idx = TantivySearchIndex::open_in_dir(&search_dir).expect("open disk tantivy index");
        let msgs = vec![
            make_msg(peer_a, 1, 0, 100, "Привет мир! Go to LuxuryGram"),
            make_msg(peer_a, 2, 0, 101, "Жизнь прекрасна — ok?"),
            make_msg(peer_b, 3, 0, 102, "hel...ell...llo scattered decoy"),
            make_msg(peer_b, 4, 0, 103, "Hello world from channel"),
        ];
        block_on_ready(idx.index_messages(account, &msgs)).expect("index messages batch");

        // 1-2 char Unicode case-folded queries via Rayon + memchr.
        let one_char = block_on_ready(idx.search_substrings(account, None, "ж", 10))
            .expect("1-char Cyrillic search");
        assert_eq!(
            one_char,
            vec![FullMsgId::new(peer_a, MsgId::try_new(2).expect("m2"))],
            "1-char case-folded Cyrillic query failed"
        );

        let two_char = block_on_ready(idx.search_substrings(account, Some(peer_a), "OK", 10))
            .expect("2-char scoped search");
        assert_eq!(
            two_char,
            vec![FullMsgId::new(peer_a, MsgId::try_new(2).expect("m2"))],
            "2-char case-insensitive search failed"
        );

        // >=3 char trigram query must match contiguous "Hello" and reject scattered decoy msg 3.
        let long_hits = block_on_ready(idx.search_substrings(account, None, "hello", 10))
            .expect("trigram search");
        assert_eq!(
            long_hits,
            vec![FullMsgId::new(peer_b, MsgId::try_new(4).expect("m4"))],
            "trigram post-filter must return only contiguous substring match"
        );
    }

    // Reopen from disk cleanly on Windows (verifies ReloadPolicy::Manual and segment hydration).
    let reopened = TantivySearchIndex::open_in_dir(&search_dir).expect("reopen disk tantivy index");
    let hydrated_short = block_on_ready(reopened.search_substrings(account, None, "ок", 10))
        .expect("short query on reopened index");
    assert!(
        hydrated_short.is_empty(),
        "ASCII 'ok' should not match Cyrillic 'ок'"
    );
    let hydrated_luxury = block_on_ready(reopened.search_substrings(account, None, "luxury", 10))
        .expect("trigram query after disk reopen");
    assert_eq!(
        hydrated_luxury,
        vec![FullMsgId::new(peer_a, MsgId::try_new(1).expect("m1"))],
        "trigram query after Windows disk reopen failed"
    );
}

#[test]
fn media_cache_purge_isolation_dedup_eviction_and_watched_media_lifecycle() {
    let dir = TempDirGuard::new("media");
    let cache = DiskMediaCache::open_with_limits(&dir.path, 64, 128)
        .expect("open constrained DiskMediaCache");

    let peer = make_peer(500);
    let msg_a = FullMsgId::new(peer, MsgId::try_new(45).expect("msg 45"));
    let msg_b = FullMsgId::new(peer, MsgId::try_new(456).expect("msg 456"));
    let msg_c = FullMsgId::new(peer, MsgId::try_new(789).expect("msg 789"));

    // Oversized blob rejected.
    let oversized = block_on_ready(cache.put_media(msg_a, Bytes::from(vec![0xAA; 65])));
    assert!(oversized.is_err(), "blob over max_file_bytes must fail");

    // Deduplicated sharing between msg_a and msg_b; purging msg_a must leave msg_b intact!
    let shared_payload = Bytes::from(vec![0x11; 40]);
    let digest_a = block_on_ready(cache.put_media(msg_a, shared_payload.clone())).expect("put A");
    let digest_b = block_on_ready(cache.put_media(msg_b, shared_payload.clone())).expect("put B");
    assert_eq!(
        digest_a, digest_b,
        "identical bytes must share blake3 digest"
    );

    block_on_ready(cache.purge_media(msg_a)).expect("purge A");
    assert!(
        block_on_ready(cache.get_media(msg_a))
            .expect("get A")
            .is_none(),
        "purged A must no longer resolve"
    );
    assert_eq!(
        block_on_ready(cache.get_media(msg_b)).expect("get B"),
        Some(shared_payload),
        "purging A must not drop deduplicated blob still referenced by B"
    );

    // Add distinct entries to force LRU eviction over 128B budget.
    let payload_c = Bytes::from(vec![0x22; 60]);
    let payload_d = Bytes::from(vec![0x33; 60]);
    let msg_d = FullMsgId::new(peer, MsgId::try_new(999).expect("msg 999"));
    block_on_ready(cache.put_media(msg_c, payload_c)).expect("put C");
    block_on_ready(cache.put_media(msg_d, payload_d)).expect("put D triggers eviction of oldest B");

    assert!(
        cache.total_blob_bytes().expect("blob bytes") <= 128,
        "LRU eviction must keep total cached bytes within budget"
    );
    assert!(
        block_on_ready(cache.get_media(msg_b))
            .expect("get evicted B")
            .is_none(),
        "oldest unpinned entry B must be evicted first"
    );

    // Watched Media pending/ -> kept/ lifecycle + prefix isolation (45 vs 456).
    cache
        .store_watched_pending(7, msg_a, 900, "nonceA", "jpg", b"photo-45")
        .expect("store pending 45");
    cache
        .store_watched_pending(7, msg_b, 901, "nonceB", "mp4", b"video-456")
        .expect("store pending 456");

    let promoted = cache
        .promote_watched_to_kept(7, msg_a)
        .expect("promote msg 45");
    assert_eq!(
        promoted.len(),
        1,
        "promoting msg 45 must NOT match or move msg 456"
    );
    let kept_45 = cache.list_watched_kept(7, msg_a).expect("list kept 45");
    assert_eq!(kept_45.len(), 1, "kept/ should contain only msg 45");
    assert!(
        kept_45[0]
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("v2_7_500_45_900_nonceA.jpg")),
        "kept file name must preserve exact v2_<session>_<dialog>_<msg>_<media>_<nonce>.<ext> format"
    );
    assert!(
        cache
            .list_watched_kept(7, msg_b)
            .expect("list kept 456")
            .is_empty(),
        "msg 456 must still reside in pending/"
    );

    assert_eq!(
        cache
            .purge_watched_dialog(7, peer)
            .expect("purge watched dialog"),
        2,
        "purge_watched_dialog must remove both pending and kept files"
    );
}

#[test]
fn settings_atomic_roundtrip_broken_rescue_and_per_key_repair() {
    let dir = TempDirGuard::new("settings");
    let path = dir.path.join("luxury_settings.json");
    let repo = JsonSettingsRepository::new(&path);

    let initial = LuxurySettings {
        theme_preset: ThemePreset::Daylight,
        avatar_corners: 12,
        deleted_mark: CompactString::from("[del]"),
        ..LuxurySettings::default()
    };

    block_on_ready(repo.save_settings(&initial)).expect("save valid settings");
    let loaded = block_on_ready(repo.load_settings()).expect("load valid settings");
    assert_eq!(loaded, initial, "atomic JSON settings roundtrip mismatch");

    // Partial corruption (valid theme preserved, out-of-range avatar_corners & invalid type repaired).
    let partial_json = r#"{
        "theme_preset": "ClassicDark",
        "avatar_corners": 999,
        "wide_multiplier": "not-a-float",
        "deleted_mark": "[kept]"
    }"#;
    fs::write(&path, partial_json).expect("write partially corrupt json");
    let repaired = block_on_ready(repo.load_settings()).expect("repair partial json");
    assert_eq!(
        repaired.theme_preset,
        ThemePreset::ClassicDark,
        "valid theme_preset must survive per-key repair"
    );
    assert_eq!(
        repaired.deleted_mark.as_str(),
        "[kept]",
        "valid deleted_mark must survive per-key repair"
    );
    assert_eq!(
        repaired.avatar_corners,
        LuxurySettings::default().avatar_corners,
        "out-of-range avatar_corners must revert to default"
    );

    // Completely broken JSON -> preserved as .broken.<ts>.
    fs::write(&path, "{broken json!!!").expect("write broken json");
    let fallback = block_on_ready(repo.load_settings()).expect("rescue broken json");
    assert_eq!(
        fallback,
        LuxurySettings::default(),
        "corrupt JSON must fall back to defaults"
    );
    assert!(
        !path.exists(),
        "original damaged path must have been moved away"
    );
    let broken_count = fs::read_dir(&dir.path)
        .expect("scan dir for .broken")
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("luxury_settings.json.broken."))
        })
        .count();
    assert_eq!(
        broken_count, 1,
        "expected exactly 1 rescued .broken.<ts> file"
    );

    // Oversized > 4 MiB file -> also rescued as .broken.<ts>.
    let oversized = vec![b' '; MAX_SETTINGS_BYTES + 16];
    fs::write(&path, oversized).expect("write >4 MiB settings file");
    let fallback_big = block_on_ready(repo.load_settings()).expect("rescue >4 MiB settings");
    assert_eq!(
        fallback_big,
        LuxurySettings::default(),
        "oversized file must reset"
    );
    let broken_count_after = fs::read_dir(&dir.path)
        .expect("scan dir for second .broken")
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("luxury_settings.json.broken."))
        })
        .count();
    assert!(
        broken_count_after >= 2,
        "oversized settings file must also be preserved as .broken.<ts>"
    );
}

#[cfg(feature = "legacy-import")]
fn seed_legacy_ayudata_db(sqlite_path: &std::path::Path) {
    use rusqlite::Connection;

    let conn = Connection::open(sqlite_path).expect("create test ayudata.db");
    conn.execute_batch(
        "CREATE TABLE DeletedMessage (
            fakeId INTEGER PRIMARY KEY AUTOINCREMENT,
            userId INTEGER NOT NULL,
            dialogId INTEGER NOT NULL,
            groupedId INTEGER NOT NULL,
            peerId INTEGER NOT NULL,
            fromId INTEGER NOT NULL,
            topicId INTEGER NOT NULL,
            messageId INTEGER NOT NULL,
            date INTEGER NOT NULL,
            flags INTEGER NOT NULL,
            editDate INTEGER NOT NULL,
            views INTEGER NOT NULL,
            postAuthor TEXT NOT NULL,
            entityCreateDate INTEGER NOT NULL,
            text TEXT NOT NULL,
            textEntities BLOB NOT NULL,
            fwdPostAuthor TEXT NOT NULL,
            replyFlags INTEGER NOT NULL,
            replyMessageId INTEGER NOT NULL,
            replyPeerId INTEGER NOT NULL,
            replyTopId INTEGER NOT NULL,
            replyForumTopic INTEGER NOT NULL,
            replySerialized BLOB NOT NULL,
            mediaPath TEXT NOT NULL,
            hqThumbPath TEXT NOT NULL,
            documentType INTEGER NOT NULL,
            documentSerialized BLOB NOT NULL,
            thumbsSerialized BLOB NOT NULL,
            documentAttributesSerialized BLOB NOT NULL,
            mimeType TEXT NOT NULL
        );
        CREATE TABLE EditedMessage (
            fakeId INTEGER PRIMARY KEY AUTOINCREMENT,
            userId INTEGER NOT NULL,
            dialogId INTEGER NOT NULL,
            groupedId INTEGER NOT NULL,
            peerId INTEGER NOT NULL,
            fromId INTEGER NOT NULL,
            topicId INTEGER NOT NULL,
            messageId INTEGER NOT NULL,
            date INTEGER NOT NULL,
            flags INTEGER NOT NULL,
            editDate INTEGER NOT NULL,
            views INTEGER NOT NULL,
            postAuthor TEXT NOT NULL,
            entityCreateDate INTEGER NOT NULL,
            text TEXT NOT NULL,
            textEntities BLOB NOT NULL
        );",
    )
    .expect("create ayudata schema");

    conn.execute(
        "INSERT INTO DeletedMessage VALUES (
            NULL, 100, -100123456, 0, -100123456, 55, 0, 777,
            1700000100, 0, 0, 12, 'Author', 0, 'Restored deleted heritage', X'',
            '', 0, 0, 0, 0, 0, X'', '/', '', 0, X'', X'', X'', ''
        )",
        [],
    )
    .expect("insert legacy deleted row");

    conn.execute(
        "INSERT INTO EditedMessage VALUES (
            NULL, 100, -100123456, 0, -100123456, 55, 0, 777,
            1700000100, 0, 1700000200, 12, 'Author', 0, 'Original before edit', X''
        )",
        [],
    )
    .expect("insert legacy edited row");
}

#[cfg(feature = "legacy-import")]
#[test]
fn legacy_sqlite_import_migrates_deleted_and_edited_readonly() {
    use luxurygram_storage::import_ayudata_readonly;

    let dir = TempDirGuard::new("legacy");
    let sqlite_path = dir.path.join("ayudata.db");
    seed_legacy_ayudata_db(&sqlite_path);

    let archive = RedbArchiveRepository::open(dir.path.join("archive.redb")).expect("open archive");
    let search = TantivySearchIndex::open_in_ram().expect("open ram search");
    let report =
        import_ayudata_readonly(&sqlite_path, &archive, Some(&search)).expect("import ayudata.db");

    assert_eq!(
        report.deleted_imported, 1,
        "expected 1 deleted row imported"
    );
    assert_eq!(report.edited_imported, 1, "expected 1 edited row imported");
    assert_eq!(report.skipped_rows, 0, "expected 0 skipped rows");

    let account = make_account(100);
    let dialog = make_peer(-100_123_456);
    let hits = block_on_ready(search.search_substrings(account, Some(dialog), "heritage", 10))
        .expect("search imported deleted message");
    assert_eq!(
        hits,
        vec![FullMsgId::new(
            dialog,
            MsgId::try_new(777).expect("msg 777")
        )],
        "imported deleted message must be indexed in Tantivy"
    );

    let revs = block_on_ready(archive.query_edit_revisions(
        account,
        FullMsgId::new(dialog, MsgId::try_new(777).expect("msg 777")),
    ))
    .expect("query imported edit revisions");
    assert_eq!(revs.len(), 1, "expected imported edit revision");
    assert_eq!(
        revs[0].text.as_str(),
        "Original before edit",
        "imported edit text mismatch"
    );
}
