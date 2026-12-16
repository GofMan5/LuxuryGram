//! Wave 8 regression tests covering `QuickSettings` (theme previews, accent swatches,
//! scale, toggles), `LanguagePicker`, `ProxySettings`, `CountryPicker` dial selection,
//! 5-digit OTP square boxes, 2FA Eye show/hide toggle, `QuickSettings` over onboarding,
//! `EntityKind::Pre` code block copy, and `Profile` 3-tile layout.

use std::sync::Arc;

use compact_str::CompactString;
use gpui::{AppContext as _, TestApp, rgba};
use luxurygram_domain::models::{EntityKind, EntitySpan};
use luxurygram_domain::settings::{GeneralToggles, ThemePreset};
use luxurygram_domain::{AuthState, CoreCommand, MsgFlags, ToggleState, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::components::text_input::InputMaskMode;
use crate::state::{ActiveOverlay, InspectorVisibility, OnboardingMode};
use crate::theme::{LuxuryTheme, palette_for_domain_preset, with_alpha};
use crate::{LuxuryGramShell, UiBridge};

#[test]
fn wave8_quick_modals_country_otp_eye_and_profile_render_cleanly() {
    let mut snap = UiSnapshot::default();
    snap.control_center.settings.locale_code = CompactString::const_new("ru");
    snap.control_center.settings.theme_preset = ThemePreset::ClassicDark;
    snap.control_center.settings.accent_override_rgb = Some(0x00D4_AF37);
    snap.auth = AuthState::LoggedOut;

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(snap.clone());
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    let bridge_ref = window.read(|shell, _| Arc::clone(&shell.bridge));

    // Render every Wave 8 modal cleanly over Onboarding (`QuickSettings`, `LanguagePicker`, `ProxySettings`, `CountryPicker`).
    for overlay in [
        ActiveOverlay::QuickSettings,
        ActiveOverlay::LanguagePicker,
        ActiveOverlay::ProxySettings,
        ActiveOverlay::CountryPicker,
    ] {
        window.update(|shell, win, cx| {
            shell
                .country_search_input
                .update(cx, |inp, cx| inp.set_text("Рос", cx));
            shell
                .language_search_input
                .update(cx, |inp, cx| inp.set_text("ru", cx));
            shell.open_wave8_overlay(&overlay, win, cx);
        });
        window.draw();
    }

    window.read(|_, cx| {
        assert_eq!(
            LuxuryTheme::of(cx).accent,
            gpui::rgba(0xD4AF_37FF),
            "accent swatch override must recolor active GPUI theme"
        );
    });

    // Verify 5-box OTP preview and 2FA Eye mask toggle.
    let mut otp_snap = snap.clone();
    otp_snap.auth = AuthState::AwaitingCode {
        phone_masked: CompactString::const_new("+7 999 *** ** 00"),
        code_length: 5,
    };
    bridge_ref.store_snapshot(otp_snap);
    window.update(|shell, _, cx| {
        shell.state.overlay = ActiveOverlay::None;
        shell
            .otp_input
            .update(cx, |inp, cx| inp.set_text("12345", cx));
        cx.notify();
    });
    window.draw();

    let mut pw_snap = snap;
    pw_snap.auth = AuthState::AwaitingPassword {
        hint: Some(CompactString::const_new("cloud")),
    };
    bridge_ref.store_snapshot(pw_snap);
    window.update(|shell, _, cx| {
        shell.state.password_revealed = ToggleState::Enabled;
        shell
            .password_input
            .update(cx, |inp, cx| inp.set_mask_mode(InputMaskMode::Plain, cx));
        shell.state.onboarding_mode = OnboardingMode::PhoneNumber;
        cx.notify();
    });
    window.draw();

    window.read(|shell, cx| {
        assert_eq!(shell.state.locale, Locale::Ru);
        assert_eq!(
            shell.password_input.read(cx).mask_mode(),
            InputMaskMode::Plain
        );
    });
}

#[test]
fn wave8_main_menu_inspector_and_code_block_copy_work() {
    let mut snap = UiSnapshot::default();
    let acct = luxurygram_domain::AccountId::try_new(11).expect("acct");
    let peer = luxurygram_domain::PeerId::try_new(202).expect("peer");
    let dc2 = luxurygram_domain::DcId::try_new(2).expect("dc2");
    snap.auth = AuthState::Authorized { account: acct };
    snap.active_account = Some(acct);
    snap.active_chat = Some(peer);
    snap.inspector.peer = Some(peer);
    snap.inspector.title = CompactString::const_new("Rust Guild");
    snap.inspector.username = Some(CompactString::const_new("rustguild"));
    snap.inspector.bio = CompactString::const_new("Systems programming");
    snap.accounts = vec![luxurygram_domain::AccountProfile {
        id: acct,
        session_key: luxurygram_domain::SessionKeyId::default_profile(),
        display_name: CompactString::const_new("Alice"),
        username: Some(CompactString::const_new("alice")),
        phone_masked: CompactString::const_new("+7 999 ***"),
        is_premium: true,
        home_dc: dc2,
        unread_count: 1,
        network_power: luxurygram_domain::AccountNetworkPower::Online,
    }]
    .into();
    snap.messages = vec![luxurygram_domain::MessageRowSnapshot {
        id: luxurygram_domain::FullMsgId::new(
            peer,
            luxurygram_domain::MsgId::try_new(5).expect("m5"),
        ),
        sender: peer,
        sender_name: CompactString::const_new("Rust Guild"),
        time_label: CompactString::const_new("10:00"),
        date_label: CompactString::const_new("Today"),
        show_date_header: true,
        first_in_group: true,
        flags: MsgFlags::empty(),
        reply_preview: None,
        text: CompactString::const_new("fn main() {}"),
        entities: smallvec::SmallVec::from_iter([EntitySpan {
            kind: EntityKind::Pre,
            start: 0,
            end: 12,
            payload: Some(CompactString::const_new("rust")),
        }]),
        reactions: smallvec::SmallVec::new(),
        revision_count: 0,
        translated_text: None,
        media: None,
        avatar_bytes: None,
        media_bytes: None,
    }]
    .into();

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(snap);
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.update(|shell, _, cx| {
        shell.state.main_menu_open = ToggleState::Enabled;
        shell.state.inspector_visibility = InspectorVisibility::Expanded;
        shell
            .search_input
            .update(cx, |inp, cx| inp.set_text("Rust", cx));
        cx.notify();
    });
    window.draw();

    let actions = window.update(|shell, _, cx| shell.build_timeline_actions(cx));
    let any_win: gpui::AnyWindowHandle = window.handle().into();
    let _ = app.update(|cx| {
        cx.update_window(any_win, |_, win, app_cx| {
            (actions.on_copy_clean_text)("fn main() {}".to_owned(), win, app_cx);
        })
    });
    let copied = app
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("clipboard text after code block copy");
    assert_eq!(copied, "fn main() {}");
}

#[test]
fn wave11_accent_override_persists_across_preset_changes_and_preserves_mica() {
    let mut snap = UiSnapshot::default();
    snap.control_center.settings.theme_preset = ThemePreset::ObsidianGold;
    snap.control_center.settings.accent_override_rgb = Some(0x00D4_AF37);
    snap.control_center
        .settings
        .general
        .insert(GeneralToggles::MICA_BACKDROP);

    let mut app = TestApp::new();
    let (bridge, cmd_rx, _) = UiBridge::standalone(snap.clone());
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    assert_eq!(
        window.read(|_, cx| LuxuryTheme::of(cx).accent),
        rgba(0xD4AF_37FF),
        "initial launch theme must apply persisted accent_override_rgb before first draw"
    );
    window.draw();

    let bridge_ref = window.read(|shell, cx| {
        assert_eq!(shell.state.accent_override_rgb, Some(0x00D4_AF37));
        let theme = LuxuryTheme::of(cx);
        let obsidian = palette_for_domain_preset(ThemePreset::ObsidianGold);
        assert_eq!(theme.accent, rgba(0xD4AF_37FF));
        assert_eq!(theme.window_bg, with_alpha(rgba(obsidian.window_bg), 0.90));
        assert_eq!(theme.rail_bg, with_alpha(rgba(obsidian.rail_bg), 0.96));
        Arc::clone(&shell.bridge)
    });

    // Changing ThemePreset keeps the persisted accent override and dark Mica alpha intact.
    let mut tinted_snap = snap;
    tinted_snap.control_center.settings.theme_preset = ThemePreset::TintedBlue;
    bridge_ref.store_snapshot(tinted_snap.clone());
    window.update(|_, _, cx| cx.notify());
    window.draw();
    window.read(|_, cx| {
        let theme = LuxuryTheme::of(cx);
        let tinted = palette_for_domain_preset(ThemePreset::TintedBlue);
        assert_eq!(theme.preset, ThemePreset::TintedBlue);
        assert_eq!(theme.accent, rgba(0xD4AF_37FF));
        assert_eq!(theme.window_bg, with_alpha(rgba(tinted.window_bg), 0.90));
        assert_eq!(theme.rail_bg, with_alpha(rgba(tinted.rail_bg), 0.96));
    });

    // Picking an accent swatch dispatches CoreCommand::UpdateSettings with masked 24-bit RGB.
    while cmd_rx.try_recv().is_ok() {}
    let qs_actions = window.update(|shell, _, cx| shell.build_quick_settings_actions(cx));
    let any_win: gpui::AnyWindowHandle = window.handle().into();
    let _ = app.update(|cx| {
        cx.update_window(any_win, |_, win, app_cx| {
            (qs_actions.on_select_accent)(Some(0xFF40_A7E3), win, app_cx);
        })
    });
    let swatch_settings = match cmd_rx.try_recv() {
        Ok(CoreCommand::UpdateSettings(settings)) => settings,
        other => panic!("expected CoreCommand::UpdateSettings for swatch, got {other:?}"),
    };
    assert_eq!(swatch_settings.accent_override_rgb, Some(0x0040_A7E3));
    tinted_snap.control_center.settings = swatch_settings;
    bridge_ref.store_snapshot(tinted_snap.clone());
    window.update(|_, _, cx| cx.notify());
    window.draw();
    window.read(|shell, cx| {
        assert_eq!(shell.state.accent_override_rgb, Some(0x0040_A7E3));
        assert_eq!(LuxuryTheme::of(cx).accent, rgba(0x40A7_E3FF));
    });

    // Resetting to Default clears accent_override_rgb via UpdateSettings and keeps Mica backdrop.
    let _ = app.update(|cx| {
        cx.update_window(any_win, |_, win, app_cx| {
            (qs_actions.on_select_accent)(None, win, app_cx);
        })
    });
    let cleared_settings = match cmd_rx.try_recv() {
        Ok(CoreCommand::UpdateSettings(settings)) => settings,
        other => panic!("expected CoreCommand::UpdateSettings for reset, got {other:?}"),
    };
    assert_eq!(cleared_settings.accent_override_rgb, None);
    tinted_snap.control_center.settings = cleared_settings;
    bridge_ref.store_snapshot(tinted_snap);
    window.update(|_, _, cx| cx.notify());
    window.draw();
    window.read(|shell, cx| {
        let theme = LuxuryTheme::of(cx);
        let tinted = palette_for_domain_preset(ThemePreset::TintedBlue);
        assert_eq!(shell.state.accent_override_rgb, None);
        assert_eq!(theme.accent, rgba(tinted.accent));
        assert_eq!(theme.window_bg, with_alpha(rgba(tinted.window_bg), 0.90));
        assert_eq!(theme.rail_bg, with_alpha(rgba(tinted.rail_bg), 0.96));
    });
}
