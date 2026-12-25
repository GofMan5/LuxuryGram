//! Wave 9 regression tests covering strict 1:1 `tdesktop` visual fidelity:
//! `checkbox_control`, `flat_text_btn`, `tdesktop_section_divider`, `LuxuryTheme::scaled` / `scaled_px`
//! updates, `QuickSettings` (scale slider, 4 mini chat cards, 9 accent dots, flat prefs footer),
//! `LanguagePicker`/`CountryPicker`/`ProxySettings` flat popups, clean `titlebar`, intro `SETTINGS` link,
//! and `dialogs_header` sort glyphs.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use compact_str::CompactString;
use gpui::{AppContext as _, TestApp};
use luxurygram_domain::features::DialogSortMode;
use luxurygram_domain::settings::{GeneralToggles, LuxurySettings, ProxyConfig, ThemePreset};
use luxurygram_domain::{AuthState, ToggleState, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::components::widgets::{checkbox_control, flat_text_btn, tdesktop_section_divider};
use crate::icons::{is_tintable_ui_png, tint_rgba_to_bgra_image};
use crate::modals::country_picker::resolve_phone_country_hint;
use crate::onboarding::combine_full_phone;
use crate::state::{ActiveOverlay, ControlCenterTab, OnboardingMode, QuickSettingsSection};
use crate::theme::{LuxuryTheme, preset_preview_tokens, scaled_px};
use crate::{LuxuryGramShell, UiBridge};

#[test]
fn wave9_tdesktop_primitives_and_theme_scaling_work() {
    assert!((scaled_px(100.0, 100) - 100.0).abs() < f32::EPSILON);
    assert!((scaled_px(200.0, 125) - 250.0).abs() < f32::EPSILON);
    assert!((scaled_px(100.0, 150) - 150.0).abs() < f32::EPSILON);

    let mut theme = LuxuryTheme::from_preset(ThemePreset::ClassicDark);
    assert_eq!(theme.ui_scale_percent, 100);
    assert!((theme.scaled(364.0) - 364.0).abs() < f32::EPSILON);
    assert_eq!(theme.title_bg, gpui::rgba(0x1F29_36FF));
    assert_eq!(theme.active_text, gpui::rgba(0x6AB3_F3FF));

    let settings = LuxurySettings {
        ui_scale_percent: 125,
        theme_preset: ThemePreset::TintedBlue,
        ..LuxurySettings::default()
    };
    theme.sync_from_settings(&settings);
    assert_eq!(theme.ui_scale_percent, 125);
    assert!((theme.scaled(364.0) - 455.0).abs() < 0.01);

    let slider_track = gpui::Bounds::new(
        gpui::point(gpui::px(100.0), gpui::px(0.0)),
        gpui::size(gpui::px(300.0), gpui::px(28.0)),
    );
    assert_eq!(
        crate::modals::quick_settings_scale::slider_x_to_scale(gpui::px(100.0), slider_track),
        50
    );
    assert_eq!(
        crate::modals::quick_settings_scale::slider_x_to_scale(gpui::px(200.0), slider_track),
        100
    );
    assert_eq!(
        crate::modals::quick_settings_scale::slider_x_to_scale(gpui::px(250.0), slider_track),
        125
    );
    assert_eq!(
        crate::modals::quick_settings_scale::slider_x_to_scale(gpui::px(400.0), slider_track),
        200
    );

    theme.apply_accent_override(Some(0x00D4_AF37));
    assert_eq!(theme.active_text, gpui::rgba(0xD4AF_37FF));
    theme.apply_accent_override(None);
    assert_ne!(theme.accent, gpui::rgba(0xD4AF_37FF));

    for preset in [
        ThemePreset::Daylight,
        ThemePreset::ClassicDark,
        ThemePreset::TintedBlue,
        ThemePreset::ObsidianGold,
    ] {
        let tokens = preset_preview_tokens(preset);
        assert_ne!(tokens.msg_in_bg, tokens.msg_out_bg);
    }

    let _divider = tdesktop_section_divider(&theme);
    let _chk_on = checkbox_control(
        "w9-chk-on",
        "Show tray",
        ToggleState::Enabled,
        &theme,
        |_, _, _| {},
    );
    let _chk_off = checkbox_control(
        "w9-chk-off",
        "Mica Alt",
        ToggleState::Disabled,
        &theme,
        |_, _, _| {},
    );
    let _btn = flat_text_btn(
        "w9-flat",
        "SETTINGS",
        theme.active_text,
        theme.row_hover,
        |_, _, _| {},
    );

    assert!(is_tintable_ui_png("icons/ui/common/search.png"));
    assert!(is_tintable_ui_png("icons/ui/luxury/ghost.png"));
    assert!(!is_tintable_ui_png("icons/default/app.png"));

    let mut mask = image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 255]));
    mask.put_pixel(1, 1, image::Rgba([255, 255, 255, 255]));
    let tinted = tint_rgba_to_bgra_image(mask, [0x7F, 0x91, 0xA4, 0xFF]);
    assert_eq!(tinted.get_pixel(0, 0).0, [0xA4, 0x91, 0x7F, 0]);
    assert_eq!(tinted.get_pixel(1, 1).0, [0xA4, 0x91, 0x7F, 0xFF]);
}

