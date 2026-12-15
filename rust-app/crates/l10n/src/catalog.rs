//! Static localization catalog lookup across [`Locale`] and [`LangKey`].

use crate::catalog_en::EN_TABLE;
use crate::catalog_ru::RU_TABLE;
use crate::keys::LangKey;
use crate::locale::Locale;

pub(crate) const fn build_table<const N: usize>(
    entries: &[(LangKey, &'static str); N],
) -> [&'static str; N] {
    let mut table = [""; N];
    let mut populated = [false; N];
    let mut i = 0_usize;

    while i < N {
        let (key, value) = entries[i];
        let idx = key.index();
        assert!(!populated[idx], "duplicate LangKey entry in catalog table");
        assert!(!value.is_empty(), "empty localized string in catalog table");
        table[idx] = value;
        populated[idx] = true;
        i += 1;
    }

    let mut j = 0_usize;
    while j < N {
        assert!(populated[j], "missing LangKey entry in catalog table");
        j += 1;
    }

    table
}

/// Looks up the static user-facing string for `key` in `locale`.
///
/// Guaranteed `O(1)` lock-free and allocation-free slice lookup backed by
/// compile-time completeness validation.
pub const fn lookup(locale: Locale, key: LangKey) -> &'static str {
    let idx = key.index();
    match locale {
        Locale::En => EN_TABLE[idx],
        Locale::Ru => RU_TABLE[idx],
    }
}

/// Ergonomic alias for [`lookup`].
pub const fn translate(locale: Locale, key: LangKey) -> &'static str {
    lookup(locale, key)
}
