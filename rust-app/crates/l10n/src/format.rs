//! Parameterized localization formatters with pluralization and checked templates.

use core::fmt::Write as _;

use compact_str::{CompactString, ToCompactString};

use crate::error::L10nError;
use crate::locale::Locale;
use crate::plural::{PluralForms, classify_plural};

const KIB: u64 = 1024;
const MIB: u64 = KIB * 1024;
const GIB: u64 = MIB * 1024;
const TIB: u64 = GIB * 1024;

/// Formats a pluralized message template by replacing `{count}` with `count`.
pub fn format_plural(locale: Locale, count: u64, forms: PluralForms) -> CompactString {
    let category = classify_plural(locale, count);
    let template = forms.select(category);
    replace_single_placeholder(template, "{count}", &count.to_compact_string())
}

/// Formats `{count} Unread Message(s)` in English or Russian.
pub fn format_unread_count(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} Unread Message", "{count} Unread Messages"),
        Locale::Ru => PluralForms::russian(
            "{count} непрочитанное сообщение",
            "{count} непрочитанных сообщения",
            "{count} непрочитанных сообщений",
            "{count} непрочитанных сообщений",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats a compact unread counter pill (`"99"`, `"1.2K"`, `"5"`).
pub fn format_compact_counter(count: u64) -> CompactString {
    if count < 1000 {
        return count.to_compact_string();
    }
    let whole = count / 1000;
    let tenths = (count % 1000) / 100;
    let mut out = CompactString::with_capacity(8);
    if tenths == 0 || whole >= 100 {
        let _ = write!(out, "{whole}K");
    } else {
        let _ = write!(out, "{whole}.{tenths}K");
    }
    out
}

/// Formats preserved anti-recall deleted message counts.
pub fn format_deleted_count(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} deleted message", "{count} deleted messages"),
        Locale::Ru => PluralForms::russian(
            "{count} удалённое сообщение",
            "{count} удалённых сообщения",
            "{count} удалённых сообщений",
            "{count} удалённых сообщений",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats matched/configured regex filter counts (`luxury_RegexFiltersAmount`).
pub fn format_filtered_count(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} filter", "{count} filters"),
        Locale::Ru => PluralForms::russian(
            "{count} фильтр",
            "{count} фильтра",
            "{count} фильтров",
            "{count} фильтра",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats excluded filter counts (`luxury_RegexFiltersExcludedAmount`).
pub fn format_excluded_count(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} excluded", "{count} excluded"),
        Locale::Ru => PluralForms::russian(
            "{count} исключение",
            "{count} исключения",
            "{count} исключений",
            "{count} исключения",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats selected message counts (`luxury_CompactSelectionCount`).
pub fn format_selected_count(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} message", "{count} messages"),
        Locale::Ru => PluralForms::russian(
            "{count} сообщение",
            "{count} сообщения",
            "{count} сообщений",
            "{count} сообщения",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats Watcher collapsed earlier records pill (`luxury_OnlineHistoryEarlier`).
pub fn format_watcher_earlier_count(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("+{count} earlier", "+{count} earlier"),
        Locale::Ru => PluralForms::russian(
            "+{count} запись раньше",
            "+{count} записи раньше",
            "+{count} записей раньше",
            "+{count} записей раньше",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats Watched Media save error banner (`luxury_WatcherMediaSaveFailed`).
pub fn format_watcher_media_save_failed(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english(
            "Couldn't save {count} media file from a watched chat",
            "Couldn't save {count} media files from a watched chat",
        ),
        Locale::Ru => PluralForms::russian(
            "Не удалось сохранить {count} медиафайл из отслеживаемого чата",
            "Не удалось сохранить {count} медиафайла из отслеживаемого чата",
            "Не удалось сохранить {count} медиафайлов из отслеживаемого чата",
            "Не удалось сохранить {count} медиафайла из отслеживаемого чата",
        ),
    };
    format_plural(locale, count, forms)
}

/// Formats custom forwarding progress (`sent X of Y` / `отправлено X из Y`).
pub fn format_forward_progress(locale: Locale, sent: u64, total: u64) -> CompactString {
    let mut out = CompactString::with_capacity(32);
    let _ = match locale {
        Locale::En => write!(out, "sent {sent} of {total}"),
        Locale::Ru => write!(out, "отправлено {sent} из {total}"),
    };
    out
}

/// Formats custom forwarding skipped message count (`skipped X` / `пропущено X`).
pub fn format_forward_skipped_count(locale: Locale, count: u64) -> CompactString {
    let mut out = CompactString::with_capacity(24);
    let _ = match locale {
        Locale::En => write!(out, "skipped {count}"),
        Locale::Ru => write!(out, "пропущено {count}"),
    };
    out
}

/// Formats a Telegram `FLOOD_WAIT_X` notice with localized pluralized units.
pub fn format_flood_wait(locale: Locale, seconds: u64) -> CompactString {
    if seconds == 0 {
        return CompactString::from(match locale {
            Locale::En => "Too many tries. Please try again shortly.",
            Locale::Ru => "Слишком много попыток. Попробуйте немного позже.",
        });
    }

    let mut duration = CompactString::with_capacity(24);
    if seconds < 60 {
        duration.push_str(&format_seconds_unit(locale, seconds));
    } else if seconds < 3600 {
        let mins = seconds / 60;
        let rem_secs = seconds % 60;
        duration.push_str(&format_minutes_unit(locale, mins));
        if rem_secs > 0 {
            duration.push(' ');
            duration.push_str(&format_seconds_unit(locale, rem_secs));
        }
    } else {
        let hours = seconds / 3600;
        let rem_mins = (seconds % 3600) / 60;
        duration.push_str(&format_hours_unit(locale, hours));
        if rem_mins > 0 {
            duration.push(' ');
            duration.push_str(&format_minutes_unit(locale, rem_mins));
        }
    }

    let mut out = CompactString::with_capacity(64);
    let _ = match locale {
        Locale::En => write!(out, "Too many tries. Try again in {duration}."),
        Locale::Ru => write!(out, "Слишком много попыток. Повторите через {duration}."),
    };
    out
}

/// Formats byte sizes (`B`/`KB`/`MB`/`GB` or `Б`/`КБ`/`МБ`/`ГБ`) using exact fixed-point math.
pub fn format_cache_size(locale: Locale, bytes: u64) -> CompactString {
    if bytes < KIB {
        let unit = match locale {
            Locale::En => "B",
            Locale::Ru => "Б",
        };
        let mut out = CompactString::with_capacity(12);
        let _ = write!(out, "{bytes} {unit}");
        return out;
    }

    let (unit_divisor, en_unit, ru_unit) = if bytes < MIB {
        (KIB, "KB", "КБ")
    } else if bytes < GIB {
        (MIB, "MB", "МБ")
    } else if bytes < TIB {
        (GIB, "GB", "ГБ")
    } else {
        (TIB, "TB", "ТБ")
    };

    let (whole, tenths) = fixed_point_tenths(bytes, unit_divisor);
    let unit = match locale {
        Locale::En => en_unit,
        Locale::Ru => ru_unit,
    };

    let mut out = CompactString::with_capacity(16);
    if tenths == 0 {
        let _ = write!(out, "{whole} {unit}");
    } else {
        let _ = write!(out, "{whole}.{tenths} {unit}");
    }
    out
}

/// Formats the `FunStat` credit balance badge (`Balance: {amount} cr`).
pub fn format_funstat_balance(locale: Locale, amount: &str) -> CompactString {
    let mut out = CompactString::with_capacity(24);
    let _ = match locale {
        Locale::En => write!(out, "Balance: {amount} cr"),
        Locale::Ru => write!(out, "Баланс: {amount} кр."),
    };
    out
}

/// Formats direct-transport WebSocket status (`Status: connected directly ({transport}).`).
pub fn format_websocket_direct_status(locale: Locale, transport: &str) -> CompactString {
    let mut out = CompactString::with_capacity(48);
    let _ = match locale {
        Locale::En => write!(out, "Status: connected directly ({transport})."),
        Locale::Ru => write!(out, "Состояние: прямое подключение ({transport})."),
    };
    out
}

/// Formats a Watcher message anchor label (`Message #{id}` / `Сообщение №{id}`).
pub fn format_watcher_message_id(locale: Locale, message_id: i64) -> CompactString {
    let mut out = CompactString::with_capacity(24);
    let _ = match locale {
        Locale::En => write!(out, "Message #{message_id}"),
        Locale::Ru => write!(out, "Сообщение №{message_id}"),
    };
    out
}

/// Formats a peer identifier pill (`ID: {id}`).
pub fn format_peer_id(peer_id: i64) -> CompactString {
    let mut out = CompactString::with_capacity(20);
    let _ = write!(out, "ID: {peer_id}");
    out
}

/// Replaces `{name}` placeholders in `template` using explicit `(name, value)` pairs.
///
/// # Errors
///
/// Returns [`L10nError::UnclosedPlaceholder`] if `template` contains an unclosed `{`
/// or [`L10nError::MissingPlaceholder`] if a named placeholder is absent from `args`.
pub fn format_named(
    key: &'static str,
    template: &str,
    args: &[(&str, &str)],
) -> Result<CompactString, L10nError> {
    let mut out = CompactString::with_capacity(template.len());
    let mut rest = template;

    while let Some(open_idx) = rest.find('{') {
        let Some(prefix) = rest.get(..open_idx) else {
            break;
        };
        out.push_str(prefix);

        let after_open = rest.get(open_idx + 1..).unwrap_or_default();
        let Some(close_rel) = after_open.find('}') else {
            return Err(L10nError::UnclosedPlaceholder { key });
        };

        let name = after_open.get(..close_rel).unwrap_or_default();
        let value = args
            .iter()
            .find_map(|(arg_name, arg_val)| (*arg_name == name).then_some(*arg_val))
            .ok_or_else(|| L10nError::MissingPlaceholder {
                key,
                placeholder: CompactString::from(name),
            })?;

        out.push_str(value);
        rest = after_open.get(close_rel + 1..).unwrap_or_default();
    }

    out.push_str(rest);
    Ok(out)
}

fn format_seconds_unit(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} second", "{count} seconds"),
        Locale::Ru => PluralForms::russian(
            "{count} секунду",
            "{count} секунды",
            "{count} секунд",
            "{count} секунд",
        ),
    };
    format_plural(locale, count, forms)
}

fn format_minutes_unit(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} minute", "{count} minutes"),
        Locale::Ru => PluralForms::russian(
            "{count} минуту",
            "{count} минуты",
            "{count} минут",
            "{count} минут",
        ),
    };
    format_plural(locale, count, forms)
}

fn format_hours_unit(locale: Locale, count: u64) -> CompactString {
    let forms = match locale {
        Locale::En => PluralForms::english("{count} hour", "{count} hours"),
        Locale::Ru => PluralForms::russian(
            "{count} час",
            "{count} часа",
            "{count} часов",
            "{count} часов",
        ),
    };
    format_plural(locale, count, forms)
}

fn replace_single_placeholder(template: &str, needle: &str, replacement: &str) -> CompactString {
    let mut out = CompactString::with_capacity(template.len().saturating_add(replacement.len()));
    let mut rest = template;
    while let Some(idx) = rest.find(needle) {
        if let Some(prefix) = rest.get(..idx) {
            out.push_str(prefix);
        }
        out.push_str(replacement);
        rest = rest.get(idx + needle.len()..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

const fn fixed_point_tenths(bytes: u64, unit: u64) -> (u64, u64) {
    let whole = bytes / unit;
    let rem = bytes % unit;
    let rounded_tenths = (rem * 10 + (unit / 2)) / unit;
    if rounded_tenths >= 10 {
        (whole + 1, 0)
    } else {
        (whole, rounded_tenths)
    }
}
