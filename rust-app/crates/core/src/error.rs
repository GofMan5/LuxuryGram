//! Typed error definitions for `luxurygram-core`.

use luxurygram_domain::DomainError;
use thiserror::Error;

/// Errors returned by `luxurygram-core` subsystems and async actors.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CoreError {
    /// Propagated domain validation or boundary invariant error.
    #[error(transparent)]
    Domain(#[from] DomainError),

    /// Command or event bus channel is full or closed.
    #[error("engine channel `{channel}` unavailable: {reason}")]
    ChannelUnavailable {
        /// Logical channel identifier.
        channel: &'static str,
        /// Failure cause.
        reason: &'static str,
    },

    /// Tokio, Rayon, or Storage actor initialization failure.
    #[error("runtime setup failed ({component}): {detail}")]
    RuntimeSetup {
        /// Runtime subsystem name.
        component: &'static str,
        /// Human-readable error detail.
        detail: String,
    },

    /// Regex compilation, validation, or filter JSON v2 backup error.
    #[error("filter error: {0}")]
    Filter(String),

    /// Passcode hashing, verification, or cooldown rejection.
    #[error("passcode error: {0}")]
    Passcode(String),

    /// Network, translator, `FunStat`, or proxy HTTP/TCP failure.
    #[error("network error ({service}): {detail}")]
    Network {
        /// Subsystem name (`translator`, `funstat`, `webapp_proxy`, `dpaste`).
        service: &'static str,
        /// Error detail without leaking credentials.
        detail: String,
    },

    /// Audio decoding, playback, or PNG rendering failure.
    #[error("media error ({component}): {detail}")]
    Media {
        /// Subsystem name (`audio`, `message_shot`, `palette`).
        component: &'static str,
        /// Error detail.
        detail: String,
    },

    /// JSON serialization or deserialization failure.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// Underlying I/O failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