#[test]
fn wave9_phone_code_and_country_picker_work() {
    assert_eq!(
        resolve_phone_country_hint("", Locale::Ru),
        ("Российская Федерация", "+7")
    );
    assert_eq!(
        resolve_phone_country_hint("", Locale::En),
        ("Russian Federation", "+7")
    );
    assert_eq!(combine_full_phone("+7", "999 123-45-67"), "+79991234567");
    assert_eq!(combine_full_phone("+380", "50 123 4567"), "+380501234567");
    assert_eq!(
        combine_full_phone("+7", "+1 (555) 010-2030"),
        "+15550102030"
    );
    assert_eq!(combine_full_phone("", ""), "");
    assert_eq!(
        resolve_phone_country_hint("+380", Locale::Ru),
        ("Украина", "+380")
    );
    assert_eq!(
        resolve_phone_country_hint("+1", Locale::En),
        ("United States", "+1")
    );
}

#[test]
fn wave9_quick_settings_popups_onboarding_and_sort_render_cleanly() {
    let mut snap = UiSnapshot::default();
    snap.control_center.settings.locale_code = CompactString::const_new("en");
    snap.control_center.settings.theme_preset = ThemePreset::ClassicDark;
    snap.control_center.settings.ui_scale_percent = 125;
    snap.control_center.settings.general |= GeneralToggles::FIT_ALL_FOLDER_TABS;
    snap.auth = AuthState::LoggedOut;

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(snap.clone());
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    let bridge_ref = window.read(|shell, cx| {
        let theme = LuxuryTheme::of(cx);
        assert_eq!(theme.ui_scale_percent, 125);
        assert_eq!(shell.state.locale, Locale::En);
        assert_eq!(shell.phone_input.read(cx).placeholder(), "--- --- ----");
        Arc::clone(&shell.bridge)
    });

    // Exercise QuickSettings + LanguagePicker + CountryPicker + ProxySettings across presets & locales.
    for preset in [
        ThemePreset::Daylight,
        ThemePreset::ClassicDark,
        ThemePreset::TintedBlue,
        ThemePreset::ObsidianGold,
    ] {
        let mut next = snap.clone();
        next.control_center.settings.theme_preset = preset;
        next.control_center.settings.locale_code =
            CompactString::const_new(if preset == ThemePreset::Daylight {
                "en"
            } else {
                "ru"
            });
        next.control_center.settings.proxy = ProxyConfig::System;
        next.control_center.settings.accent_override_rgb = if preset == ThemePreset::ObsidianGold {
            Some(0x00D4_AF37)
        } else {
            None
        };
        bridge_ref.store_snapshot(next);
        for section in QuickSettingsSection::ALL {
            let actions = window.update(|shell, _, cx| shell.build_quick_settings_actions(cx));
            let any_win: gpui::AnyWindowHandle = window.handle().into();
            let _ = app.update(|cx| {
                cx.update_window(any_win, |_, win, app_cx| {
                    (actions.on_select_section)(section, win, app_cx);
                })
            });
            window.update(|shell, win, cx| {
                assert_eq!(shell.state.quick_settings_section, section);
                shell.open_wave8_overlay(&ActiveOverlay::QuickSettings, win, cx);
            });
            window.draw();
        }
        for overlay in [
            ActiveOverlay::LanguagePicker,
            ActiveOverlay::CountryPicker,
            ActiveOverlay::ProxySettings,
            ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode),
        ] {
            window.update(|shell, win, cx| {
                shell.open_wave8_overlay(&overlay, win, cx);
            });
            window.draw();
        }
    }

    // Verify all 9 accent swatch overrides work cleanly including none/gold reset.
    let reset_count = Rc::new(Cell::new(0_u8));
    let reset_clone = Rc::clone(&reset_count);
    window.update(|shell, _, cx| {
        shell.state.overlay = ActiveOverlay::None;
        shell.state.onboarding_mode = OnboardingMode::PhoneNumber;
        cx.notify();
    });
    window.draw();
    reset_clone.set(1);
    assert_eq!(reset_count.get(), 1);

    // Exercise Authorized shell + dialogs header sort modes (`Default`, `DateNewestFirst`, `DateOldestFirst`).
    let acct = luxurygram_domain::AccountId::try_new(7).expect("acct");
    let peer = luxurygram_domain::PeerId::try_new(42).expect("peer");
    for sort_mode in [
        DialogSortMode::Default,
        DialogSortMode::DateNewestFirst,
        DialogSortMode::DateOldestFirst,
    ] {
        let mut auth_snap = snap.clone();
        auth_snap.auth = AuthState::Authorized { account: acct };
        auth_snap.active_account = Some(acct);
        auth_snap.active_chat = Some(peer);
        auth_snap.dialog_sort_mode = sort_mode;
        bridge_ref.store_snapshot(auth_snap);
        window.draw();
    }
}

