//! `MessageDetails` metadata formatter and pure-integer civil calendar formatting.

use core::fmt::Write as _;

use compact_str::CompactString;
use luxurygram_domain::{DcId, FullMsgId};
use luxurygram_l10n::{LangKey, Locale, format_cache_size, translate};

/// Maximum displayed filename length in `MessageDetails` before leading-ellipsis truncation.
pub const MAX_DETAILS_FILENAME_CHARS: usize = 32;

/// Controls whether message timestamps include seconds (`SHOW_MESSAGE_SECONDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant timestamp precision selector"
)]
pub enum TimestampPrecision {
    /// `HH:MM`
    Minutes,
    /// `HH:MM:SS`
    Seconds,
}

/// Optional media metadata attached to a [`MessageDetailsInput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaDetailsInput {
    /// File size in bytes (`u64` safe for >2 GiB files).
    pub size_bytes: Option<u64>,
    /// MIME type string (e.g. `"video/mp4"`).
    pub mime_type: Option<CompactString>,
    /// Original filename before truncation.
    pub file_name: Option<CompactString>,
    /// Pixel dimensions `(width, height)` for photos/videos.
    pub resolution: Option<(u32, u32)>,
    /// Datacenter hosting the file.
    pub dc_id: Option<DcId>,
    /// Sticker or custom emoji pack ID used to derive author ID.
    pub pack_id: Option<u64>,
}

/// Complete input for formatting a `MessageDetails` inspector report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDetailsInput {
    /// Server or local message key.
    pub id: FullMsgId,
    /// Original sent Unix timestamp (seconds).
    pub date_unix: i64,
    /// Edit timestamp when edited.
    pub edit_date_unix: Option<i64>,
    /// Original forwarded message date when forwarded.
    pub forward_date_unix: Option<i64>,
    /// View counter (`channel`/`post`).
    pub views: Option<u64>,
    /// Forward/share counter.
    pub shares: Option<u64>,
    /// Media details if present.
    pub media: Option<MediaDetailsInput>,
    /// UTC offset in seconds for human-readable timestamps.
    pub utc_offset_seconds: i32,
}

/// One labeled field inside a formatted [`MessageDetailsReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDetailsField {
    /// Localized field label.
    pub label: CompactString,
    /// Formatted value for display.
    pub value: CompactString,
    /// Full un-truncated value for clipboard copy (e.g. long filenames).
    pub copy_value: CompactString,
}

/// Structured `MessageDetails` report ready for UI context submenus or inspector cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDetailsReport {
    /// Localized section title.
    pub title: CompactString,
    /// Ordered metadata rows.
    pub fields: Vec<MessageDetailsField>,
    /// Derived sticker/custom-emoji pack owner user ID, if nonzero.
    pub pack_owner_id: Option<i64>,
}

/// Extracts the Telegram sticker/emoji pack creator user ID from a 64-bit `StickerSet.id`.
///
/// Mirrors `getUserIdFromPackId` in `telegram_helpers.cpp`.
pub fn user_id_from_pack_id(pack_id: u64) -> i64 {
    let mut owner_id = pack_id >> 32;
    if ((pack_id >> 16) & 0xff) == 0x3f {
        owner_id |= 0x8000_0000;
    }
    if ((pack_id >> 24) & 0xff) != 0 {
        owner_id = owner_id.saturating_add(0x0001_0000_0000);
    }
    i64::try_from(owner_id).unwrap_or(i64::MAX)
}

fn push_detail_row(
    fields: &mut Vec<MessageDetailsField>,
    locale: Locale,
    key: LangKey,
    value: CompactString,
    copy: Option<CompactString>,
) {
    let copy_value = copy.unwrap_or_else(|| value.clone());
    fields.push(MessageDetailsField {
        label: CompactString::from(translate(locale, key)),
        value,
        copy_value,
    });
}

fn append_media_details(
    fields: &mut Vec<MessageDetailsField>,
    media: &MediaDetailsInput,
    locale: Locale,
) -> Option<i64> {
    if let Some(size) = media.size_bytes {
        push_detail_row(
            fields,
            locale,
            LangKey::MessageDetailsFileSize,
            format_cache_size(locale, size),
            None,
        );
    }
    if let Some(mime) = &media.mime_type {
        push_detail_row(
            fields,
            locale,
            LangKey::MessageDetailsMimeType,
            mime.clone(),
            None,
        );
    }
    if let Some(name) = &media.file_name {
        let display = truncate_filename_head(name, MAX_DETAILS_FILENAME_CHARS);
        push_detail_row(
            fields,
            locale,
            LangKey::MessageDetailsFileName,
            display,
            Some(name.clone()),
        );
    }
    if let Some((w, h)) = media.resolution {
        let mut val = CompactString::with_capacity(16);
        let _ = write!(val, "{w}×{h}");
        push_detail_row(fields, locale, LangKey::MessageDetailsResolution, val, None);
    }
    if let Some(dc) = media.dc_id {
        push_detail_row(
            fields,
            locale,
            LangKey::MessageDetailsDatacenter,
            format_dc_location(dc),
            None,
        );
    }
    media
        .pack_id
        .map(user_id_from_pack_id)
        .filter(|&owner| owner != 0)
}

