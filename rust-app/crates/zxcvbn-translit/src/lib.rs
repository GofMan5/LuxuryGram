// This file is part of Telegram Desktop,
// the official desktop application for the Telegram messaging service.
//
// For license and copyright information please follow this link:
// https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
//
// Ported from Telegram/SourceFiles/_other/zxcvbn_translit.cpp and
// Telegram/SourceFiles/ui/passcode_strength_translit.cpp. Behavior, including
// malformed UTF-8 rejection and dropped markup words, is kept byte-for-byte.

//! Transliteration of password-dictionary words for the zxcvbn strength
//! estimator. Pure safe logic: zero I/O, zero `unsafe`, and no Qt.

#![forbid(unsafe_code)]

use std::fmt;

/// One decoded UTF-8 code point and the number of bytes it occupied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decoded {
    /// Decoded Unicode scalar value.
    pub point: char,
    /// Number of UTF-8 bytes consumed (`1..=4`).
    pub length: usize,
}

/// Rejects overlong forms, surrogates, out-of-range code points and truncated
/// sequences exactly like the C++ `DecodeUtf8` helper does.
pub fn decode_utf8(text: &[u8], from: usize) -> Option<Decoded> {
    let byte_at = |index: usize| text.get(index).copied().unwrap_or(0);
    let first = byte_at(from);

    if first < 0x80 {
        return Some(Decoded {
            point: char::from(first),
            length: 1,
        });
    }

    let (length, minimum, mut point) = match first {
        0xC2..=0xDF => (2usize, 0x80u32, u32::from(first & 0x1F)),
        0xE0..=0xEF => (3usize, 0x800u32, u32::from(first & 0x0F)),
        0xF0..=0xF4 => (4usize, 0x10_000u32, u32::from(first & 0x07)),
        _ => return None,
    };

    for offset in 1..length {
        let next = byte_at(from + offset);
        if !(0x80..=0xBF).contains(&next) {
            return None;
        }
        point = (point << 6) | u32::from(next & 0x3F);
    }

    let surrogate = (0xD800..=0xDFFF).contains(&point);
    if point < minimum || surrogate || point > 0x0010_FFFF {
        return None;
    }

    char::from_u32(point).map(|point| Decoded { point, length })
}

/// Cyrillic case folding: `U+0400`–`U+040F`, `U+0410`–`U+042F`, and `U+0490`.
pub fn lowercase_cyrillic(point: char) -> char {
    let value = u32::from(point);
    if (0x0400..=0x040F).contains(&value) {
        char::from_u32(value + 0x50).unwrap_or(point)
    } else if (0x0410..=0x042F).contains(&value) {
        char::from_u32(value + 0x20).unwrap_or(point)
    } else if value == 0x0490 {
        '\u{0491}'
    } else {
        point
    }
}

const BASIC_LOWER_LEN: u32 = 48;
const BASIC_LOWER: [&str; 48] = [
    "a", "b", "v", "g", "d", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s", "t",
    "u", "f", "kh", "ts", "ch", "sh", "sch", "", "y", "", "e", "yu", "ya", "e", "yo", "dj", "g",
    "ye", "dz", "i", "yi", "j", "lj", "nj", "c", "k", "i", "w", "dz",
];

const _: () = assert!(
    BASIC_LOWER.len() == 48,
    "BASIC_LOWER length constant must stay synchronized with table",
);

/// Empty string means a letter that transliterates to nothing; `None` means
/// the code point is not a mapped Cyrillic letter.
pub fn transliterate_cyrillic(lowercase: char) -> Option<&'static str> {
    const FIRST: u32 = 0x0430;
    let value = u32::from(lowercase);
    if (FIRST..FIRST + BASIC_LOWER_LEN).contains(&value) {
        usize::try_from(value - FIRST)
            .ok()
            .and_then(|index| BASIC_LOWER.get(index).copied())
    } else if value == 0x0491 {
        Some("g")
    } else {
        None
    }
}

