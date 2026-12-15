//! Pseudo-reply blockquote conversion (`100`-char safe cut + shifted entity spans)
//! for replying to locally retained Anti-Recall deleted messages.

use compact_str::CompactString;
use luxurygram_domain::{EntityKind, EntitySpan, safe_cut_chars_with_ellipsis};
use smallvec::SmallVec;

/// Maximum character count for pseudo-reply quote snippets (99 chars + `…` = 100).
pub const MAX_PSEUDO_REPLY_CHARS: usize = 100;

/// Chat context affecting whether pseudo-reply prepends the author header line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant chat context for pseudo-reply formatting"
)]
pub enum ReplyChatContext {
    /// Direct 1-on-1 chat with the original peer.
    DirectSamePeer,
    /// Group, channel, or cross-chat reply requiring sender attribution.
    GroupOrCrossChat,
}

/// Deletion status of the target message being replied to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant reply target availability state"
)]
pub enum ReplyTargetState {
    /// Target exists on the server.
    ServerActive,
    /// Target was deleted on the server and retained locally by Anti-Recall.
    LocallyDeleted,
}

/// Input parameters for [`pseudo_reply_prefix`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PseudoReplyRequest {
    /// Target chat context.
    pub context: ReplyChatContext,
    /// Availability state of the replied-to message.
    pub target_state: ReplyTargetState,
    /// Sender display name of the deleted message.
    pub target_sender_name: CompactString,
    /// Optional `MentionName` payload (`"<uid>.<hash>:<self>"` or numeric ID).
    pub target_mention_payload: Option<CompactString>,
    /// Selected quote or original message text/notification text.
    pub target_quote_or_body: String,
    /// Outgoing message body text typed by the user.
    pub outgoing_body: String,
    /// Outgoing formatting entities attached to `outgoing_body`.
    pub outgoing_entities: SmallVec<[EntitySpan; 4]>,
}

/// Output of [`pseudo_reply_prefix`] after converting a deleted reply target into a blockquote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PseudoReplyResult {
    /// Final outgoing text (unchanged if target is active on server).
    pub text: String,
    /// Final entity spans with shifted offsets and prepended `Blockquote`/`Bold`/`MentionName`.
    pub entities: SmallVec<[EntitySpan; 4]>,
    /// Whether the server `reply_to` message ID must be cleared to avoid `MESSAGE_ID_INVALID`.
    pub clear_server_reply_to: bool,
}

/// Converts a reply targeting a locally retained deleted message into a quoted prefix.
///
/// Mirrors `prependPseudoReplyImpl`: cuts the target text safely at 100 characters (`…` on cut),
/// prepends sender name when in a group/cross-chat, wraps the prefix in `Blockquote` + `Bold`
/// (+ optional `MentionName`), and shifts existing outgoing entity spans forward.
pub fn pseudo_reply_prefix(req: PseudoReplyRequest) -> PseudoReplyResult {
    if req.target_state != ReplyTargetState::LocallyDeleted {
        return PseudoReplyResult {
            text: req.outgoing_body,
            entities: req.outgoing_entities,
            clear_server_reply_to: false,
        };
    }

    let short_quote = cut_to_max_chars(&req.target_quote_or_body, MAX_PSEUDO_REPLY_CHARS);
    let include_name = req.context == ReplyChatContext::GroupOrCrossChat
        && !req.target_sender_name.trim().is_empty();

    let mut prefix = String::new();
    let name_len_bytes = if include_name {
        prefix.push_str(&req.target_sender_name);
        let len = prefix.len();
        prefix.push('\n');
        len
    } else {
        0
    };
    prefix.push_str(&short_quote);
    let prefix_len_bytes = prefix.len();

    let (combined_text, shift_bytes) = if req.outgoing_body.is_empty() {
        (prefix, 0_usize)
    } else {
        let mut combined = String::with_capacity(prefix_len_bytes + 1 + req.outgoing_body.len());
        combined.push_str(&prefix);
        combined.push('\n');
        let shift = combined.len();
        combined.push_str(&req.outgoing_body);
        (combined, shift)
    };

    let mut entities: SmallVec<[EntitySpan; 4]> = SmallVec::new();
    entities.push(EntitySpan {
        start: 0,
        end: prefix_len_bytes,
        kind: EntityKind::Blockquote,
        payload: None,
    });
    if name_len_bytes > 0 {
        entities.push(EntitySpan {
            start: 0,
            end: name_len_bytes,
            kind: EntityKind::Bold,
            payload: None,
        });
        if let Some(payload) = req.target_mention_payload {
            entities.push(EntitySpan {
                start: 0,
                end: name_len_bytes,
                kind: EntityKind::MentionName,
                payload: Some(payload),
            });
        }
    }
    for mut span in req.outgoing_entities {
        span.start = span.start.saturating_add(shift_bytes);
        span.end = span.end.saturating_add(shift_bytes);
        entities.push(span);
    }

    PseudoReplyResult {
        text: combined_text,
        entities,
        clear_server_reply_to: true,
    }
}

pub(crate) fn cut_to_max_chars(input: &str, max_chars: usize) -> CompactString {
    if max_chars == 0 {
        return CompactString::default();
    }
    if input.chars().count() <= max_chars {
        return CompactString::from(input);
    }
    safe_cut_chars_with_ellipsis(input, max_chars.saturating_sub(1))
}
