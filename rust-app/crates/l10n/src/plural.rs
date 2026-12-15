//! CLDR cardinal plural classification for English and Russian.

use serde::{Deserialize, Serialize};

use crate::locale::Locale;

/// CLDR pluralization categories supported by Telegram localization packs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluralCategory {
    /// Explicit zero category (`#zero`).
    Zero,
    /// Singular category (`#one`).
    One,
    /// Dual category (`#two`).
    Two,
    /// Small-group category (`#few`, e.g., Russian 2..4, 22..24).
    Few,
    /// Large-group category (`#many`, e.g., Russian 0, 5..20, 25..30).
    Many,
    /// General fallback category (`#other`).
    Other,
}

impl PluralCategory {
    /// Postfix tag used in Telegram `.strings` keys (`#one`, `#few`, `#many`, `#other`).
    pub const fn postfix(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }
}

/// Classifies a non-negative cardinal integer into its [`PluralCategory`] for `locale`.
///
/// Follows Unicode CLDR cardinal integer rules:
/// - [`Locale::En`]: `1 -> One`, all other values -> `Other`.
/// - [`Locale::Ru`]:
///   - `n % 10 == 1 && n % 100 != 11 -> One`
///   - `(2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) -> Few`
///   - all other integers -> `Many`
pub const fn classify_plural(locale: Locale, count: u64) -> PluralCategory {
    match locale {
        Locale::En => {
            if count == 1 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
        Locale::Ru => {
            let mod10 = count % 10;
            let mod100 = count % 100;
            if mod10 == 1 && mod100 != 11 {
                PluralCategory::One
            } else if mod10 >= 2 && mod10 <= 4 && !(mod100 >= 12 && mod100 <= 14) {
                PluralCategory::Few
            } else {
                PluralCategory::Many
            }
        }
    }
}

/// Plural template variants for a parameterized message containing `{count}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluralForms {
    /// Template for [`PluralCategory::Zero`].
    pub zero: Option<&'static str>,
    /// Template for [`PluralCategory::One`].
    pub one: Option<&'static str>,
    /// Template for [`PluralCategory::Two`].
    pub two: Option<&'static str>,
    /// Template for [`PluralCategory::Few`].
    pub few: Option<&'static str>,
    /// Template for [`PluralCategory::Many`].
    pub many: Option<&'static str>,
    /// Mandatory fallback template for [`PluralCategory::Other`] or omitted categories.
    pub other: &'static str,
}

impl PluralForms {
    /// Constructs a two-form English plural template set (`One` and `Other`).
    pub const fn english(one: &'static str, other: &'static str) -> Self {
        Self {
            zero: None,
            one: Some(one),
            two: None,
            few: None,
            many: None,
            other,
        }
    }

    /// Constructs a Russian plural template set (`One`, `Few`, `Many`, `Other`).
    pub const fn russian(
        one: &'static str,
        few: &'static str,
        many: &'static str,
        other: &'static str,
    ) -> Self {
        Self {
            zero: None,
            one: Some(one),
            two: None,
            few: Some(few),
            many: Some(many),
            other,
        }
    }

    /// Selects the template string matching `category`, falling back to `other`.
    pub const fn select(self, category: PluralCategory) -> &'static str {
        let specific = match category {
            PluralCategory::Zero => self.zero,
            PluralCategory::One => self.one,
            PluralCategory::Two => self.two,
            PluralCategory::Few => self.few,
            PluralCategory::Many => self.many,
            PluralCategory::Other => None,
        };
        match specific {
            Some(text) => text,
            None => self.other,
        }
    }
}
