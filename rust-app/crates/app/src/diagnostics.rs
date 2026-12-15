//! Process-wide `rustls` crypto setup, `tracing` initialization, and sanitized panic hook.

use std::io::{self, Write as _};
use std::panic::PanicHookInfo;
use std::sync::Once;

use luxurygram_l10n::sanitize_branding;
use tracing_subscriber::EnvFilter;

const MAX_PANIC_SUMMARY_CHARS: usize = 240;

const SENSITIVE_KV_MARKERS: [&str; 12] = [
    "authorization:",
    "authorization=",
    "bearer ",
    "api_hash=",
    "api_hash:",
    "passphrase=",
    "passphrase:",
    "password=",
    "password:",
    "auth_key=",
    "vault_key=",
    "secret=",
];

const TRANSCRIPT_KV_MARKERS: [&str; 4] =
    ["message_text=", "chat_text=", "transcript=", "body_text="];

/// Installs `rustls::crypto::ring` as the process default TLS crypto provider once.
#[expect(
    deprecated,
    reason = "workspace Cargo.toml explicitly enables rustls ring provider without aws-lc-rs"
)]
pub(crate) fn ensure_rustls_crypto_provider() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Initializes structured `tracing` formatting from `RUST_LOG` once per process.
pub(crate) fn init_tracing() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new(
                "luxurygram=info,luxurygram_core=info,luxurygram_mtproto=info,luxurygram_storage=info,luxurygram_ui=info,warn",
            )
        });
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(true)
            .with_writer(io::stderr)
            .try_init();
    });
}

/// Installs a panic hook that reports panic location and sanitized summary without leaking
/// session keys, credentials, phone numbers, or chat transcripts.
pub(crate) fn install_sanitized_panic_hook() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        std::panic::set_hook(Box::new(handle_panic));
    });
}

fn handle_panic(info: &PanicHookInfo<'_>) {
    let location = info.location().map_or_else(
        || "unknown:0:0".to_owned(),
        |loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
    );
    let raw_payload = extract_panic_payload(info);
    let sanitized = sanitize_panic_payload(raw_payload);
    tracing::error!(location = %location, summary = %sanitized, "LuxuryGram panic captured");
    let stderr = io::stderr();
    let mut handle = stderr.lock();
    let _ = writeln!(
        handle,
        "LuxuryGram crashed cleanly at {location}: {sanitized}"
    );
}

fn extract_panic_payload<'a>(info: &'a PanicHookInfo<'a>) -> &'a str {
    if let Some(msg) = info.payload().downcast_ref::<&'static str>() {
        msg
    } else if let Some(msg) = info.payload().downcast_ref::<String>() {
        msg.as_str()
    } else {
        "non-string panic payload"
    }
}

/// Redacts tokens, hex keys, phone numbers, quoted chat payloads, and legacy branding from panic text.
pub(crate) fn sanitize_panic_payload(raw: &str) -> String {
    let branded = sanitize_branding(raw);
    let mut scrubbed = redact_tg_login_tokens(&branded);
    for marker in SENSITIVE_KV_MARKERS {
        scrubbed = redact_marker_value(&scrubbed, marker, "[REDACTED]");
    }
    for marker in TRANSCRIPT_KV_MARKERS {
        scrubbed = redact_marker_value(&scrubbed, marker, "[REDACTED_TEXT]");
    }
    scrubbed = redact_quoted_long_payloads(&scrubbed);
    scrubbed = redact_hex_and_phone_tokens(&scrubbed);
    truncate_utf8_chars(&scrubbed, MAX_PANIC_SUMMARY_CHARS)
}

fn redact_tg_login_tokens(input: &str) -> String {
    const NEEDLE: &str = "tg://login?token=";
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(NEEDLE) {
        let prefix_end = idx + NEEDLE.len();
        out.push_str(&rest[..prefix_end]);
        out.push_str("[REDACTED]");
        let after = &rest[prefix_end..];
        let token_len = after
            .find(|ch: char| ch.is_whitespace() || ch == '&' || ch == '"' || ch == '\'')
            .unwrap_or(after.len());
        rest = &after[token_len..];
    }
    out.push_str(rest);
    out
}

