//! Bundled Telegram Desktop UI fonts (`Open Sans` + `Vazirmatn UI NL`) and cross-script
//! fallback chain (GitHub Issue #4) ensuring rare Unicode blocks (`𖠋`, `𐙚`, `ᨠᩧ`, Burmese,
//! Tibetan, Persian/Arabic, color emoji) shape cleanly across GPUI elements and
//! [`LuxuryTextInput`](crate::components::LuxuryTextInput).

use std::borrow::Cow;
use std::sync::OnceLock;

use gpui::{App, Font, FontFallbacks, font};
use tracing::warn;

/// Primary bundled UI font family matching Telegram Desktop (`style_core_font.cpp`).
pub const PRIMARY_UI_FONT_FAMILY: &str = "Open Sans";

/// Bundled Persian/Arabic fallback UI font family (`Telegram/lib_ui/fonts/Vazirmatn-UI-NL-*`).
pub const PERSIAN_UI_FONT_FAMILY: &str = "Vazirmatn UI NL";

const BUNDLED_FONT_BYTES: [&[u8]; 6] = [
    include_bytes!("../../../assets/fonts/OpenSans-Regular.ttf"),
    include_bytes!("../../../assets/fonts/OpenSans-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/OpenSans-Italic.ttf"),
    include_bytes!("../../../assets/fonts/OpenSans-SemiBoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/Vazirmatn-UI-NL-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Vazirmatn-UI-NL-SemiBold.ttf"),
];

/// Ordered fallback family chain placing `Vazirmatn UI NL` first, color `Segoe UI Emoji`
/// ahead of monochrome `Segoe UI Symbol`, and full Rare Unicode script coverage.
const DESKTOP_FALLBACK_FAMILIES: [&str; 9] = [
    PERSIAN_UI_FONT_FAMILY,
    "Segoe UI",
    "Segoe UI Emoji",
    "Segoe UI Historic",
    "Sans Serif Collection",
    "Segoe UI Symbol",
    "Ebrima",
    "Nirmala UI",
    "Cambria Math",
];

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

/// Exposes embedded TrueType font slices bundled from `rust-app/assets/fonts/`.
#[must_use]
pub const fn bundled_font_faces() -> [&'static [u8]; 6] {
    BUNDLED_FONT_BYTES
}

/// Registers bundled `Open Sans` and `Vazirmatn UI NL` TTF faces once per GPUI [`App`].
pub fn register_bundled_fonts(cx: &App) {
    let registered = cx.text_system().all_font_names();
    let has_primary = registered.iter().any(|name| name == PRIMARY_UI_FONT_FAMILY);
    let has_persian = registered.iter().any(|name| name == PERSIAN_UI_FONT_FAMILY);
    if has_primary && has_persian {
        return;
    }

    let fonts = BUNDLED_FONT_BYTES
        .iter()
        .map(|&bytes| Cow::Borrowed(bytes))
        .collect();
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        warn!(error = %err, "failed to register bundled Telegram Desktop UI fonts");
    }
}

/// Returns the cached [`FontFallbacks`] list for Persian/Arabic, Color Emoji, and Rare Unicode fallback.
#[must_use]
pub fn luxury_font_fallbacks() -> FontFallbacks {
    CACHED_FALLBACKS
        .get_or_init(|| {
            FontFallbacks::from_fonts(
                DESKTOP_FALLBACK_FAMILIES
                    .iter()
                    .map(|&name| String::from(name))
                    .collect(),
            )
        })
        .clone()
}

/// Primary UI [`Font`] (`Open Sans`) configured with Rare Unicode, Persian, and Emoji fallbacks.
#[must_use]
pub fn luxury_ui_font() -> Font {
    font_with_fallbacks(PRIMARY_UI_FONT_FAMILY)
}

/// Monospace code [`Font`] resolving `family` (or `Cascadia Mono` when blank) with
/// `Consolas`, `Open Sans`, and [`luxury_font_fallbacks`].
#[must_use]
pub fn luxury_mono_font(family: &str) -> Font {
    let trimmed = family.trim();
    let resolved = if trimmed.is_empty() {
        "Cascadia Mono"
    } else {
        trimmed
    };
    let mut chain = Vec::with_capacity(DESKTOP_FALLBACK_FAMILIES.len().saturating_add(2));
    chain.push(String::from("Consolas"));
    chain.push(String::from(PRIMARY_UI_FONT_FAMILY));
    chain.extend(luxury_font_fallbacks().fallback_list().iter().cloned());
    let mut f = font(resolved.to_owned());
    f.fallbacks = Some(FontFallbacks::from_fonts(chain));
    f
}

/// Constructs a [`Font`] for `family` (such as a custom code/peer-ID family)
/// wired to [`luxury_font_fallbacks`].
#[must_use]
pub fn font_with_fallbacks(family: &str) -> Font {
    let trimmed = family.trim();
    let resolved = if trimmed.is_empty() {
        PRIMARY_UI_FONT_FAMILY
    } else {
        trimmed
    };
    let mut f = font(resolved.to_owned());
    f.fallbacks = Some(luxury_font_fallbacks());
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_and_mono_fallbacks_are_valid() {
        let faces = bundled_font_faces();
        assert_eq!(faces.len(), 6);
        for ttf in faces {
            assert!(ttf.starts_with(&[0x00, 0x01, 0x00, 0x00]));
        }

        let default_mono = luxury_mono_font("  ");
        assert_eq!(default_mono.family.as_ref(), "Cascadia Mono");
        let custom_mono = luxury_mono_font("Fira Code");
        assert_eq!(custom_mono.family.as_ref(), "Fira Code");

        let list = custom_mono
            .fallbacks
            .as_ref()
            .expect("mono fallbacks")
            .fallback_list();
        assert_eq!(list.first().map(String::as_str), Some("Consolas"));
        assert_eq!(
            list.get(1).map(String::as_str),
            Some(PRIMARY_UI_FONT_FAMILY)
        );
        assert!(list.iter().any(|f| f == PERSIAN_UI_FONT_FAMILY));
        let emoji_pos = list
            .iter()
            .position(|f| f == "Segoe UI Emoji")
            .expect("emoji");
        let sym_pos = list
            .iter()
            .position(|f| f == "Segoe UI Symbol")
            .expect("symbol");
        assert!(emoji_pos < sym_pos);
    }
}
