//! Pure zero-I/O kernels: `SoA` message timeline, grouping, rekey anchor folding, UTF-8 cuts,
//! link tracking stripping, and external URL scheme safety checks.

use bytes::Bytes;
use compact_str::CompactString;
use smallvec::SmallVec;

use crate::features::MediaMeta;
use crate::ids::{FilterEpoch, FullMsgId, MsgId, PeerId, TopicId};
use crate::models::{EntitySpan, MessageRecord, ReactionCount};
use crate::settings::MsgFlags;

/// Maximum time gap in seconds (`15 minutes`) for attaching consecutive messages by the same sender.
pub const ATTACH_SECONDS: i64 = 900;
const SECONDS_PER_DAY: i64 = 86_400;

/// Hot Structure-of-Arrays (`SoA`) columns for cache-friendly timeline sweeps, grouping, and filtering.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimelineColumns {
    /// Owning peer IDs matching `msg_ids`.
    pub peer_ids: Vec<PeerId>,
    /// Message IDs matching `peer_ids`.
    pub msg_ids: Vec<MsgId>,
    /// Forum topic IDs (`TopicId::NONE` when topicless).
    pub topic_ids: Vec<TopicId>,
    /// Sender slot indices into the interned sender table.
    pub sender_slots: Vec<u32>,
    /// Message timestamps in Unix seconds.
    pub dates: Vec<i64>,
    /// Packed status bitflags (`MsgFlags`).
    pub flags: Vec<MsgFlags>,
    /// Filter epoch when `MsgFlags::FILTERED` was last computed.
    pub filter_epochs: Vec<FilterEpoch>,
    /// Whether a calendar date capsule renders immediately before this message.
    pub show_date_header: Vec<bool>,
    /// Whether this message opens a new sender visual group (renders avatar & author header).
    pub first_in_group: Vec<bool>,
    /// Index into [`ColdMessagePayloads`].
    pub payload_refs: Vec<u32>,
}

/// Cold message payload columns separated from hot [`TimelineColumns`] sweeps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColdMessagePayloads {
    /// Sender display names.
    pub sender_names: Vec<CompactString>,
    /// Message body text.
    pub texts: Vec<CompactString>,
    /// Sorted non-overlapping UTF-8 formatting/link entity spans.
    pub entities: Vec<SmallVec<[EntitySpan; 4]>>,
    /// Reaction pills.
    pub reactions: Vec<SmallVec<[ReactionCount; 4]>>,
    /// Reply targets.
    pub reply_tos: Vec<Option<MsgId>>,
    /// Last edit Unix timestamps.
    pub edit_dates: Vec<Option<i64>>,
    /// Zero-copy attached media/thumbnail buffers.
    pub media_bytes: Vec<Option<Bytes>>,
    /// Optional structured attachment/webpage metadata aligned with [`TimelineColumns`].
    pub media_metas: Vec<Option<MediaMeta>>,
}

/// Combined `SoA` message timeline chunk with parallel hot and cold tables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageChunkSoA {
    /// Hot scan columns.
    pub hot: TimelineColumns,
    /// Cold display payloads.
    pub cold: ColdMessagePayloads,
}

