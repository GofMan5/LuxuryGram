//! Pure-Rust encrypted ACID storage, anti-recall archive, trigram substring
//! search index, content-addressed media cache, and atomic settings repository.
//!
//! All storage backends avoid C FFI by default (`redb`, `Argon2id`, `ChaCha20-Poly1305`,
//! `rkyv`, `lz4_flex`, `tantivy`, `blake3`). An optional read-only legacy SQLite
//! migration path lives behind the `legacy-import` feature flag.

#![forbid(unsafe_code)]

pub mod archive;
pub mod codec;
pub mod error;
#[cfg(feature = "legacy-import")]
pub mod legacy_import;
pub mod media_cache;
pub mod search;
pub mod settings_store;
pub mod vault;

pub use archive::{MAX_WATCHER_ROWS_PER_PEER, RedbArchiveRepository};
pub use codec::{MAX_PACKED_UNCOMPRESSED_BYTES, PACK_MIN_BYTES, PACK_MIN_SAVINGS_BYTES};
pub use error::StorageError;
#[cfg(feature = "legacy-import")]
pub use legacy_import::{LegacyImportReport, import_ayudata_readonly};
pub use media_cache::{DiskMediaCache, MAX_MEDIA_FILE_BYTES, MAX_MEDIA_TOTAL_BYTES};
pub use search::{SharedSearchIndex, TantivySearchIndex};
pub use settings_store::JsonSettingsRepository;
pub use vault::{RedbGrammersSession, RedbSessionVault};
