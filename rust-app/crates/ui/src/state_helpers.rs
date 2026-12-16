//! Helper value types for view-local UI workspace state: memoized QR matrices,
//! transient toast banners, and frame render telemetry.

use compact_str::CompactString;
use qrcode::QrCode;
use qrcode::types::Color as QrColor;

use crate::error::UiError;

/// Memoized QR module bitmap so `render()` never re-runs Reed-Solomon encoding each frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrixCache {
    /// Source `tg://login?token=...` string this matrix encodes.
    pub source_url: String,
    /// Square grid width in modules (without quiet zone).
    pub width: usize,
    /// Row-major `true = dark`, `false = light`.
    pub modules: Vec<bool>,
}

impl QrMatrixCache {
    /// Encodes `url` into a crisp square module matrix once.
    ///
    /// # Errors
    ///
    /// Returns [`UiError::QrEncodeFailed`] if `url` exceeds QR capacity limits.
    pub fn build(url: &str) -> Result<Self, UiError> {
        let code =
            QrCode::new(url.as_bytes()).map_err(|err| UiError::QrEncodeFailed(err.to_string()))?;
        let width = code.width();
        let modules = code
            .into_colors()
            .into_iter()
            .map(|c| c == QrColor::Dark)
            .collect();
        Ok(Self {
            source_url: url.to_owned(),
            width,
            modules,
        })
    }
}

/// Severity classification for transient UI toast banners.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant toast banner severity"
)]
pub enum ToastSeverity {
    /// Informational notification from `CoreEvent::Toast`.
    #[default]
    Info,
    /// Recoverable error surfaced from `CoreEvent::RecoverableError`.
    Error,
}

/// Transient toast banner displayed near the bottom-right corner of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastBanner {
    /// Monotonic identifier for dismissal.
    pub id: u64,
    /// Toast display copy.
    pub message: CompactString,
    /// Informational vs error tone.
    pub severity: ToastSeverity,
}

/// Presentation-local telemetry measured without touching core locks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LocalRenderTelemetry {
    /// Exponentially smoothed frame render duration in microseconds.
    pub frame_ema_us: u64,
    /// Most recent observed render duration in microseconds.
    pub last_render_us: u64,
    /// Currently visible message range length in the timeline `list()`.
    pub visible_message_count: usize,
    /// Total frames rendered by this shell instance.
    pub total_frames: u64,
}
