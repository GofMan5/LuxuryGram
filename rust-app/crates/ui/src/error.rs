//! Error types for the `LuxuryGram` GPUI presentation crate.

use thiserror::Error;

/// Presentation-layer errors surfaced safely as inline banners or toasts.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum UiError {
    /// Core command queue is full; user retry or backoff is appropriate.
    #[error("background command channel is temporarily full")]
    CommandQueueFull,
    /// Core command channel has already shut down.
    #[error("background core worker is disconnected")]
    CoreDisconnected,
    /// Custom `.tdesktop-theme` payload contained invalid syntax or color hex literals.
    #[error("invalid theme definition at line {line}: {reason}")]
    InvalidThemeSyntax {
        /// One-based source line number.
        line: usize,
        /// Human-readable parse failure reason.
        reason: &'static str,
    },
    /// Failed to encode an authentication login URL into a QR matrix.
    #[error("failed to encode QR payload: {0}")]
    QrEncodeFailed(String),
}