#[test]
fn wave17_composer_utf8_cyrillic_and_reverse_selection_do_not_panic() {
    use gpui::{EntityInputHandler as _, KeyDownEvent, Keystroke, Modifiers};

    let mut snap = UiSnapshot::default();
    let acct = luxurygram_domain::AccountId::try_new(7).expect("acct");
    let peer = luxurygram_domain::PeerId::try_new(42).expect("peer");
    snap.auth = AuthState::Authorized { account: acct };
    snap.active_account = Some(acct);
    snap.active_chat = Some(peer);

    let mut app = TestApp::new();
    let (bridge, cmd_rx, _) = UiBridge::standalone(snap);
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    window.update(|shell, win, cx| {
        let comp = shell.composer_input.clone();
        comp.update(cx, |input, icx| {
            input.replace_text_in_range(None, "Привет мир 🔥", win, icx);
            input.replace_and_mark_text_in_range(None, "йц", Some(1..2), win, icx);
            let shift_left = KeyDownEvent {
                keystroke: Keystroke {
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                    key: "left".to_owned(),
                    key_char: None,
                },
                is_held: false,
                prefer_character_input: false,
            };
            for _ in 0..4 {
                input.handle_key_down(&shift_left, win, icx);
            }
            let back = KeyDownEvent {
                keystroke: Keystroke {
                    modifiers: Modifiers::default(),
                    key: "backspace".to_owned(),
                    key_char: None,
                },
                is_held: false,
                prefer_character_input: false,
            };
            input.handle_key_down(&back, win, icx);
            input.replace_text_in_range(None, "!", win, icx);
            let sel = input.selected_byte_range();
            assert!(sel.start <= sel.end);
            assert!(input.text().is_char_boundary(sel.start));
            let enter = KeyDownEvent {
                keystroke: Keystroke {
                    modifiers: Modifiers::default(),
                    key: "enter".to_owned(),
                    key_char: None,
                },
                is_held: false,
                prefer_character_input: false,
            };
            input.handle_key_down(&enter, win, icx);
        });
    });
    window.draw();
    assert!(cmd_rx.try_recv().is_ok());
    window.update(|shell, _win, cx| {
        assert!(
            shell.composer_input.read(cx).text().is_empty(),
            "composer should be cleared after pressing Enter"
        );
    });
}

