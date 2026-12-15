//! Typed storage, encryption, codec, and search error definitions.

use luxurygram_domain::DomainError;
use thiserror::Error;

/// Errors raised by encrypted vaults, `redb` repositories, `tantivy` search,
/// `DiskMediaCache`, settings persistence, or optional legacy SQLite import.
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum StorageError {
    /// Filesystem I/O failure with context label.
    #[error("storage I/O failure during {context}: {source}")]
    Io {
        /// Short operation identifier.
        context: &'static str,
        /// Underlying OS I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to open or initialize a `redb` database file.
    #[error("redb database error during {context}: {source}")]
    RedbDatabase {
        /// Operation that triggered the failure.
        context: &'static str,
        /// Boxed `redb::DatabaseError` keeping enum size small.
        #[source]
        source: Box<redb::DatabaseError>,
    },

    /// Failed to start a `redb` read or write transaction.
    #[error("redb transaction error: {source}")]
    RedbTransaction {
        /// Boxed `redb::TransactionError`.
        #[source]
        source: Box<redb::TransactionError>,
    },

    /// Failed to open a `redb` table.
    #[error("redb table error: {source}")]
    RedbTable {
        /// Boxed `redb::TableError`.
        #[source]
        source: Box<redb::TableError>,
    },

    /// Failed reading/writing a key-value entry in `redb`.
    #[error("redb storage error: {source}")]
    RedbStorage {
        /// Boxed `redb::StorageError`.
        #[source]
        source: Box<redb::StorageError>,
    },

    /// Failed committing a `redb` write transaction.
    #[error("redb commit error: {source}")]
    RedbCommit {
        /// Boxed `redb::CommitError`.
        #[source]
        source: Box<redb::CommitError>,
    },

    /// `Argon2id` derivation or `ChaCha20-Poly1305` authentication failure.
    #[error("vault cryptography error: {reason}")]
    Crypto {
        /// Non-sensitive failure summary without key material.
        reason: &'static str,
    },

    /// Serialization, zero-copy `rkyv` validation, `LZ4` unpacking, or JSON codec error.
    #[error("storage codec error: {reason}")]
    Codec {
        /// Codec failure description.
        reason: &'static str,
    },

    /// `Tantivy` full-text index or query failure.
    #[error("search index error during {context}: {message}")]
    Search {
        /// Indexing/query phase label.
        context: &'static str,
        /// Diagnostic error string from `tantivy`.
        message: String,
    },

    /// A persisted artifact or payload exceeded its configured hard byte budget.
    #[error("storage payload `{field}` exceeded limit: {actual} > {limit} bytes")]
    Oversized {
        /// Bounded artifact name.
        field: &'static str,
        /// Observed size in bytes.
        actual: u64,
        /// Enforced maximum limit in bytes.
        limit: u64,
    },

    /// Path validation rejected an unsafe or non-canonical filename/directory.
    #[error("invalid storage path component: {reason}")]
    InvalidPath {
        /// Safe validation reason.
        reason: &'static str,
    },

    /// Legacy `ayudata.db` import failed.
    #[cfg(feature = "legacy-import")]
    #[error("legacy sqlite import error during {context}: {source}")]
    LegacySqlite {
        /// SQLite phase label.
        context: &'static str,
        /// Boxed `rusqlite::Error`.
        #[source]
        source: Box<rusqlite::Error>,
    },

    /// Propagated domain validation error.
    #[error(transparent)]
    Domain(#[from] DomainError),
}

impl StorageError {
    pub(crate) fn io(context: &'static str, source: std::io::Error) -> Self {
        Self::Io { context, source }
    }

    pub(crate) fn search(context: &'static str, err: &tantivy::TantivyError) -> Self {
        Self::Search {
            context,
            message: err.to_string(),
        }
    }

    /// Maps this storage failure into a domain-boundary [`DomainError`].
    pub fn into_domain_error(self) -> DomainError {
        tracing::error!(error = %self, "storage operation failed");
        let reason = match self {
            Self::Domain(err) => return err,
            Self::Io { context, .. } => context,
            Self::RedbDatabase { context, .. } => context,
            Self::RedbTransaction { .. } => "redb transaction failed",
            Self::RedbTable { .. } => "redb table open failed",
            Self::RedbStorage { .. } => "redb storage operation failed",
            Self::RedbCommit { .. } => "redb transaction commit failed",
            Self::Crypto { reason } => reason,
            Self::Codec { reason } => reason,
            Self::Search { context, .. } => context,
            Self::Oversized { field, .. } => field,
            Self::InvalidPath { reason } => reason,
            #[cfg(feature = "legacy-import")]
            Self::LegacySqlite { context, .. } => context,
        };
        DomainError::Unsupported { reason }
    }
}

impl From<redb::TransactionError> for StorageError {
    fn from(source: redb::TransactionError) -> Self {
        Self::RedbTransaction {
            source: Box::new(source),
        }
    }
}

impl From<redb::TableError> for StorageError {
    fn from(source: redb::TableError) -> Self {
        Self::RedbTable {
            source: Box::new(source),
        }
    }
}

impl From<redb::StorageError> for StorageError {
    fn from(source: redb::StorageError) -> Self {
        Self::RedbStorage {
            source: Box::new(source),
        }
    }
}

impl From<redb::CommitError> for StorageError {
    fn from(source: redb::CommitError) -> Self {
        Self::RedbCommit {
            source: Box::new(source),
        }
    }
}