fn redact_marker_value(input: &str, marker_lower: &str, replacement: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0_usize;

    while let Some(rel) = lower[cursor..].find(marker_lower) {
        let match_start = cursor + rel;
        let value_start = match_start + marker_lower.len();
        out.push_str(&input[cursor..value_start]);
        out.push_str(replacement);

        let after = &input[value_start..];
        let skip_len = if let Some(quoted) = after.strip_prefix('"') {
            quoted
                .find('"')
                .map_or(after.len(), |end| end.saturating_add(2))
        } else {
            after
                .find(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | ')' | ']'))
                .unwrap_or(after.len())
        };
        cursor = value_start + skip_len;
    }

    out.push_str(&input[cursor..]);
    out
}

fn redact_quoted_long_payloads(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('"') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('"') {
            let inside = &after_open[..close];
            if inside.chars().count() >= 24 || inside.contains('\n') {
                out.push_str("\"[REDACTED_TEXT]\"");
            } else {
                out.push('"');
                out.push_str(inside);
                out.push('"');
            }
            rest = &after_open[close + 1..];
        } else {
            out.push('"');
            out.push_str(after_open);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn redact_hex_and_phone_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut idx = 0_usize;
    while idx < input.len() {
        let slice = &input[idx..];
        if let Some(after_plus) = slice.strip_prefix('+') {
            let phone_len = count_phone_prefix_bytes(after_plus);
            if phone_len >= 7 {
                out.push_str("[REDACTED_PHONE]");
                idx += 1 + phone_len;
                continue;
            }
        }
        let Some(ch) = slice.chars().next() else {
            break;
        };
        if ch.is_ascii_hexdigit() {
            let hex_len = slice.bytes().take_while(u8::is_ascii_hexdigit).count();
            if hex_len >= 24 {
                out.push_str("[REDACTED_HEX]");
                idx += hex_len;
                continue;
            }
        }
        out.push(ch);
        idx += ch.len_utf8();
    }
    out
}

fn count_phone_prefix_bytes(tail: &str) -> usize {
    let mut digits = 0_usize;
    let mut consumed = 0_usize;
    for ch in tail.chars() {
        if ch.is_ascii_digit() {
            digits += 1;
            consumed += 1;
        } else if matches!(ch, ' ' | '-' | '(' | ')') {
            consumed += 1;
        } else {
            break;
        }
    }
    if digits >= 7 { consumed } else { 0 }
}

fn truncate_utf8_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.char_indices();
    if let Some((byte_idx, _)) = chars.nth(max_chars) {
        let mut s = input[..byte_idx].to_owned();
        s.push_str("...");
        s
    } else {
        input.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_keys_tokens_phones_and_quoted_transcripts() {
        let raw = "auth failed for tg://login?token=SECRET123456 on +1 555-019-2834 with auth_key=0123456789abcdef0123456789abcdef message_text=\"private chat transcript body\"";
        let sanitized = sanitize_panic_payload(raw);
        assert!(!sanitized.contains("SECRET123456"));
        assert!(!sanitized.contains("019-2834"));
        assert!(!sanitized.contains("0123456789abcdef0123456789abcdef"));
        assert!(!sanitized.contains("private chat transcript body"));
        assert!(sanitized.contains("[REDACTED]"));
        assert!(sanitized.contains("[REDACTED_PHONE]"));
        assert!(sanitized.contains("[REDACTED_TEXT]"));
    }

    #[test]
    fn ring_provider_and_panic_hook_initialize_idempotently() {
        ensure_rustls_crypto_provider();
        ensure_rustls_crypto_provider();
        init_tracing();
        install_sanitized_panic_hook();
        install_sanitized_panic_hook();
    }
}
