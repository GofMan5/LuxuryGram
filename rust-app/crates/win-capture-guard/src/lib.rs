//! Minimal, isolated Win32 Streamer Mode capture-protection boundary for `LuxuryGram`.
//!
//! All other workspace crates enforce `#![forbid(unsafe_code)]`; this crate holds the sole
//! audited `unsafe` Win32 API call (`SetWindowDisplayAffinity`) so screen-capture software
//! excludes the `LuxuryGram` window when Streamer Mode is active, falling back safely to a
//! solid-black `WDA_MONITOR` surface on Windows 10 builds earlier than 2004.

use raw_window_handle::RawWindowHandle;
use thiserror::Error;

/// Capture-protection policy applied to a desktop application window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CaptureProtectionMode {
    /// Normal OS compositing; window contents remain visible to screen-capture tools (`WDA_NONE`).
    #[default]
    None,
    /// Hide window contents from capture (`WDA_EXCLUDEFROMCAPTURE`, with `WDA_MONITOR` fallback on
    /// pre-2004 Windows 10 builds when `ERROR_INVALID_PARAMETER` is returned).
    ExcludeFromCapture,
}

/// Typed failures emitted while applying OS window capture protection.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CaptureGuardError {
    /// Caller supplied a `RawWindowHandle` variant other than `Win32` on Windows.
    #[error("unsupported raw window handle for Windows capture guard (expected Win32 HWND)")]
    UnsupportedWindowHandle,

    /// `SetWindowDisplayAffinity` returned `0` (`FALSE`) even after applicable fallbacks.
    #[error(
        "SetWindowDisplayAffinity(affinity={affinity:#010x}) failed with Win32 error {win32_error}: {source}"
    )]
    Win32CallFailed {
        /// Requested `WDA_*` display-affinity constant.
        affinity: u32,
        /// Win32 `GetLastError()` code (or `0` if unavailable).
        win32_error: u32,
        /// Underlying OS error context.
        #[source]
        source: std::io::Error,
    },
}

/// Applies Streamer Mode window capture protection (`WDA_EXCLUDEFROMCAPTURE` / `WDA_NONE`) to
/// `raw_handle`.
///
/// On Windows 10 builds prior to version 2004, `WDA_EXCLUDEFROMCAPTURE` (`0x0000_0011`) fails
/// with `ERROR_INVALID_PARAMETER` (`87`); this boundary automatically falls back to
/// `WDA_MONITOR` (`0x0000_0001`) so the captured region appears black instead of leaking chat
/// content. On non-Windows targets this returns `Ok(())` cleanly as a safe no-op.
///
/// # Errors
///
/// Returns [`CaptureGuardError::UnsupportedWindowHandle`] if a non-`Win32` `RawWindowHandle` is
/// passed on Windows, or [`CaptureGuardError::Win32CallFailed`] if the Win32 API rejects the
/// handle (for example, an invalid or cross-process `HWND`).
pub fn set_window_capture_protection(
    raw_handle: RawWindowHandle,
    mode: CaptureProtectionMode,
) -> Result<(), CaptureGuardError> {
    #[cfg(windows)]
    {
        windows_impl::apply(raw_handle, mode)
    }

    #[cfg(not(windows))]
    {
        let _ = (raw_handle, mode);
        Ok(())
    }
}

#[cfg(any(windows, test))]
const fn should_fallback_to_monitor(
    mode: CaptureProtectionMode,
    win32_error: u32,
    invalid_parameter_code: u32,
) -> bool {
    matches!(mode, CaptureProtectionMode::ExcludeFromCapture)
        && win32_error == invalid_parameter_code
}