impl MessageChunkSoA {
    /// Creates an empty `SoA` chunk preallocated for `capacity` messages.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            hot: TimelineColumns {
                peer_ids: Vec::with_capacity(capacity),
                msg_ids: Vec::with_capacity(capacity),
                topic_ids: Vec::with_capacity(capacity),
                sender_slots: Vec::with_capacity(capacity),
                dates: Vec::with_capacity(capacity),
                flags: Vec::with_capacity(capacity),
                filter_epochs: Vec::with_capacity(capacity),
                show_date_header: Vec::with_capacity(capacity),
                first_in_group: Vec::with_capacity(capacity),
                payload_refs: Vec::with_capacity(capacity),
            },
            cold: ColdMessagePayloads {
                sender_names: Vec::with_capacity(capacity),
                texts: Vec::with_capacity(capacity),
                entities: Vec::with_capacity(capacity),
                reactions: Vec::with_capacity(capacity),
                reply_tos: Vec::with_capacity(capacity),
                edit_dates: Vec::with_capacity(capacity),
                media_bytes: Vec::with_capacity(capacity),
                media_metas: Vec::with_capacity(capacity),
            },
        }
    }

    /// Returns the total number of stored messages.
    pub fn len(&self) -> usize {
        self.hot.msg_ids.len()
    }

    /// Returns `true` when the chunk contains no messages.
    pub fn is_empty(&self) -> bool {
        self.hot.msg_ids.is_empty()
    }

    /// Appends one [`MessageRecord`] with its interned `sender_slot` and optional `media` bytes.
    ///
    /// # Panics
    ///
    /// Panics if more than `u32::MAX` payloads are inserted into a single in-memory timeline chunk.
    pub fn push(&mut self, record: MessageRecord, sender_slot: u32, media: Option<Bytes>) {
        let payload_ref =
            u32::try_from(self.cold.texts.len()).expect("timeline chunk fits within u32 index");
        self.hot.peer_ids.push(record.id.peer);
        self.hot.msg_ids.push(record.id.msg);
        self.hot.topic_ids.push(record.topic);
        self.hot.sender_slots.push(sender_slot);
        self.hot.dates.push(record.date_unix);
        self.hot.flags.push(record.flags);
        self.hot.filter_epochs.push(FilterEpoch::INITIAL);
        self.hot.show_date_header.push(true);
        self.hot.first_in_group.push(true);
        self.hot.payload_refs.push(payload_ref);

        self.cold.sender_names.push(record.sender_name);
        self.cold.texts.push(record.text);
        self.cold.entities.push(record.entities);
        self.cold.reactions.push(record.reactions);
        self.cold.reply_tos.push(record.reply_to);
        self.cold.edit_dates.push(record.edit_date_unix);
        self.cold.media_bytes.push(media);
        self.cold.media_metas.push(record.media);
    }

    /// Recomputes date headers and 15-minute sender grouping across all rows.
    pub fn recompute_grouping(&mut self, utc_offset_seconds: i32) {
        apply_grouping_columns(
            &self.hot.dates,
            &self.hot.sender_slots,
            &self.hot.flags,
            &mut self.hot.show_date_header,
            &mut self.hot.first_in_group,
            utc_offset_seconds,
        );
    }

    /// Applies ordered `(old, new)` server ID rekeys in place across `hot`.
    pub fn apply_rekeys(&mut self, rekeys: &[(FullMsgId, FullMsgId)]) {
        if rekeys.is_empty() {
            return;
        }
        for (peer, msg) in self
            .hot
            .peer_ids
            .iter_mut()
            .zip(self.hot.msg_ids.iter_mut())
        {
            let updated = fold_rekey_anchor(FullMsgId::new(*peer, *msg), rekeys);
            *peer = updated.peer;
            *msg = updated.msg;
        }
    }

    /// Collects indices of messages not hidden by regex filters (`!MsgFlags::FILTERED`).
    pub fn visible_unfiltered_indices(&self) -> Vec<usize> {
        self.hot
            .flags
            .iter()
            .enumerate()
            .filter_map(|(ix, flags)| (!flags.contains(MsgFlags::FILTERED)).then_some(ix))
            .collect()
    }
}

/// Computes date separator visibility and 15-minute (`900 s`) sender grouping in a cache-linear pass.
///
/// Mirrors Telegram Desktop's `recountDisplayDateInBlocks` and `computeIsAttachToPrevious`.
pub fn apply_grouping_columns(
    dates: &[i64],
    sender_slots: &[u32],
    flags: &[MsgFlags],
    show_date_header: &mut [bool],
    first_in_group: &mut [bool],
    utc_offset_seconds: i32,
) {
    let count = dates
        .len()
        .min(sender_slots.len())
        .min(flags.len())
        .min(show_date_header.len())
        .min(first_in_group.len());

    let offset = i64::from(utc_offset_seconds);
    let mut prev_day: Option<i64> = None;
    let mut prev_sender: Option<u32> = None;
    let mut prev_date: i64 = 0;
    let mut prev_service = false;

    for ix in 0..count {
        let ts = dates[ix];
        let day = ts.saturating_add(offset).div_euclid(SECONDS_PER_DAY);
        let is_service = flags[ix].contains(MsgFlags::SERVICE);
        let sender = sender_slots[ix];

        let new_day = prev_day != Some(day);
        show_date_header[ix] = new_day;

        let same_sender = !is_service
            && !prev_service
            && !new_day
            && prev_sender == Some(sender)
            && ts >= prev_date
            && ts.saturating_sub(prev_date) <= ATTACH_SECONDS;

        first_in_group[ix] = !same_sender;

        prev_day = Some(day);
        prev_sender = Some(sender);
        prev_date = ts;
        prev_service = is_service;
    }
}

/// Folds ordered `(old, new)` ID rekeys onto a retained scroll anchor (`FullMsgId`).
///
/// Preserves the scroll anchor across optimistic pending ID -> server ID transitions and
/// migrated supergroup history merges.
pub fn fold_rekey_anchor(anchor: FullMsgId, rekeys: &[(FullMsgId, FullMsgId)]) -> FullMsgId {
    rekeys.iter().fold(
        anchor,
        |current, &(old, new)| {
            if current == old { new } else { current }
        },
    )
}

