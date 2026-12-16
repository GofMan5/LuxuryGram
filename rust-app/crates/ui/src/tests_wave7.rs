//! Wave 7 regression tests covering 1:1 `tdesktop` intro onboarding stages (`QR`, `Phone`,
//! `OTP`, `2FA`, `BotToken`), Russian localized input placeholders, long wrapped error toasts,
//! and pre-login Proxy settings overlay rendering.

use std::sync::Arc;

use compact_str::CompactString;
use gpui::{Focusable as _, TestApp};
use luxurygram_domain::AuthState;
use luxurygram_domain::settings::ThemePreset;
use luxurygram_l10n::Locale;

use crate::components::widgets::render_qr_matrix;
use crate::state::{ActiveOverlay, ControlCenterTab, OnboardingMode, QrMatrixCache, ToastSeverity};
use crate::theme::LuxuryTheme;
use crate::{LuxuryGramShell, UiBridge};

#[test]
fn wave7_tdesktop_intro_stages_ru_placeholders_and_long_toast_render_cleanly() {
    let mut snap = luxurygram_domain::UiSnapshot::default();
    snap.control_center.settings.locale_code = CompactString::const_new("ru");
    snap.control_center.settings.theme_preset = ThemePreset::ClassicDark;
    snap.auth = AuthState::LoggedOut;

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(snap.clone());
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    let bridge_ref = window.read(|shell, cx| {
        assert_eq!(shell.state.locale, Locale::Ru);
        assert_eq!(shell.search_input.read(cx).placeholder(), "Поиск");
        assert_eq!(shell.composer_input.read(cx).placeholder(), "Сообщение...");
        assert_eq!(shell.phone_input.read(cx).placeholder(), "+7 999 000 00 00");
        assert_eq!(
            shell.state.overlay,
            ActiveOverlay::None,
            "initial onboarding starts with no modal overlay"
        );
        Arc::clone(&shell.bridge)
    });

    let qr = QrMatrixCache::build("tg://login?token=wave7-test-token").expect("QR matrix");
    let theme = LuxuryTheme::default();
    let _qr_view = render_qr_matrix(&qr, 188.0, &theme);

    let stages = [
        (
            AuthState::QrTokenPending {
                login_url: "tg://login?token=wave7-live-token".to_owned(),
                expires_at_unix: 1_900_000_000,
            },
            OnboardingMode::QrCode,
        ),
        (AuthState::AwaitingPhone, OnboardingMode::PhoneNumber),
        (
            AuthState::AwaitingCode {
                phone_masked: CompactString::const_new("+7 999 *** ** 00"),
                code_length: 5,
            },
            OnboardingMode::PhoneNumber,
        ),
        (
            AuthState::AwaitingPassword {
                hint: Some(CompactString::const_new("cloud-hint")),
            },
            OnboardingMode::PhoneNumber,
        ),
        (AuthState::LoggedOut, OnboardingMode::BotToken),
    ];

    for (auth_stage, mode) in stages {
        let mut next = snap.clone();
        next.auth = auth_stage;
        bridge_ref.store_snapshot(next);
        window.update(|shell, window, cx| {
            shell.state.onboarding_mode = mode;
            shell.state.inline_notice = Some(CompactString::const_new(
                "Telegram RPC 400: PHONE_NUMBER_INVALID — проверьте международный код и повторите",
            ));
            shell.state.push_toast(
                "Very long recoverable transport/RPC error message that must wrap cleanly inside 360px container without spilling past red borders",
                ToastSeverity::Error,
            );
            let fh = shell.phone_input.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            cx.notify();
        });
        window.draw();
    }

    // Verify pre-auth Control Center Network/Proxy modal renders cleanly above onboarding.
    window.update(|shell, _, cx| {
        shell.state.overlay = ActiveOverlay::ControlCenter(ControlCenterTab::Network);
        cx.notify();
    });
    window.draw();

    // Switch back to English and verify placeholders update automatically.
    let mut en_snap = snap;
    en_snap.control_center.settings.locale_code = CompactString::const_new("en");
    bridge_ref.store_snapshot(en_snap);
    window.draw();

    window.read(|shell, cx| {
        assert_eq!(shell.state.locale, Locale::En);
        assert_eq!(shell.search_input.read(cx).placeholder(), "Search");
        assert_eq!(
            shell.composer_input.read(cx).placeholder(),
            "Write a message..."
        );
        assert_eq!(shell.phone_input.read(cx).placeholder(), "+1 555 010 2030");
    });
}