/// Returns the mapped word, or `None` if it is not fully mappable or maps to
/// fewer than two characters (the C++ `kMinimumMappedLength`).
pub fn map_word(word: &[u8]) -> Option<String> {
    let mut mapped = String::new();
    let mut from = 0;
    while from < word.len() {
        let decoded = decode_utf8(word, from)?;
        from += decoded.length;
        if decoded.point.is_ascii() {
            mapped.push(decoded.point);
            continue;
        }
        let latin = transliterate_cyrillic(lowercase_cyrillic(decoded.point))?;
        mapped.push_str(latin);
    }
    (mapped.len() >= 2).then_some(mapped)
}

/// Returns `true` when `word` matches one of the RTF/markup artifacts filtered
/// out by the reference dictionary preprocessor.
pub fn is_dropped_markup(word: &str) -> bool {
    matches!(word, "chffffff" | "fntahoma" | "b1" | "i0")
}

/// Errors produced when transforming a zxcvbn password dictionary.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformError {
    /// Every input line was empty, unmappable, shorter than 2 characters, or dropped markup.
    NoWordsMapped,
}

impl fmt::Display for TransformError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWordsMapped => formatter.write_str("no words mapped"),
        }
    }
}

impl std::error::Error for TransformError {}

/// Mirrors the original file format: one word per line, first whitespace-
/// delimited token only, CRLF accepted, mapped words emitted one per line.
///
/// # Errors
/// Returns [`TransformError::NoWordsMapped`] if no line yields a valid mapped
/// word of length at least 2 (excluding dropped markup tokens).
pub fn transform(input: &[u8]) -> Result<Vec<u8>, TransformError> {
    let mut output = Vec::new();
    let mut written = 0usize;

    for line in input.split(|&byte| byte == b'\n') {
        if line.is_empty() && output.is_empty() && written == 0 && input.ends_with(b"\n") {
            // The final empty segment after a trailing newline is not a line.
            continue;
        }
        let mut word = line;
        if word.last() == Some(&b'\r') {
            word = &word[..word.len() - 1];
        }
        if let Some(end) = word.iter().position(|&byte| byte == b' ' || byte == b'\t') {
            word = &word[..end];
        }
        if let Some(mapped) = map_word(word)
            && !is_dropped_markup(&mapped)
        {
            output.extend_from_slice(mapped.as_bytes());
            output.push(b'\n');
            written += 1;
        }
    }

    if written == 0 {
        Err(TransformError::NoWordsMapped)
    } else {
        Ok(output)
    }
}

