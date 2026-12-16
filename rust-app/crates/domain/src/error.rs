//! Typed domain errors for `LuxuryGram`.

use thiserror::Error;

/// Domain-level validation, invariant, and protocol boundary errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum DomainError {
    /// Numeric identifier failed domain range validation.
    #[error("invalid {kind} identifier: {value}")]
    InvalidId {
        /// Human-readable identifier category.
        kind: &'static str,
        /// Rejected raw numeric value.
        value: i64,
    },

    /// String or binary field was empty or exceeded configured bounds.
    #[error("invalid {field} length {actual} (expected {min}..={max})")]
    InvalidLength {
        /// Name of the validated field.
        field: &'static str,
        /// Observed length.
        actual: usize,
        /// Minimum permitted length.
        min: usize,
        /// Maximum permitted length.
        max: usize,
    },

    /// A numeric setting fell outside its permitted range.
    #[error("setting `{field}` out of range: {value} (expected {min}..={max})")]
    OutOfRange {
        /// Setting key name.
        field: &'static str,
        /// Provided value formatted as string.
        value: String,
        /// Minimum permitted bound.
        min: &'static str,
        /// Maximum permitted bound.
        max: &'static str,
    },

    /// Multi-account capacity limit exceeded.
    #[error("account limit reached ({max} accounts)")]
    AccountLimitExceeded {
        /// Active maximum account cap.
        max: usize,
    },

    /// Blocked external URL scheme detected.
    #[error("blocked unsafe URL scheme: `{scheme}`")]
    UnsafeUrlScheme {
        /// Rejected lowercase URL scheme.
        scheme: String,
    },

    /// Malformed or unsupported proxy specification.
    #[error("invalid proxy configuration: {reason}")]
    InvalidProxy {
        /// Diagnostic reason without embedding credentials.
        reason: &'static str,
    },

    /// A feature or operation is not enabled in the current tier or state.
    #[error("operation unavailable: {reason}")]
    Unsupported {
        /// Explanation of why the operation cannot proceed.
        reason: &'static str,
    },

    /// Telegram `MTProto` server returned an explicit RPC error code and identifier.
    #[error("Telegram RPC {code}: {name}")]
    Protocol {
        /// Numeric RPC status code (e.g., `400`, `420`, `500`).
        code: i32,
        /// Screaming-snake RPC error identifier (e.g., `"PHONE_NUMBER_INVALID"`).
        name: String,
    },

    /// Transport, socket, proxy, DNS, or session failure carrying full diagnostic context.
    #[error("{reason}")]
    Transport {
        /// Diagnostic message safe for logs and UI error toasts.
        reason: String,
    },
}