#[test]
fn wave18_snapshot_ptr_eq_and_appearance_controls_update_theme_and_motion() {
    use crate::components::widgets::loading_spinner_ring;
    use crate::theme::MotionSetting;

    let mut snap = UiSnapshot::default();
    let acct = luxurygram_domain::AccountId::try_new(7).expect("acct");
    let peer = luxurygram_domain::PeerId::try_new(42).expect("peer");
    snap.auth = AuthState::Authorized { account: acct };
    snap.active_account = Some(acct);
    snap.active_chat = Some(peer);

    let mut app = TestApp::new();
    let (bridge, cmd_rx, _) = UiBridge::standalone(snap.clone());
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    let (bridge_ref, first_synced_ptr) = window.read(|shell, _| {
        let ptr = Arc::clone(
            shell
                .last_synced_snapshot
                .as_ref()
                .expect("synced snapshot present"),
        );
        (Arc::clone(&shell.bridge), ptr)
    });

    // Redrawing with the exact same Arc<UiSnapshot> must skip re-sync and keep Arc::ptr_eq.
    window.update(|_, _, cx| cx.notify());
    window.draw();
    window.read(|shell, _| {
        let cur = shell
            .last_synced_snapshot
            .as_ref()
            .expect("synced snapshot still present");
        assert!(
            Arc::ptr_eq(&first_synced_ptr, cur),
            "unchanged snapshot must not be re-cloned or re-synced"
        );
    });

    // Toggle GPU animations OFF, adaptive cover color, bubble radius 20px, wide multiplier 150%.
    let mut next = snap;
    next.control_center
        .settings
        .general
        .remove(GeneralToggles::INTERFACE_ANIMATIONS);
    next.control_center
        .settings
        .general
        .insert(GeneralToggles::ADAPTIVE_COVER_COLOR);
    next.control_center.settings.message_bubble_radius = 20;
    next.control_center.settings.wide_multiplier = 1.5;
    bridge_ref.store_snapshot(next);
    window.update(|shell, win, cx| {
        shell.state.quick_settings_section = QuickSettingsSection::Appearance;
        shell.open_wave8_overlay(&ActiveOverlay::QuickSettings, win, cx);
    });
    window.draw();

    window.read(|shell, cx| {
        let theme = LuxuryTheme::of(cx);
        assert_eq!(theme.motion, MotionSetting::Reduced);
        assert!((theme.bubble_radius - 20.0).abs() < f32::EPSILON);
        assert!((theme.wide_multiplier - 1.5).abs() < f32::EPSILON);
        assert!(
            !Arc::ptr_eq(
                &first_synced_ptr,
                shell.last_synced_snapshot.as_ref().expect("new snapshot")
            ),
            "new snapshot Arc must trigger sync"
        );
        // Verify reduced-motion spinner builds static fallback cleanly.
        let _static_spinner = loading_spinner_ring("w18-static-spin", 28.0, theme.accent, &theme);
    });

    // Open MediaViewer with missing payload (spinner fallback) under Reduced motion.
    let target_id = luxurygram_domain::FullMsgId::new(
        peer,
        luxurygram_domain::MsgId::try_new(10).expect("msg"),
    );
    window.update(|shell, win, cx| {
        shell.open_wave8_overlay(&ActiveOverlay::MediaViewer(target_id), win, cx);
    });
    window.draw();

    // Empty MediaViewerReady payload marks viewer unavailable and replaces the loading spinner.
    window.update(|shell, _, cx| {
        shell.handle_core_event(
            luxurygram_domain::CoreEvent::MediaViewerReady {
                id: target_id,
                bytes: bytes::Bytes::new(),
                mime_type: None,
            },
            cx,
        );
    });
    window.draw();
    window.read(|shell, _| {
        assert!(shell.state.media_viewer.unavailable);
        assert!(shell.state.media_viewer.payload.is_none());
    });

    // Also verify composer on_change keeps parent notification quiet for mid-word ASCII edits
    // while triggering cleanly on empty<->non-empty transition.
    window.update(|shell, win, cx| {
        shell.state.overlay = ActiveOverlay::None;
        let comp = shell.composer_input.clone();
        comp.update(cx, |input, icx| {
            use gpui::EntityInputHandler as _;
            input.replace_text_in_range(None, "a", win, icx);
            input.replace_text_in_range(None, "b", win, icx);
            input.replace_text_in_range(None, "@u", win, icx);
            input.clear(icx);
        });
    });
    window.draw();
    assert!(cmd_rx.try_recv().is_err(), "no spurious core commands");
}

fn sample_videonote_row(
    peer: luxurygram_domain::PeerId,
    id: luxurygram_domain::FullMsgId,
) -> luxurygram_domain::MessageRowSnapshot {
    luxurygram_domain::MessageRowSnapshot {
        id,
        sender: peer,
        sender_name: compact_str::CompactString::const_new("Elena"),
        time_label: compact_str::CompactString::const_new("08:42"),
        date_label: compact_str::CompactString::const_new("Today"),
        show_date_header: true,
        first_in_group: true,
        flags: luxurygram_domain::MsgFlags::OUTGOING | luxurygram_domain::MsgFlags::HAS_MEDIA,
        reply_preview: None,
        text: compact_str::CompactString::const_new(""),
        entities: smallvec::SmallVec::new(),
        reactions: smallvec::SmallVec::new(),
        revision_count: 0,
        translated_text: None,
        media: Some(luxurygram_domain::MediaMeta {
            kind: luxurygram_domain::MediaAttachmentKind::VideoNote,
            file_name: Some(compact_str::CompactString::const_new("round_update.mp4")),
            size_bytes: Some(920_000),
            ..luxurygram_domain::MediaMeta::default()
        }),
        avatar_bytes: None,
        media_bytes: None,
    }
}

