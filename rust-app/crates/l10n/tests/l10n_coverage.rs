//! Integration tests verifying 100% EN+RU coverage, plural rules, branding
//! sanitation, and typed formatting helpers in `luxurygram-l10n`.

use std::collections::HashSet;
use std::str::FromStr;

use luxurygram_l10n::{
    L10nError, LangKey, Locale, PluralCategory, classify_plural, contains_legacy_brand,
    format_cache_size, format_compact_counter, format_deleted_count, format_excluded_count,
    format_filtered_count, format_flood_wait, format_forward_progress,
    format_forward_skipped_count, format_funstat_balance, format_named, format_peer_id,
    format_selected_count, format_unread_count, format_watcher_earlier_count,
    format_watcher_media_save_failed, format_watcher_message_id, format_websocket_direct_status,
    lookup, sanitize_branding, translate,
};

#[test]
fn all_keys_have_complete_clean_en_and_ru_translations() {
    assert_eq!(
        LangKey::ALL.len(),
        LangKey::COUNT,
        "LangKey::ALL length must match LangKey::COUNT"
    );

    let mut seen_variants = HashSet::new();
    let mut seen_wire_keys = HashSet::new();

    for &key in LangKey::ALL {
        assert!(
            seen_variants.insert(key),
            "duplicate LangKey variant found in LangKey::ALL: {key:?}"
        );

        let wire = key.wire_key();
        assert!(!wire.is_empty(), "empty wire key for {key:?}");
        assert!(
            seen_wire_keys.insert(wire),
            "duplicate wire key `{wire}` for {key:?}"
        );

        for locale in Locale::ALL {
            let text = translate(locale, key);
            assert!(
                !text.trim().is_empty(),
                "blank translation for {key:?} ({wire}) in locale {locale}"
            );
            assert!(
                !contains_legacy_brand(text),
                "legacy AyuGram brand leaked in {key:?} ({locale}): {text}"
            );
            assert_eq!(
                lookup(locale, key),
                text,
                "lookup and translate must agree for {key:?} ({locale})"
            );
        }
    }
}

#[test]
fn flagship_signature_strings_match_product_identity() {
    assert_eq!(
        translate(Locale::En, LangKey::GhostModeToggle),
        "Ghost Mode",
        "EN Ghost Mode toggle mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::GhostModeToggle),
        "Гост-режим",
        "RU Ghost Mode toggle mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::SaveDeletedMessages),
        "Save Deleted Messages",
        "EN Save Deleted Messages mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::SaveDeletedMessages),
        "Сохранять удалённые",
        "RU Save Deleted Messages mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::WatcherTitle),
        "Watcher",
        "EN Watcher title mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::WatcherTitle),
        "Наблюдатель",
        "RU Watcher title mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::ShadowBanTitle),
        "Shadow Ban",
        "EN Shadow Ban title mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::ShadowBanTitle),
        "Теневой бан",
        "RU Shadow Ban title mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::NetworkSpeedBoost),
        "Faster downloads and uploads",
        "EN Network Speed Boost mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::NetworkSpeedBoost),
        "Ускоренная загрузка и отправка",
        "RU Network Speed Boost mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::AccountTurnOff),
        "Turn off account",
        "EN Account Turn Off mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::AccountTurnOff),
        "Отключить аккаунт",
        "RU Account Turn Off mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::StripLinkTracking),
        "Strip Tracking from Links",
        "EN Strip Link Tracking mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::StripLinkTracking),
        "Убирать трекинг из ссылок",
        "RU Strip Link Tracking mismatch"
    );
    assert_eq!(
        translate(Locale::En, LangKey::ClearCache),
        "Clear Cache",
        "EN Clear Cache mismatch"
    );
    assert_eq!(
        translate(Locale::Ru, LangKey::ClearCache),
        "Очистить кэш",
        "RU Clear Cache mismatch"
    );
}

#[test]
fn plural_classification_boundaries_en_and_ru() {
    let cases = [
        (0_u64, PluralCategory::Other, PluralCategory::Many),
        (1, PluralCategory::One, PluralCategory::One),
        (2, PluralCategory::Other, PluralCategory::Few),
        (4, PluralCategory::Other, PluralCategory::Few),
        (5, PluralCategory::Other, PluralCategory::Many),
        (11, PluralCategory::Other, PluralCategory::Many),
        (14, PluralCategory::Other, PluralCategory::Many),
        (21, PluralCategory::Other, PluralCategory::One),
        (22, PluralCategory::Other, PluralCategory::Few),
        (25, PluralCategory::Other, PluralCategory::Many),
        (101, PluralCategory::Other, PluralCategory::One),
    ];

    for (count, expected_en, expected_ru) in cases {
        assert_eq!(
            classify_plural(Locale::En, count),
            expected_en,
            "EN plural category mismatch for count {count}"
        );
        assert_eq!(
            classify_plural(Locale::Ru, count),
            expected_ru,
            "RU plural category mismatch for count {count}"
        );
    }
}