#[cfg(windows)]
mod windows_impl {
    use core::ffi::c_void;

    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, HWND};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
    };

    use super::{CaptureGuardError, CaptureProtectionMode, should_fallback_to_monitor};

    pub(super) fn apply(
        raw_handle: RawWindowHandle,
        mode: CaptureProtectionMode,
    ) -> Result<(), CaptureGuardError> {
        let RawWindowHandle::Win32(win32) = raw_handle else {
            return Err(CaptureGuardError::UnsupportedWindowHandle);
        };

        let hwnd_addr = usize::from_ne_bytes(win32.hwnd.get().to_ne_bytes());
        let hwnd: HWND = std::ptr::without_provenance_mut::<c_void>(hwnd_addr);

        match mode {
            CaptureProtectionMode::None => apply_affinity(hwnd, WDA_NONE),
            CaptureProtectionMode::ExcludeFromCapture => {
                match apply_affinity(hwnd, WDA_EXCLUDEFROMCAPTURE) {
                    Ok(()) => Ok(()),
                    Err(CaptureGuardError::Win32CallFailed { win32_error, .. })
                        if should_fallback_to_monitor(
                            mode,
                            win32_error,
                            ERROR_INVALID_PARAMETER,
                        ) =>
                    {
                        apply_affinity(hwnd, WDA_MONITOR)
                    }
                    Err(err) => Err(err),
                }
            }
        }
    }

    fn apply_affinity(hwnd: HWND, affinity: u32) -> Result<(), CaptureGuardError> {
        if call_set_window_display_affinity(hwnd, affinity) != 0 {
            return Ok(());
        }
        let source = std::io::Error::last_os_error();
        let win32_error = source
            .raw_os_error()
            .and_then(|code| u32::try_from(code).ok())
            .unwrap_or(0);
        Err(CaptureGuardError::Win32CallFailed {
            affinity,
            win32_error,
            source,
        })
    }

    #[expect(
        unsafe_code,
        reason = "Sole audited Win32 FFI call in workspace for Streamer Mode window affinity"
    )]
    fn call_set_window_display_affinity(hwnd: HWND, affinity: u32) -> i32 {
        // SAFETY: `hwnd` carries the non-zero `Win32WindowHandle::hwnd` value extracted from
        // `raw_window_handle::RawWindowHandle::Win32`, and `affinity` is one of the Win32
        // `WDA_*` constants (`WDA_NONE`, `WDA_MONITOR`, or `WDA_EXCLUDEFROMCAPTURE`). The
        // Windows kernel (`NtUserSetWindowDisplayAffinity`) validates handle existence and
        // same-process ownership before touching window state, returning `FALSE` (`0`) cleanly
        // without dereferencing user memory if invalid.
        unsafe { SetWindowDisplayAffinity(hwnd, affinity) }
    }
}

#[cfg(test)]
mod tests {
    use core::num::NonZeroIsize;
    #[cfg(windows)]
    use core::ptr::NonNull;

    #[cfg(windows)]
    use raw_window_handle::AppKitWindowHandle;
    use raw_window_handle::{RawWindowHandle, Win32WindowHandle};

    #[cfg(windows)]
    use super::CaptureGuardError;
    use super::{CaptureProtectionMode, set_window_capture_protection, should_fallback_to_monitor};

    #[test]
    fn default_mode_and_fallback_predicate_match_contract() {
        assert_eq!(
            CaptureProtectionMode::default(),
            CaptureProtectionMode::None
        );
        assert!(should_fallback_to_monitor(
            CaptureProtectionMode::ExcludeFromCapture,
            87,
            87
        ));
        assert!(!should_fallback_to_monitor(
            CaptureProtectionMode::ExcludeFromCapture,
            1400,
            87
        ));
        assert!(!should_fallback_to_monitor(
            CaptureProtectionMode::None,
            87,
            87
        ));
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_non_win32_handle_and_invalid_synthetic_hwnd_cleanly() {
        let appkit = AppKitWindowHandle::new(NonNull::dangling());
        let unsupported = set_window_capture_protection(
            RawWindowHandle::AppKit(appkit),
            CaptureProtectionMode::ExcludeFromCapture,
        );
        assert!(matches!(
            unsupported,
            Err(CaptureGuardError::UnsupportedWindowHandle)
        ));

        let invalid_hwnd = Win32WindowHandle::new(
            NonZeroIsize::new(1).expect("non-zero synthetic Win32 HWND value"),
        );
        let err = set_window_capture_protection(
            RawWindowHandle::Win32(invalid_hwnd),
            CaptureProtectionMode::ExcludeFromCapture,
        )
        .expect_err("synthetic invalid HWND must fail cleanly without crashing");
        assert!(matches!(
            err,
            CaptureGuardError::Win32CallFailed {
                affinity: 0x0000_0011,
                win32_error,
                ..
            } if win32_error != 0
        ));

        let err_none = set_window_capture_protection(
            RawWindowHandle::Win32(invalid_hwnd),
            CaptureProtectionMode::None,
        )
        .expect_err("synthetic invalid HWND with WDA_NONE must fail cleanly");
        assert!(matches!(
            err_none,
            CaptureGuardError::Win32CallFailed {
                affinity: 0,
                win32_error,
                ..
            } if win32_error != 0
        ));
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_is_safe_noop() {
        let synthetic = Win32WindowHandle::new(NonZeroIsize::new(1).expect("non-zero synthetic"));
        assert!(
            set_window_capture_protection(
                RawWindowHandle::Win32(synthetic),
                CaptureProtectionMode::ExcludeFromCapture,
            )
            .is_ok()
        );
    }
}