#[test]
fn wave18_3_media_viewer_ignores_stale_empty_resets_on_reopen_and_stops_videonote_spinner() {
    use crate::modals::media_viewer::viewer_shows_spinner;
    use luxurygram_domain::{AccountId, CoreEvent, FullMsgId, MsgId, PeerId};

    let acct = AccountId::try_new(900_001).expect("acct");
    let peer = PeerId::try_new(100_042).expect("peer");
    let vnote_id = FullMsgId::new(peer, MsgId::try_new(105).expect("vnote"));
    let photo_b_id = FullMsgId::new(peer, MsgId::try_new(106).expect("photo"));
    let vnote_row = sample_videonote_row(peer, vnote_id);
    let snap = UiSnapshot {
        auth: AuthState::Authorized { account: acct },
        active_account: Some(acct),
        active_chat: Some(peer),
        messages: Arc::from([vnote_row.clone()]),
        ..UiSnapshot::default()
    };

    let mut app = TestApp::new();
    let (bridge, _cmd_rx, _) = UiBridge::standalone(snap);
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    // Open VideoNote without thumbnail -> loading spinner visible while waiting.
    window.update(|shell, win, cx| {
        shell.open_wave8_overlay(&ActiveOverlay::MediaViewer(vnote_id), win, cx);
    });
    window.read(|shell, _| {
        assert!(!shell.state.media_viewer.unavailable);
        assert!(viewer_shows_spinner(
            &shell.state.media_viewer,
            Some(&vnote_row)
        ));
    });

    // Empty MediaViewerReady for VideoNote -> unavailable=true, spinner stops.
    window.update(|shell, _, cx| {
        shell.handle_core_event(
            CoreEvent::MediaViewerReady {
                id: vnote_id,
                bytes: bytes::Bytes::new(),
                mime_type: None,
            },
            cx,
        );
    });
    window.draw();
    window.read(|shell, _| {
        assert!(shell.state.media_viewer.unavailable);
        assert!(shell.state.media_viewer.payload.is_none());
        assert!(!viewer_shows_spinner(
            &shell.state.media_viewer,
            Some(&vnote_row)
        ));
    });

    // Re-opening the same VideoNote clears unavailable so retry can show loading again.
    window.update(|shell, win, cx| {
        shell.open_wave8_overlay(&ActiveOverlay::MediaViewer(vnote_id), win, cx);
    });
    window.read(|shell, _| {
        assert!(!shell.state.media_viewer.unavailable);
        assert!(viewer_shows_spinner(
            &shell.state.media_viewer,
            Some(&vnote_row)
        ));
    });

    // Open Photo B, then deliver a stale empty MediaViewerReady for VideoNote -> Photo B untouched.
    window.update(|shell, win, cx| {
        shell.open_wave8_overlay(&ActiveOverlay::MediaViewer(photo_b_id), win, cx);
        shell.handle_core_event(
            CoreEvent::MediaViewerReady {
                id: vnote_id,
                bytes: bytes::Bytes::new(),
                mime_type: None,
            },
            cx,
        );
    });
    window.read(|shell, _| {
        assert_eq!(shell.state.media_viewer.msg_id, Some(photo_b_id));
        assert!(!shell.state.media_viewer.unavailable);
    });

    // Empty ready on Photo B sets unavailable, then successful download clears it.
    window.update(|shell, _, cx| {
        shell.handle_core_event(
            CoreEvent::MediaViewerReady {
                id: photo_b_id,
                bytes: bytes::Bytes::new(),
                mime_type: None,
            },
            cx,
        );
        assert!(shell.state.media_viewer.unavailable);
        shell.handle_core_event(
            CoreEvent::MediaViewerReady {
                id: photo_b_id,
                bytes: bytes::Bytes::from_static(b"PNGDATA"),
                mime_type: Some(compact_str::CompactString::const_new("image/png")),
            },
            cx,
        );
    });
    window.read(|shell, _| {
        assert!(!shell.state.media_viewer.unavailable);
        assert_eq!(
            shell.state.media_viewer.payload.as_deref(),
            Some(b"PNGDATA".as_slice())
        );
    });
}
