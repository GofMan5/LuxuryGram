//! Pure, zero-I/O English and Russian localization catalog, pluralizer, and
//! brand sanitizer for `LuxuryGram`.
//!
//! All lookups are static, lock-free, and verified at compile time so every
//! [`LangKey`] has both [`Locale::En`] and [`Locale::Ru`] copy with zero
//! `AyuGram` brand leakage.

#![forbid(unsafe_code)]

pub mod catalog;
mod catalog_en;
mod catalog_ru;
pub mod error;
pub mod format;
pub mod keys;
pub mod locale;
pub mod plural;
pub mod sanitize;

pub use crate::catalog::{lookup, translate};
pub use crate::error::L10nError;
pub use crate::format::{
    format_cache_size, format_compact_counter, format_deleted_count, format_excluded_count,
    format_filtered_count, format_flood_wait, format_forward_progress,
    format_forward_skipped_count, format_funstat_balance, format_named, format_peer_id,
    format_plural, format_selected_count, format_unread_count, format_watcher_earlier_count,
    format_watcher_media_save_failed, format_watcher_message_id, format_websocket_direct_status,
};
pub use crate::keys::LangKey;
pub use crate::locale::Locale;
pub use crate::plural::{PluralCategory, PluralForms, classify_plural};
pub use crate::sanitize::{contains_legacy_brand, sanitize_branding};
