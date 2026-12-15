//! Optional read-only legacy `ayudata.db` (`SQLite`) migration importer
//! enabled behind `--features legacy-import`.

use std::collections::HashMap;
use std::path::Path;

use compact_str::CompactString;
use luxurygram_domain::{AccountId, FullMsgId, MessageRecord, MsgFlags, MsgId, PeerId, TopicId};
use rusqlite::{Connection, OpenFlags};
use smallvec::SmallVec;

use crate::archive::RedbArchiveRepository;
use crate::error::StorageError;
use crate::search::TantivySearchIndex;

const IMPORT_BATCH_SIZE: usize = 512;

/// Summary counters returned by [`import_ayudata_readonly`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LegacyImportReport {
    /// Total `DeletedMessage` rows migrated into [`RedbArchiveRepository`].
    pub deleted_imported: usize,
    /// Total `EditedMessage` revisions migrated into [`RedbArchiveRepository`].
    pub edited_imported: usize,
    /// Rows skipped due to zero/invalid domain IDs.
    pub skipped_rows: usize,
}

/// Imports `DeletedMessage` and `EditedMessage` records read-only from a C++ `ayudata.db`.
///
/// Works seamlessly on both 16-column `LuxuryMessageBase` tables and legacy 18+/30-column
/// `DeletedMessage` tables by querying explicit named columns in batches of 512.
///
/// # Errors
///
/// Returns [`StorageError::LegacySqlite`] if SQLite opening or querying fails, or
/// [`StorageError`] if archive/search persistence fails.
pub fn import_ayudata_readonly(
    sqlite_path: &Path,
    archive: &RedbArchiveRepository,
    search: Option<&TantivySearchIndex>,
) -> Result<LegacyImportReport, StorageError> {
    let conn = Connection::open_with_flags(
        sqlite_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| StorageError::LegacySqlite {
        context: "open ayudata.db read-only",
        source: Box::new(e),
    })?;

    let mut report = LegacyImportReport::default();

    if table_exists(&conn, "DeletedMessage")? {
        import_deleted_table(&conn, archive, search, &mut report)?;
    }
    if table_exists(&conn, "EditedMessage")? {
        import_edited_table(&conn, archive, &mut report)?;
    }

    Ok(report)
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, StorageError> {
    let mut stmt = conn
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 LIMIT 1")
        .map_err(|e| StorageError::LegacySqlite {
            context: "inspect sqlite_master",
            source: Box::new(e),
        })?;
    let exists = stmt.query_row([table], |_| Ok(())).is_ok();
    Ok(exists)
}

fn import_deleted_table(
    conn: &Connection,
    archive: &RedbArchiveRepository,
    search: Option<&TantivySearchIndex>,
    report: &mut LegacyImportReport,
) -> Result<(), StorageError> {
    let mut stmt = conn
        .prepare(
            "SELECT userId, dialogId, fromId, peerId, topicId, messageId, \
             date, editDate, flags, postAuthor, text \
             FROM DeletedMessage ORDER BY userId, dialogId, messageId ASC",
        )
        .map_err(|e| StorageError::LegacySqlite {
            context: "prepare DeletedMessage select",
            source: Box::new(e),
        })?;

    let mut rows = stmt.query([]).map_err(|e| StorageError::LegacySqlite {
        context: "query DeletedMessage rows",
        source: Box::new(e),
    })?;

    let mut batches: HashMap<AccountId, Vec<MessageRecord>> = HashMap::new();
    while let Some(row) = rows.next().map_err(|e| StorageError::LegacySqlite {
        context: "step DeletedMessage row",
        source: Box::new(e),
    })? {
        let Some((account, record)) = decode_sqlite_message_row(row, ImportRowKind::Deleted)?
        else {
            report.skipped_rows += 1;
            continue;
        };

        let entry = batches.entry(account).or_default();
        entry.push(record);
        if entry.len() >= IMPORT_BATCH_SIZE {
            let chunk = std::mem::take(entry);
            flush_deleted_batch(account, &chunk, archive, search, report)?;
        }
    }

    for (account, chunk) in batches {
        if !chunk.is_empty() {
            flush_deleted_batch(account, &chunk, archive, search, report)?;
        }
    }

    Ok(())
}

fn flush_deleted_batch(
    account: AccountId,
    chunk: &[MessageRecord],
    archive: &RedbArchiveRepository,
    search: Option<&TantivySearchIndex>,
    report: &mut LegacyImportReport,
) -> Result<(), StorageError> {
    archive.save_deleted_messages_sync(account, chunk)?;
    if let Some(index) = search {
        index.index_messages_sync(account, chunk)?;
    }
    report.deleted_imported += chunk.len();
    Ok(())
}

fn import_edited_table(
    conn: &Connection,
    archive: &RedbArchiveRepository,
    report: &mut LegacyImportReport,
) -> Result<(), StorageError> {
    let mut stmt = conn
        .prepare(
            "SELECT userId, dialogId, fromId, peerId, topicId, messageId, \
             date, editDate, flags, postAuthor, text \
             FROM EditedMessage ORDER BY fakeId ASC",
        )
        .map_err(|e| StorageError::LegacySqlite {
            context: "prepare EditedMessage select",
            source: Box::new(e),
        })?;

    let mut rows = stmt.query([]).map_err(|e| StorageError::LegacySqlite {
        context: "query EditedMessage rows",
        source: Box::new(e),
    })?;

    while let Some(row) = rows.next().map_err(|e| StorageError::LegacySqlite {
        context: "step EditedMessage row",
        source: Box::new(e),
    })? {
        let Some((account, record)) = decode_sqlite_message_row(row, ImportRowKind::Edited)? else {
            report.skipped_rows += 1;
            continue;
        };
        archive.save_edited_revision_sync(account, &record)?;
        report.edited_imported += 1;
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportRowKind {
    Deleted,
    Edited,
}

fn decode_sqlite_message_row(
    row: &rusqlite::Row<'_>,
    row_kind: ImportRowKind,
) -> Result<Option<(AccountId, MessageRecord)>, StorageError> {
    let read_i64 = |idx: usize, field: &'static str| -> Result<i64, StorageError> {
        row.get::<_, i64>(idx)
            .map_err(|e| StorageError::LegacySqlite {
                context: field,
                source: Box::new(e),
            })
    };
    let read_str = |idx: usize, field: &'static str| -> Result<String, StorageError> {
        row.get::<_, Option<String>>(idx)
            .map(Option::unwrap_or_default)
            .map_err(|e| StorageError::LegacySqlite {
                context: field,
                source: Box::new(e),
            })
    };

    let user_raw = read_i64(0, "sqlite userId")?;
    let dialog_raw = read_i64(1, "sqlite dialogId")?;
    let from_raw = read_i64(2, "sqlite fromId")?;
    let peer_raw = read_i64(3, "sqlite peerId")?;
    let topic_raw = read_i64(4, "sqlite topicId")?;
    let msg_raw = read_i64(5, "sqlite messageId")?;
    let date_unix = read_i64(6, "sqlite date")?;
    let edit_date_raw = read_i64(7, "sqlite editDate")?;
    let _legacy_flags = read_i64(8, "sqlite flags")?;
    let post_author = read_str(9, "sqlite postAuthor")?;
    let text = read_str(10, "sqlite text")?;

    let Ok(account) = AccountId::try_new(user_raw) else {
        return Ok(None);
    };
    let Ok(dialog) = PeerId::try_new(dialog_raw) else {
        return Ok(None);
    };
    let Ok(msg) = MsgId::try_new(msg_raw) else {
        return Ok(None);
    };

    let sender = PeerId::try_new(from_raw)
        .or_else(|_| PeerId::try_new(peer_raw))
        .unwrap_or(dialog);
    let topic = i32::try_from(topic_raw)
        .ok()
        .and_then(|v| TopicId::try_new(v).ok())
        .unwrap_or(TopicId::NONE);

    let mut flags = MsgFlags::empty();
    match row_kind {
        ImportRowKind::Deleted => flags.insert(MsgFlags::DELETED),
        ImportRowKind::Edited => flags.insert(MsgFlags::EDITED),
    }

    let edit_date_unix = if edit_date_raw > 0 {
        Some(edit_date_raw)
    } else {
        None
    };

    let record = MessageRecord {
        id: FullMsgId::new(dialog, msg),
        topic,
        sender,
        sender_name: CompactString::from(post_author),
        reply_to: None,
        date_unix,
        edit_date_unix,
        flags,
        text: CompactString::from(text),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        media: None,
    };

    Ok(Some((account, record)))
}