#[test]
fn pluralized_domain_formatters_render_boundaries() {
    assert_eq!(
        format_unread_count(Locale::En, 1),
        "1 Unread Message",
        "EN singular unread count mismatch"
    );
    assert_eq!(
        format_unread_count(Locale::En, 5),
        "5 Unread Messages",
        "EN plural unread count mismatch"
    );
    assert_eq!(
        format_unread_count(Locale::Ru, 1),
        "1 непрочитанное сообщение",
        "RU One unread count mismatch"
    );
    assert_eq!(
        format_unread_count(Locale::Ru, 2),
        "2 непрочитанных сообщения",
        "RU Few unread count mismatch"
    );
    assert_eq!(
        format_unread_count(Locale::Ru, 11),
        "11 непрочитанных сообщений",
        "RU Many (11) unread count mismatch"
    );
    assert_eq!(
        format_unread_count(Locale::Ru, 21),
        "21 непрочитанное сообщение",
        "RU One (21) unread count mismatch"
    );

    assert_eq!(
        format_deleted_count(Locale::En, 1),
        "1 deleted message",
        "EN singular deleted count mismatch"
    );
    assert_eq!(
        format_deleted_count(Locale::Ru, 4),
        "4 удалённых сообщения",
        "RU Few deleted count mismatch"
    );
    assert_eq!(
        format_deleted_count(Locale::Ru, 14),
        "14 удалённых сообщений",
        "RU Many deleted count mismatch"
    );

    assert_eq!(
        format_filtered_count(Locale::Ru, 101),
        "101 фильтр",
        "RU One (101) filter count mismatch"
    );
    assert_eq!(
        format_filtered_count(Locale::Ru, 22),
        "22 фильтра",
        "RU Few (22) filter count mismatch"
    );
    assert_eq!(
        format_filtered_count(Locale::Ru, 25),
        "25 фильтров",
        "RU Many (25) filter count mismatch"
    );

    assert_eq!(
        format_excluded_count(Locale::Ru, 2),
        "2 исключения",
        "RU Few excluded count mismatch"
    );
    assert_eq!(
        format_selected_count(Locale::Ru, 5),
        "5 сообщений",
        "RU Many selected count mismatch"
    );
    assert_eq!(
        format_watcher_earlier_count(Locale::Ru, 21),
        "+21 запись раньше",
        "RU One earlier count mismatch"
    );
    assert_eq!(
        format_watcher_media_save_failed(Locale::En, 2),
        "Couldn't save 2 media files from a watched chat",
        "EN media save failed mismatch"
    );
    assert_eq!(
        format_watcher_media_save_failed(Locale::Ru, 4),
        "Не удалось сохранить 4 медиафайла из отслеживаемого чата",
        "RU media save failed mismatch"
    );
}

#[test]
fn flood_wait_and_cache_size_formatters() {
    assert_eq!(
        format_flood_wait(Locale::En, 0),
        "Too many tries. Please try again shortly.",
        "EN 0s flood wait mismatch"
    );
    assert_eq!(
        format_flood_wait(Locale::En, 1),
        "Too many tries. Try again in 1 second.",
        "EN 1s flood wait mismatch"
    );
    assert_eq!(
        format_flood_wait(Locale::Ru, 21),
        "Слишком много попыток. Повторите через 21 секунду.",
        "RU 21s flood wait mismatch"
    );
    assert_eq!(
        format_flood_wait(Locale::Ru, 125),
        "Слишком много попыток. Повторите через 2 минуты 5 секунд.",
        "RU 2m 5s flood wait mismatch"
    );
    assert_eq!(
        format_flood_wait(Locale::En, 3660),
        "Too many tries. Try again in 1 hour 1 minute.",
        "EN 1h 1m flood wait mismatch"
    );

    assert_eq!(
        format_cache_size(Locale::En, 0),
        "0 B",
        "EN 0 bytes formatting mismatch"
    );
    assert_eq!(
        format_cache_size(Locale::Ru, 512),
        "512 Б",
        "RU bytes formatting mismatch"
    );
    assert_eq!(
        format_cache_size(Locale::En, 1024),
        "1 KB",
        "EN exact KiB formatting mismatch"
    );
    assert_eq!(
        format_cache_size(Locale::En, 1536),
        "1.5 KB",
        "EN fractional KiB formatting mismatch"
    );
    assert_eq!(
        format_cache_size(Locale::Ru, 65 * 1024 * 1024),
        "65 МБ",
        "RU MiB formatting mismatch"
    );
    assert_eq!(
        format_cache_size(Locale::En, 2 * 1024 * 1024 * 1024 + 512 * 1024 * 1024),
        "2.5 GB",
        "EN fractional GiB formatting mismatch"
    );
}