/// Truncates `input` at or before `max_bytes` on a valid UTF-8 codepoint boundary.
pub fn safe_cut_utf8(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

/// Truncates `input` cleanly at `max_chars` Unicode scalar values, appending `…` if shortened.
///
/// Preserves UTF-8 safety (`safeCutPosition` parity) so emojis and surrogate pairs never split.
pub fn safe_cut_chars_with_ellipsis(input: &str, max_chars: usize) -> CompactString {
    if max_chars == 0 {
        return CompactString::default();
    }
    let mut chars = input.char_indices();
    if let Some((cutoff_byte, _)) = chars.nth(max_chars) {
        let mut out = CompactString::from(&input[..cutoff_byte]);
        out.push('…');
        out
    } else {
        CompactString::from(input)
    }
}

/// Returns `true` when `url` uses a dangerous external or local Windows/script scheme.
///
/// Matches `LuxuryUrlHandlers::IsUnsafeExternalUrl`: blocks single-character drive letters
/// (`c:\...`), `ms-*` schemes, and local file/network/script schemes (`file`, `smb`, `nfs`,
/// `afp`, `cifs`, `dav`, `davs`, `webdav`, `search`, `search-ms`, `shell`, `javascript`,
/// `vbscript`, `jar`, `jnlp`, `jnlps`, `mk`, `its`, `mhtml`, `hcp`, `res`).
pub fn is_unsafe_external_url(url: &str) -> bool {
    const BLOCKED: [&str; 21] = [
        "file",
        "smb",
        "nfs",
        "afp",
        "cifs",
        "dav",
        "davs",
        "webdav",
        "search",
        "search-ms",
        "shell",
        "javascript",
        "vbscript",
        "jar",
        "jnlp",
        "jnlps",
        "mk",
        "its",
        "mhtml",
        "hcp",
        "res",
    ];
    let trimmed = url.trim_start();
    let Some(colon_ix) = trimmed.find(':') else {
        return false;
    };
    let scheme = &trimmed[..colon_ix];
    if scheme.is_empty() {
        return false;
    }
    // Check scheme validity before matching (RFC 3986 scheme or single ASCII drive letter).
    if scheme.len() == 1 && scheme.bytes().all(|b| b.is_ascii_alphabetic()) {
        return true;
    }
    if !scheme
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.')
    {
        return false;
    }
    let lower = scheme.to_ascii_lowercase();
    lower.starts_with("ms-") || BLOCKED.contains(&lower.as_str())
}

/// Byte-range cut inside a UTF-8 string (`strip_tracking_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ByteCut {
    from: usize,
    length: usize,
}

fn on_domain(host: &str, domain: &str) -> bool {
    host.eq_ignore_ascii_case(domain)
        || (host.len() > domain.len()
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
            && host[host.len() - domain.len()..].eq_ignore_ascii_case(domain))
}

fn is_tracking_param(host: &str, path: &str, name: &str, value: &str) -> bool {
    const EVERYWHERE: [&str; 13] = [
        "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "igshid", "igsh",
        "mc_cid", "mc_eid", "_hsenc", "_hsmi",
    ];
    let starts_utm = name.len() >= 4 && name[..4].eq_ignore_ascii_case("utm_");
    if starts_utm || EVERYWHERE.iter().any(|k| name.eq_ignore_ascii_case(k)) {
        return true;
    }
    let youtube = on_domain(host, "youtube.com") || on_domain(host, "youtu.be");
    let twitter = on_domain(host, "twitter.com") || on_domain(host, "x.com");
    if name.eq_ignore_ascii_case("si") {
        youtube || host.eq_ignore_ascii_case("open.spotify.com")
    } else if name.eq_ignore_ascii_case("feature") {
        youtube && value.eq_ignore_ascii_case("share")
    } else if name.eq_ignore_ascii_case("ref_src") || name.eq_ignore_ascii_case("ref_url") {
        twitter
    } else if name.eq_ignore_ascii_case("s") || name.eq_ignore_ascii_case("t") {
        twitter && path.contains("/status/")
    } else {
        false
    }
}

fn is_bare_domain(host: &str) -> bool {
    let Some(dot) = host.rfind('.') else {
        return false;
    };
    if dot == 0 || host.len().saturating_sub(dot) < 3 {
        return false;
    }
    let all_host_ok = host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    let tld_alpha = host[dot + 1..].bytes().all(|b| b.is_ascii_alphabetic());
    all_host_ok && tld_alpha
}

struct Param {
    from: usize,
    till: usize,
    tracking: bool,
}

