//! Bounded `ShadowBanSet` (`65536` cap) and script-safe `filter_zalgo` sanitizer.

use std::borrow::Cow;
use std::sync::LazyLock;

use indexmap::IndexSet;
use luxurygram_domain::{DomainError, PeerId};
use regex::Regex;

use crate::error::CoreError;

/// Maximum locally shadow-banned peer IDs (`65536`).
pub const MAX_SHADOW_BAN_IDS: usize = 65_536;

const MAX_ZALGO_SCRIPT_MARKS: usize = 5;
const MAX_ZALGO_GENERIC_MARKS: usize = 2;

static ZALGO_SCAN_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\p{Mn}{3,}|[\u{202A}-\u{202E}\u{2066}-\u{2069}\u{200E}\u{200F}\u{061C}]")
        .expect("static Zalgo regex compiles")
});

/// Bounded `ShadowBanSet` tracking up to [`MAX_SHADOW_BAN_IDS`] hidden sender peer IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShadowBanSet {
    peers: IndexSet<PeerId>,
}

impl ShadowBanSet {
    /// Creates an empty shadow-ban registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts `peer` into the shadow-ban set, enforcing the `65536` cap.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] with [`DomainError::AccountLimitExceeded`] when full.
    pub fn ban(&mut self, peer: PeerId) -> Result<(), CoreError> {
        if !self.peers.contains(&peer) && self.peers.len() >= MAX_SHADOW_BAN_IDS {
            return Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                max: MAX_SHADOW_BAN_IDS,
            }));
        }
        self.peers.insert(peer);
        Ok(())
    }

    /// Removes `peer` from the shadow-ban set.
    pub fn unban(&mut self, peer: PeerId) -> bool {
        self.peers.shift_remove(&peer)
    }

    /// Returns `true` if `peer` is shadow-banned.
    pub fn contains(&self, peer: PeerId) -> bool {
        self.peers.contains(&peer)
    }

    /// Returns the number of shadow-banned peers.
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    /// Returns `true` when no peers are shadow-banned.
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    /// Iterates all shadow-banned peer IDs in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = PeerId> + '_ {
        self.peers.iter().copied()
    }
}

const fn is_generic_combining_mark(code: u32) -> bool {
    (code >= 0x0300 && code <= 0x036F)
        || (code >= 0x1AB0 && code <= 0x1AFF)
        || (code >= 0x1DC0 && code <= 0x1DFF)
        || (code >= 0x20D0 && code <= 0x20FF)
        || (code >= 0xFE20 && code <= 0xFE2F)
}

const fn is_bidi_control(code: u32) -> bool {
    code == 0x061C
        || (code >= 0x200E && code <= 0x200F)
        || (code >= 0x202A && code <= 0x202E)
        || (code >= 0x2066 && code <= 0x2069)
}

fn is_zalgo_cluster(cluster: &str) -> bool {
    let mut count = 0_usize;
    let mut generic = 0_usize;
    let mut previous = None::<u32>;

    for ch in cluster.chars() {
        let code = u32::from(ch);
        if is_bidi_control(code) {
            return true;
        }
        count = count.saturating_add(1);
        if count > MAX_ZALGO_SCRIPT_MARKS || previous == Some(code) {
            return true;
        }
        if is_generic_combining_mark(code) {
            generic = generic.saturating_add(1);
            if generic > MAX_ZALGO_GENERIC_MARKS {
                return true;
            }
        }
        previous = Some(code);
    }
    false
}

/// Sanitizes abusive Zalgo combining-mark stacks and bidi override controls (`filterZalgo`).
///
/// Preserves legitimate 3–5 combining mark clusters in Burmese, Tibetan, pointed Hebrew,
/// and Devanagari/Indic scripts while replacing Zalgo/bidi runs with `\u{2060}` word joiners.
pub fn filter_zalgo(text: &str) -> Cow<'_, str> {
    let suspicious = text.chars().any(|ch| {
        let code = u32::from(ch);
        code >= 0x0300
            && (unicode_normalization::char::is_combining_mark(ch) || is_bidi_control(code))
    });
    if !suspicious {
        return Cow::Borrowed(text);
    }

    let mut matches = ZALGO_SCAN_REGEX.find_iter(text).peekable();
    if matches.peek().is_none() {
        return Cow::Borrowed(text);
    }

    let mut output = String::with_capacity(text.len());
    let mut last_end = 0_usize;
    let mut replaced_any = false;

    for m in matches {
        if !is_zalgo_cluster(m.as_str()) {
            continue;
        }
        replaced_any = true;
        output.push_str(&text[last_end..m.start()]);
        for _ in 0..m.as_str().chars().count() {
            output.push('\u{2060}');
        }
        last_end = m.end();
    }

    if !replaced_any {
        return Cow::Borrowed(text);
    }
    output.push_str(&text[last_end..]);
    Cow::Owned(output)
}