#[test]
fn miscellaneous_formatters_and_checked_templates() {
    assert_eq!(
        format_compact_counter(999),
        "999",
        "compact counter < 1000 mismatch"
    );
    assert_eq!(
        format_compact_counter(1250),
        "1.2K",
        "compact counter 1250 mismatch"
    );
    assert_eq!(
        format_forward_progress(Locale::Ru, 3, 10),
        "отправлено 3 из 10",
        "RU forward progress mismatch"
    );
    assert_eq!(
        format_forward_skipped_count(Locale::En, 2),
        "skipped 2",
        "EN forward skipped mismatch"
    );
    assert_eq!(
        format_funstat_balance(Locale::Ru, "42.5"),
        "Баланс: 42.5 кр.",
        "RU funstat balance mismatch"
    );
    assert_eq!(
        format_websocket_direct_status(Locale::En, "TCP"),
        "Status: connected directly (TCP).",
        "EN websocket direct status mismatch"
    );
    assert_eq!(
        format_watcher_message_id(Locale::Ru, 404),
        "Сообщение №404",
        "RU watcher message id mismatch"
    );
    assert_eq!(format_peer_id(123_456), "ID: 123456", "peer id mismatch");

    let rendered = format_named(
        "luxury_WatchGiftSent",
        "{user} -> {cost}",
        &[("user", "Alice"), ("cost", "150")],
    )
    .expect("all placeholders are supplied");
    assert_eq!(
        rendered, "Alice -> 150",
        "named placeholder substitution mismatch"
    );

    let missing = format_named(
        "luxury_WatchGiftSent",
        "{user} -> {cost}",
        &[("user", "Alice")],
    );
    assert!(
        matches!(
            missing,
            Err(L10nError::MissingPlaceholder {
                key: "luxury_WatchGiftSent",
                ..
            })
        ),
        "expected MissingPlaceholder error"
    );

    let unclosed = format_named("broken", "{unclosed", &[]);
    assert_eq!(
        unclosed,
        Err(L10nError::UnclosedPlaceholder { key: "broken" }),
        "expected UnclosedPlaceholder error"
    );
}

#[test]
fn branding_sanitizer_and_locale_parsing() {
    assert!(
        !contains_legacy_brand("Welcome to LuxuryGram"),
        "clean text should not trip brand detector"
    );
    assert!(
        contains_legacy_brand("Настройки AyuGram"),
        "mixed-case legacy brand must be detected"
    );

    assert_eq!(
        sanitize_branding("Откройте меню AyuGram и настройте AYUGRAM (ayugram)"),
        "Откройте меню LuxuryGram и настройте LUXURYGRAM (luxurygram)",
        "UTF-8 + mixed-case brand replacement failed"
    );
    assert_eq!(
        sanitize_branding("LuxuryGram Desktop"),
        "LuxuryGram Desktop",
        "clean text should remain untouched"
    );

    assert_eq!(
        Locale::from_str("en-US").expect("en-US parses cleanly"),
        Locale::En,
        "en-US must resolve to En"
    );
    assert_eq!(
        Locale::from_str("  ru_RU ").expect("ru_RU parses cleanly"),
        Locale::Ru,
        "ru_RU must resolve to Ru"
    );
    assert_eq!(
        Locale::from_code_or_default("de"),
        Locale::En,
        "unsupported code should fall back to En"
    );
    assert!(
        matches!(
            Locale::parse_strict("fr"),
            Err(L10nError::UnsupportedLocale { .. })
        ),
        "unsupported code must fail strict parse"
    );

    let encoded_locale = serde_json::to_string(&Locale::Ru).expect("serialize Locale::Ru");
    assert_eq!(
        encoded_locale, "\"ru\"",
        "Locale::Ru JSON encoding mismatch"
    );
    let decoded_locale: Locale = serde_json::from_str(&encoded_locale).expect("decode Locale::Ru");
    assert_eq!(decoded_locale, Locale::Ru, "Locale JSON roundtrip mismatch");

    let encoded_cat =
        serde_json::to_string(&PluralCategory::Few).expect("serialize PluralCategory");
    assert_eq!(
        encoded_cat, "\"few\"",
        "PluralCategory JSON encoding mismatch"
    );
}