fn url_cuts(url: &str) -> Vec<ByteCut> {
    let mut cuts = Vec::new();
    let scheme = if url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://") {
        8
    } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://") {
        7
    } else {
        0
    };
    let fragment = url.find('#').unwrap_or(url.len());
    let question = url[..fragment].find('?').unwrap_or(fragment);
    if question == fragment {
        return cuts;
    }
    let authority_end = url[scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |off| scheme + off);
    let mut host = &url[scheme..authority_end];
    if scheme > 0
        && let Some(at) = host.rfind('@')
    {
        host = &host[at + 1..];
    }
    if let Some(colon) = host.find(':') {
        host = &host[..colon];
    }
    host = host.trim_end_matches('.');
    if scheme == 0 && (host.len() != authority_end || !is_bare_domain(host)) {
        return cuts;
    }
    let path = &url[authority_end..question];

    let mut params = Vec::new();
    let mut from = question + 1;
    loop {
        let till = url[from..fragment]
            .find('&')
            .map_or(fragment, |off| from + off);
        let param = &url[from..till];
        let eq = param.find('=').unwrap_or(param.len());
        let name = &param[..eq];
        let value = if eq < param.len() {
            &param[eq + 1..]
        } else {
            ""
        };
        params.push(Param {
            from,
            till,
            tracking: !name.is_empty() && is_tracking_param(host, path, name, value),
        });
        if till == fragment {
            break;
        }
        let step = if url[till..].starts_with("&amp;") {
            5
        } else {
            1
        };
        from = till + step;
    }

    let Some(last_kept_ix) = params.iter().rposition(|p| !p.tracking) else {
        cuts.push(ByteCut {
            from: question,
            length: fragment - question,
        });
        return cuts;
    };

    for ix in 0..last_kept_ix {
        if params[ix].tracking {
            cuts.push(ByteCut {
                from: params[ix].from,
                length: params[ix + 1].from - params[ix].from,
            });
        }
    }
    if fragment > params[last_kept_ix].till {
        cuts.push(ByteCut {
            from: params[last_kept_ix].till,
            length: fragment - params[last_kept_ix].till,
        });
    }
    cuts
}

fn apply_cuts(input: &str, cuts: &[ByteCut]) -> String {
    if cuts.is_empty() {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    for cut in cuts {
        if cut.from > cursor {
            out.push_str(&input[cursor..cut.from]);
        }
        cursor = cut.from + cut.length;
    }
    if cursor < input.len() {
        out.push_str(&input[cursor..]);
    }
    out
}

/// Strips tracking query parameters from a single URL (`http(s)://` or bare domain) while
/// preserving `#fragment` and the order of non-tracking parameters.
pub fn strip_tracking_params(url: &str) -> CompactString {
    let cuts = url_cuts(url);
    CompactString::from(apply_cuts(url, &cuts))
}

fn is_link_separator(ch: char) -> bool {
    let code = u32::from(ch);
    code <= 0x20
        || code == 0x7F
        || matches!(ch, '<' | '>' | '"' | '\'' | '\\')
        || code == 0xA0
        || (0x2000..=0x200B).contains(&code)
        || (0x2028..=0x202F).contains(&code)
        || code == 0x205F
        || code == 0x3000
        || code == 0xFEFF
}

/// Strips tracking parameters from all links embedded inside free-form message or clipboard text.
pub fn strip_tracking_in_text(text: &str) -> String {
    let mut all_cuts = Vec::new();
    let mut idx = 0;
    let bytes_len = text.len();
    while idx < bytes_len {
        let rest = &text[idx..];
        let Some(first_ch) = rest.chars().next() else {
            break;
        };
        if is_link_separator(first_ch) {
            idx += first_ch.len_utf8();
            continue;
        }
        let token_len = rest
            .char_indices()
            .find_map(|(off, ch)| is_link_separator(ch).then_some(off))
            .unwrap_or(rest.len());
        let token_end = idx + token_len;

        let mut from = idx;
        while from < token_end {
            let Some(ch) = text[from..token_end].chars().next() else {
                break;
            };
            if matches!(ch, '(' | '[' | '{') {
                from += ch.len_utf8();
            } else {
                break;
            }
        }

        let mut end = token_end;
        while end > from {
            let Some(ch) = text[from..end].chars().next_back() else {
                break;
            };
            if matches!(ch, '.' | ',' | ':' | ';' | '!' | '?' | ')' | ']' | '}') {
                end -= ch.len_utf8();
            } else {
                break;
            }
        }

        if end > from {
            for mut cut in url_cuts(&text[from..end]) {
                cut.from += from;
                all_cuts.push(cut);
            }
        }
        idx = token_end;
    }
    apply_cuts(text, &all_cuts)
}
