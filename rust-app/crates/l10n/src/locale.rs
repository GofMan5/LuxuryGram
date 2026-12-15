//! Supported UI locales and BCP-47 / Telegram language code parsing.

use core::fmt;
use core::str::FromStr;

use compact_str::CompactString;
use serde::{Deserialize, Serialize};

use crate::error::L10nError;

/// Supported UI languages for `LuxuryGram`.
#[non_exhaustive]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum Locale {
    /// English (`en`), also used as the default fallback locale.
    #[default]
    #[serde(rename = "en")]
    En,
    /// Russian (`ru`), with full CLDR cardinal pluralization and native copy.
    #[serde(rename = "ru")]
    Ru,
}

impl Locale {
    /// Complete ordered slice of every compiled-in locale.
    pub const ALL: [Self; 2] = [Self::En, Self::Ru];

    /// Canonical lowercase ISO 639-1 code (`"en"` or `"ru"`).
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
        }
    }

    /// Native autonym displayed in the language switcher.
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ru => "Русский",
        }
    }

    /// Fallback locale used if an override pack omits a string.
    #[must_use]
    pub const fn fallback(self) -> Self {
        match self {
            Self::En | Self::Ru => Self::En,
        }
    }

    /// Parses a language code (`"en"`, `"en-US"`, `"ru"`, `"ru_RU"`).
    ///
    /// Matching is ASCII case-insensitive on the primary subtag before `-` or `_`.
    ///
    /// # Errors
    ///
    /// Returns [`L10nError::UnsupportedLocale`] if `code` is empty or does not
    /// identify English or Russian.
    pub fn parse_strict(code: &str) -> Result<Self, L10nError> {
        let trimmed = code.trim();
        let primary = trimmed.split(['-', '_']).next().unwrap_or_default();

        if primary.eq_ignore_ascii_case("en") {
            Ok(Self::En)
        } else if primary.eq_ignore_ascii_case("ru") {
            Ok(Self::Ru)
        } else {
            Err(L10nError::UnsupportedLocale {
                code: CompactString::from(trimmed),
            })
        }
    }

    /// Parses a language code and falls back to [`Locale::En`] if unrecognized.
    pub fn from_code_or_default(code: &str) -> Self {
        Self::parse_strict(code).unwrap_or_default()
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl FromStr for Locale {
    type Err = L10nError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_strict(s)
    }
}
