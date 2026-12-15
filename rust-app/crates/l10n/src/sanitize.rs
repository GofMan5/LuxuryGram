//! User-facing `LuxuryGram` brand sanitation helpers.

use compact_str::CompactString;

const LEGACY_BRAND_LEN: usize = 7;

/// Returns `true` when `text` contains a legacy `AyuGram` brand token (ASCII case-insensitive).
pub fn contains_legacy_brand(text: &str) -> bool {
    text.as_bytes()
        .windows(LEGACY_BRAND_LEN)
        .any(|window| window.eq_ignore_ascii_case(b"ayugram"))
}

/// Replaces legacy `AyuGram` tokens in user-facing copy with `LuxuryGram` casing-matched equivalents.
///
/// Mirrors the runtime normalization contract in `luxury_lang.cpp` while also
/// normalizing uppercase (`AYUGRAM` -> `LUXURYGRAM`) and lowercase (`ayugram` -> `luxurygram`).
pub fn sanitize_branding(text: &str) -> CompactString {
    if !contains_legacy_brand(text) {
        return CompactString::from(text);
    }

    let bytes = text.as_bytes();
    let mut out = CompactString::with_capacity(text.len().saturating_add(12));
    let mut cursor = 0_usize;

    while cursor < bytes.len() {
        let remaining = bytes.get(cursor..).unwrap_or_default();
        if let Some(rel) = find_legacy_brand_offset(remaining) {
            let match_start = cursor + rel;
            let match_end = match_start + LEGACY_BRAND_LEN;
            if let Some(prefix) = text.get(cursor..match_start) {
                out.push_str(prefix);
            }
            let matched = bytes.get(match_start..match_end).unwrap_or_default();
            out.push_str(replacement_for(matched));
            cursor = match_end;
        } else {
            if let Some(tail) = text.get(cursor..) {
                out.push_str(tail);
            }
            break;
        }
    }

    out
}

fn find_legacy_brand_offset(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(LEGACY_BRAND_LEN)
        .position(|window| window.eq_ignore_ascii_case(b"ayugram"))
}

fn replacement_for(matched: &[u8]) -> &'static str {
    if matched.eq_ignore_ascii_case(b"ayugram") {
        if matches!(matched, b"AYUGRAM") {
            "LUXURYGRAM"
        } else if matches!(matched, b"ayugram") {
            "luxurygram"
        } else {
            "LuxuryGram"
        }
    } else {
        "LuxuryGram"
    }
}
