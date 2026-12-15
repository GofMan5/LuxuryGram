//! Cross-script font fallback chain (GitHub Issue #4) ensuring rare Unicode blocks
//! (`𖠋` Bamum Supplement, `𐙚` Linear A, `ᨠᩧ` Tai Tham + combining marks, Burmese, Tibetan)
//! shape cleanly across GPUI elements and [`LuxuryTextInput`](crate::components::LuxuryTextInput).

use std::sync::OnceLock;

use gpui::{Font, FontFallbacks, font};

/// Windows/desktop fallback family order matching `style_core_font.cpp:346-356`
/// plus Rare Unicode coverage (`Segoe UI Historic`, `Sans Serif Collection`, `Ebrima`, `Nirmala UI`).
pub const RARE_UNICODE_FALLBACK_FAMILIES: [&str; 8] = [
    "Segoe UI Historic",
    "Sans Serif Collection",
    "Segoe UI Symbol",
    "Ebrima",
    "Nirmala UI",
    "Cambria Math",
    "Segoe UI Emoji",
    "Segoe UI",
];

/// Rare Unicode regression fixture labels required by GitHub Issue #4.
pub const ISSUE_4_UNICODE_SAMPLES: [(&str, &str); 4] = [
    ("Bamum Supplement (U+1680B)", "𖠋"),
    ("Linear A (U+1065A)", "𐙚"),
    ("Tai Tham + Mark (U+1A20 U+1A67)", "ᨠᩧ"),
    ("Scripts + Emoji", "Привет 日本語 မြန်မာ བོད་ཡིག 🔥"),
];

static CACHED_FALLBACKS: OnceLock<FontFallbacks> = OnceLock::new();

/// Returns the cached [`FontFallbacks`] list for Rare Unicode script fallback.
#[must_use]
pub fn luxury_font_fallbacks() -> FontFallbacks {
    CACHED_FALLBACKS
        .get_or_init(|| {
            FontFallbacks::from_fonts(
                RARE_UNICODE_FALLBACK_FAMILIES
                    .iter()
                    .map(|&name| String::from(name))
                    .collect(),
            )
        })
        .clone()
}

/// Primary UI [`Font`] configured with Rare Unicode script fallbacks.
#[must_use]
pub fn luxury_ui_font() -> Font {
    font_with_fallbacks("Segoe UI")
}

/// Constructs a [`Font`] for `family` (such as a monospace code/peer-ID family)
/// wired to [`luxury_font_fallbacks`].
#[must_use]
pub fn font_with_fallbacks(family: &str) -> Font {
    let resolved = if family.trim().is_empty() {
        "Segoe UI"
    } else {
        family
    };
    let mut f = font(resolved.to_owned());
    f.fallbacks = Some(luxury_font_fallbacks());
    f
}