/// Formats `MessageDetails` fields matching `LuxuryGram`'s desktop context submenu.
pub fn format_message_details(input: &MessageDetailsInput, locale: Locale) -> MessageDetailsReport {
    let mut fields = Vec::new();
    if let Some(views) = input.views
        && views > 0
    {
        push_detail_row(
            &mut fields,
            locale,
            LangKey::MessageDetailsViews,
            CompactString::from(views.to_string()),
            None,
        );
    }
    if let Some(shares) = input.shares
        && shares > 0
    {
        push_detail_row(
            &mut fields,
            locale,
            LangKey::MessageDetailsShares,
            CompactString::from(shares.to_string()),
            None,
        );
    }
    push_detail_row(
        &mut fields,
        locale,
        LangKey::MessageDetailsId,
        CompactString::from(input.id.msg.get().to_string()),
        None,
    );
    push_detail_row(
        &mut fields,
        locale,
        LangKey::MessageDetailsDate,
        format_datetime_with_seconds(input.date_unix, input.utc_offset_seconds),
        None,
    );
    if let Some(edit_ts) = input.edit_date_unix {
        push_detail_row(
            &mut fields,
            locale,
            LangKey::MessageDetailsEditDate,
            format_datetime_with_seconds(edit_ts, input.utc_offset_seconds),
            None,
        );
    }
    if let Some(fwd_ts) = input.forward_date_unix {
        push_detail_row(
            &mut fields,
            locale,
            LangKey::MessageDetailsForwardDate,
            format_datetime_with_seconds(fwd_ts, input.utc_offset_seconds),
            None,
        );
    }

    let pack_owner_id = input
        .media
        .as_ref()
        .and_then(|media| append_media_details(&mut fields, media, locale));

    MessageDetailsReport {
        title: CompactString::from(translate(locale, LangKey::MessageDetailsTitle)),
        fields,
        pack_owner_id,
    }
}

fn truncate_filename_head(name: &str, max_chars: usize) -> CompactString {
    let total = name.chars().count();
    if total <= max_chars || max_chars <= 1 {
        return CompactString::from(name);
    }
    let skip = total - max_chars + 1;
    let start_byte = name.char_indices().nth(skip).map_or(0, |(idx, _)| idx);
    let mut out = CompactString::with_capacity(max_chars + 4);
    out.push('…');
    out.push_str(&name[start_byte..]);
    out
}

fn format_dc_location(dc: DcId) -> CompactString {
    let region = match dc.get() {
        1 | 3 => "Miami, US",
        2 | 4 => "Amsterdam, NL",
        5 => "Singapore, SG",
        203 => "CDN / Media",
        _ => "Unknown",
    };
    let mut out = CompactString::with_capacity(24);
    let _ = write!(out, "DC{} ({region})", dc.get());
    out
}

/// Formats `HH:MM` or `HH:MM:SS` from a Unix timestamp and UTC offset.
pub fn format_clock_time(
    unix_secs: i64,
    utc_offset_seconds: i32,
    precision: TimestampPrecision,
) -> CompactString {
    let local = unix_secs.saturating_add(i64::from(utc_offset_seconds));
    let secs_of_day = local.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let mut out = CompactString::with_capacity(8);
    match precision {
        TimestampPrecision::Minutes => {
            let _ = write!(out, "{hour:02}:{minute:02}");
        }
        TimestampPrecision::Seconds => {
            let _ = write!(out, "{hour:02}:{minute:02}:{second:02}");
        }
    }
    out
}

/// Formats `YYYY-MM-DD` from a Unix timestamp and UTC offset using Howard Hinnant's civil algorithm.
pub fn format_calendar_date(unix_secs: i64, utc_offset_seconds: i32) -> CompactString {
    let (year, month, day) = civil_from_unix(unix_secs, utc_offset_seconds);
    let mut out = CompactString::with_capacity(12);
    let _ = write!(out, "{year:04}-{month:02}-{day:02}");
    out
}

/// Formats `YYYY-MM-DD HH:MM:SS` from a Unix timestamp and UTC offset.
pub fn format_datetime_with_seconds(unix_secs: i64, utc_offset_seconds: i32) -> CompactString {
    let date = format_calendar_date(unix_secs, utc_offset_seconds);
    let time = format_clock_time(unix_secs, utc_offset_seconds, TimestampPrecision::Seconds);
    let mut out = CompactString::with_capacity(20);
    let _ = write!(out, "{date} {time}");
    out
}

fn civil_from_unix(unix_secs: i64, utc_offset_seconds: i32) -> (i64, u32, u32) {
    let local = unix_secs.saturating_add(i64::from(utc_offset_seconds));
    let z = local.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    let month = u32::try_from(m.clamp(1, 12)).unwrap_or(1);
    let day = u32::try_from(d.clamp(1, 31)).unwrap_or(1);
    (year, month, day)
}