/// Same result as [`transform`], but reuses one scratch buffer for mapped words
/// and works on bytes throughout. Short ASCII words need no heap allocation,
/// which matters for million-word dictionaries.
///
/// # Errors
/// Returns [`TransformError::NoWordsMapped`] if no line yields a valid mapped
/// word of length at least 2 (excluding dropped markup tokens).
pub fn transform_optimized(input: &[u8]) -> Result<Vec<u8>, TransformError> {
    let mut output = Vec::with_capacity(input.len());
    let mut mapped = Vec::with_capacity(64);
    let mut pos = 0usize;
    let mut written = 0usize;

    while pos < input.len() {
        let line_end = input[pos..]
            .iter()
            .position(|&byte| byte == b'\n')
            .map_or(input.len(), |offset| pos + offset);
        let next = if line_end == input.len() {
            input.len()
        } else {
            line_end + 1
        };
        let mut word = &input[pos..line_end];
        pos = next;

        if word.last() == Some(&b'\r') {
            word = &word[..word.len() - 1];
        }
        if let Some(end) = word.iter().position(|&byte| byte == b' ' || byte == b'\t') {
            word = &word[..end];
        }
        if word.is_empty() {
            continue;
        }

        mapped.clear();
        let mut from = 0usize;
        let mut mappable = true;
        while from < word.len() {
            let Some(decoded) = decode_utf8(word, from) else {
                mappable = false;
                break;
            };
            from += decoded.length;
            if decoded.point.is_ascii()
                && let Ok(ascii) = u8::try_from(u32::from(decoded.point))
            {
                mapped.push(ascii);
                continue;
            }
            let Some(latin) = transliterate_cyrillic(lowercase_cyrillic(decoded.point)) else {
                mappable = false;
                break;
            };
            mapped.extend_from_slice(latin.as_bytes());
        }

        if mappable
            && mapped.len() >= 2
            && !matches!(mapped.as_slice(), b"chffffff" | b"fntahoma" | b"b1" | b"i0")
        {
            output.extend_from_slice(&mapped);
            output.push(b'\n');
            written += 1;
        }
    }

    if written == 0 {
        Err(TransformError::NoWordsMapped)
    } else {
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::{any, prop, proptest};

    use super::{
        TransformError, decode_utf8, is_dropped_markup, map_word, transform, transform_optimized,
    };

    #[test]
    fn maps_basic_cyrillic() {
        assert_eq!(
            map_word("Привет".as_bytes()).as_deref(),
            Some("privet"),
            "Привет must transliterate to privet"
        );
        assert_eq!(
            map_word("МИР".as_bytes()).as_deref(),
            Some("mir"),
            "МИР must transliterate to mir"
        );
        assert_eq!(
            map_word("Щука".as_bytes()).as_deref(),
            Some("schuka"),
            "Щука must transliterate to schuka"
        );
    }

    #[test]
    fn maps_ghe_with_descender_and_empty_letters() {
        assert_eq!(
            map_word("Ёлка".as_bytes()).as_deref(),
            Some("yolka"),
            "Ё (U+0401) must map via +0x50 to yo"
        );
        assert_eq!(
            map_word("Ґа".as_bytes()).as_deref(),
            Some("ga"),
            "Ґ (U+0490) must map via U+0491 to g"
        );
        assert_eq!(
            map_word("Ъя".as_bytes()).as_deref(),
            Some("ya"),
            "Ъ drops to empty string while keeping я"
        );
    }

    #[test]
    fn rejects_short_and_unmapped_words() {
        assert_eq!(map_word(b"a"), None, "single ASCII letter is too short");
        assert_eq!(
            map_word("а".as_bytes()),
            None,
            "single Cyrillic letter mapping to 1 char is too short"
        );
        assert_eq!(
            map_word("я".as_bytes()).as_deref(),
            Some("ya"),
            "single Cyrillic letter mapping to 2 ASCII chars is kept"
        );
        assert_eq!(
            map_word("日本語".as_bytes()),
            None,
            "non-Cyrillic multi-byte script must be rejected"
        );
        assert_eq!(
            map_word(&[0xC0, 0x80]),
            None,
            "overlong UTF-8 must be rejected"
        );
        assert_eq!(
            map_word(&[0xE2, 0x82]),
            None,
            "truncated UTF-8 must be rejected"
        );
    }

    #[test]
    fn drops_markup_words() {
        assert!(
            is_dropped_markup("chffffff"),
            "chffffff markup must be dropped"
        );
        assert!(is_dropped_markup("b1"), "b1 markup must be dropped");
        assert!(is_dropped_markup("i0"), "i0 markup must be dropped");
        assert!(
            is_dropped_markup("fntahoma"),
            "fntahoma markup must be dropped"
        );
        assert!(
            !is_dropped_markup("privet"),
            "regular word must not be dropped"
        );
    }

    #[test]
    fn transforms_lines_with_crlf_and_tabs() {
        let input = "ПРИВЕТ\r\nМир\tignored\n  \n\r\n".as_bytes();
        assert_eq!(
            transform(input).unwrap(),
            b"privet\nmir\n",
            "transform must strip CR and trailing tab columns"
        );
        assert_eq!(
            transform_optimized(input).unwrap(),
            b"privet\nmir\n",
            "transform_optimized must strip CR and trailing tab columns"
        );
    }

    #[test]
    fn non_cyrillic_prefix_then_valid_line_matches_oracle() {
        let input = "日本語\nПривет\n".as_bytes();
        assert_eq!(
            transform(input).unwrap(),
            b"privet\n",
            "invalid line must be skipped while subsequent Cyrillic line maps"
        );
        assert_eq!(
            transform_optimized(input).unwrap(),
            b"privet\n",
            "optimized transform must match reference on mixed valid/invalid lines"
        );
    }

    #[test]
    fn uppercase_mixed_matches_oracle() {
        let input = "ПаРоЛь123\r\nЩЁЛК\n".as_bytes();
        assert_eq!(
            transform(input).unwrap(),
            b"parol123\nschyolk\n",
            "mixed Cyrillic/ASCII case folding must preserve digits"
        );
        assert_eq!(
            transform(input),
            transform_optimized(input),
            "optimized transform must match on mixed case"
        );
    }

    #[test]
    fn optimized_matches_transform() {
        let cases: [&[u8]; 9] = [
            b"",
            b"a\n",
            b"hello\nworld\n",
            "Привет\r\nМир\tignored\n  \n\r\n".as_bytes(),
            "Ёлка Ґа\n日本語\n".as_bytes(),
            b"\xC0\x80\n",
            b"chffffff\nfntahoma\nb1\ni0\n",
            b"one two three\n\nfour",
            b"the                124933855\r\nof                 59700086\n",
        ];
        for case in cases {
            assert_eq!(
                transform(case),
                transform_optimized(case),
                "transform_optimized diverged from transform for case {case:?}"
            );
        }
    }

    #[test]
    fn errors_when_nothing_was_mapped() {
        assert_eq!(
            transform(b"chffffff\nb1\nx\n"),
            Err(TransformError::NoWordsMapped),
            "only markup and short words must yield NoWordsMapped"
        );
        assert_eq!(
            transform(b""),
            Err(TransformError::NoWordsMapped),
            "empty input must yield NoWordsMapped"
        );
        assert_eq!(
            transform_optimized(b""),
            Err(TransformError::NoWordsMapped),
            "optimized empty input must yield NoWordsMapped"
        );
    }

    proptest! {
        #[test]
        fn prop_optimized_matches_transform_arbitrary_bytes(
            bytes in prop::collection::vec(any::<u8>(), 0..512),
        ) {
            assert_eq!(
                transform(&bytes),
                transform_optimized(&bytes),
                "transform_optimized must match transform on arbitrary byte slices"
            );
        }

        #[test]
        fn prop_optimized_matches_transform_cyrillic_and_ascii(
            text in "[\u{0400}-\u{045F}\u{0490}\u{0491}a-zA-Z0-9 \t\r\n]{0,160}",
        ) {
            let bytes = text.as_bytes();
            assert_eq!(
                transform(bytes),
                transform_optimized(bytes),
                "transform_optimized must match transform on Cyrillic/ASCII lines"
            );
        }

        #[test]
        fn prop_decode_utf8_accepts_every_valid_char(ch in any::<char>()) {
            let mut buf = [0u8; 4];
            let encoded = ch.encode_utf8(&mut buf);
            let decoded = decode_utf8(encoded.as_bytes(), 0);
            assert_eq!(
                decoded,
                Some(super::Decoded {
                    point: ch,
                    length: ch.len_utf8(),
                }),
                "decode_utf8 must round-trip valid UTF-8 chars"
            );
        }

        #[test]
        fn prop_map_word_outputs_ascii_at_least_two_bytes(
            word in prop::collection::vec(any::<u8>(), 0..64),
        ) {
            if let Some(mapped) = map_word(&word) {
                assert!(
                    mapped.len() >= 2,
                    "mapped word must have at least 2 bytes"
                );
                assert!(
                    mapped.is_ascii(),
                    "mapped word must be pure ASCII"
                );
            }
        }
    }
}
