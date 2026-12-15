//! Typed error definitions for localization lookups and formatting.

use compact_str::CompactString;
use thiserror::Error;

/// Errors returned by localization parsing and template formatting APIs.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum L10nError {
    /// The provided locale string does not map to a supported language.
    #[error("unsupported locale code: {code}")]
    UnsupportedLocale {
        /// Raw locale code passed by the caller.
        code: CompactString,
    },

    /// A template expected a named placeholder that was not supplied.
    #[error("missing placeholder `{{{placeholder}}}` for localization key `{key}`")]
    MissingPlaceholder {
        /// Wire key of the localized string template.
        key: &'static str,
        /// Placeholder identifier without braces.
        placeholder: CompactString,
    },

    /// A template contained an unclosed `{` placeholder delimiter.
    #[error("unclosed placeholder brace in localization key `{key}`")]
    UnclosedPlaceholder {
        /// Wire key of the malformed template.
        key: &'static str,
    },
}
