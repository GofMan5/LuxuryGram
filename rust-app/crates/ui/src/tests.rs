//! Focused unit and GPUI `TestApp` UI verification tests for `luxurygram-ui`.

use compact_str::CompactString;
use gpui::{
    AppContext as _, BorrowAppContext as _, Bounds, EntityInputHandler as _, TestApp,
    VisualContext as _, point, px, size,
};
use luxurygram_design_tokens::argb_to_rgba;
use luxurygram_domain::models::{
    AccountNetworkPower, AccountProfile, AuthState, DialogFilterFlags, FolderIcon, FolderSpec,
};
use luxurygram_domain::settings::{GhostFlags, LuxurySettings, MsgFlags, SpyToggles, ThemePreset};
use luxurygram_domain::{
    AccountId, ConnectionPhase, CoreCommand, CoreEvent, DcId, DialogRowFlags, DialogRowSnapshot,
    FullMsgId, MessageRowSnapshot, MsgId, PeerId, SessionKeyId, TopicId, UiSnapshot,
};
use luxurygram_l10n::Locale;
use smallvec::SmallVec;

use crate::command_palette::{collect_palette_entries, next_theme_preset};
use crate::components::text_input::{
    InputLineMode, InputMaskMode, LuxuryTextInput, SecretStrengthLevel, assess_secret_strength,
};
use crate::state::{
    ActiveOverlay, ControlCenterTab, InspectorTab, InspectorVisibility, QrMatrixCache,
};
use crate::theme::{LuxuryTheme, peer_identity_color};
use crate::{LuxuryGramShell, ToastSeverity, UiBridge, UiWorkspaceState, launch_window_options};

fn sample_authorized_snapshot() -> UiSnapshot {
    let acct_id = AccountId::try_new(42).expect("positive account id");
    let peer = PeerId::try_new(1001).expect("non-zero peer id");
    let dc2 = DcId::try_new(2).expect("valid DC 2");

    let mut snap = UiSnapshot {
        generation: 7,
        auth: AuthState::Authorized { account: acct_id },
        active_account: Some(acct_id),
        connection: ConnectionPhase::Connected {
            via_websocket: true,
            dc_id: dc2,
            rtt_ms: 28,
        },
        accounts: vec![AccountProfile {
            id: acct_id,
            session_key: SessionKeyId::default_profile(),
            display_name: CompactString::const_new("Alice Luxury"),
            username: Some(CompactString::const_new("alicelux")),
            phone_masked: CompactString::const_new("+1 *** **42"),
            is_premium: true,
            home_dc: dc2,
            unread_count: 3,
            network_power: AccountNetworkPower::Online,
        }]
        .into(),
        folders: vec![FolderSpec {
            id: 0,
            title: CompactString::const_new("All"),
            icon: FolderIcon::All,
            unread_count: 3,
            has_unmuted_unread: true,
            flags: DialogFilterFlags::empty(),
            pinned_peers: Vec::new(),
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
            color_id: None,
        }]
        .into(),
        dialogs: vec![DialogRowSnapshot {
            peer,
            topic: TopicId::NONE,
            title: CompactString::const_new("Luxury Design"),
            preview: CompactString::const_new("Anti-Recall active"),
            time_label: CompactString::const_new("14:22"),
            unread_count: 3,
            unread_mentions: 1,
            flags: DialogRowFlags::PINNED | DialogRowFlags::ONLINE | DialogRowFlags::WATCHED,
            action_label: None,
            status_label: CompactString::const_new("online"),
            folder_tags: SmallVec::new(),
            avatar_bytes: None,
        }]
        .into(),
        active_chat: Some(peer),
        active_topic: TopicId::NONE,
        messages: sample_authorized_messages(peer).into(),
        ..UiSnapshot::default()
    };
    snap.inspector.peer = Some(peer);
    snap.inspector.title = CompactString::const_new("Luxury Design");
    snap.inspector.formatted_peer_id = Some(CompactString::const_new("1001"));
    snap.control_center.effective_ghost = GhostFlags::SUPPRESS_READ_MESSAGES;
    snap.control_center.settings.spy |= SpyToggles::SEMI_TRANSPARENT_DELETED;
    snap
}

fn sample_authorized_messages(peer: PeerId) -> Vec<MessageRowSnapshot> {
    vec![
        MessageRowSnapshot {
            id: FullMsgId::new(peer, MsgId::try_new(10).expect("msg id 10")),
            sender: peer,
            sender_name: CompactString::const_new("Luxury Design"),
            time_label: CompactString::const_new("14:20"),
            date_label: CompactString::const_new("Today"),
            show_date_header: true,
            first_in_group: true,
            flags: MsgFlags::PINNED | MsgFlags::EDITED,
            reply_preview: None,
            text: CompactString::const_new(
                "Line one\nLine two with https://example.com?utm_source=x",
            ),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            revision_count: 2,
            translated_text: None,
            media: None,
            avatar_bytes: None,
            media_bytes: None,
        },
        MessageRowSnapshot {
            id: FullMsgId::new(peer, MsgId::try_new(11).expect("msg id 11")),
            sender: PeerId::try_new(42).expect("sender peer 42"),
            sender_name: CompactString::const_new("Alice Luxury"),
            time_label: CompactString::const_new("14:22"),
            date_label: CompactString::const_new("Today"),
            show_date_header: false,
            first_in_group: true,
            flags: MsgFlags::OUTGOING | MsgFlags::DELETED | MsgFlags::SILENT,
            reply_preview: Some(CompactString::const_new("Line one")),
            text: CompactString::const_new("Preserved locally via Anti-Recall"),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            revision_count: 0,
            translated_text: Some(CompactString::const_new("Сохранено локально")),
            media: None,
            avatar_bytes: None,
            media_bytes: None,
        },
    ]
}

#[test]
fn theme_presets_and_tdesktop_theme_overrides_work() {
    let mut theme = LuxuryTheme::from_preset(ThemePreset::ObsidianGold);
    assert!(
        theme.is_dark(),
        "Obsidian Gold preset must resolve to dark theme tone"
    );
    assert!(
        theme.primary_text_contrast() > 7.0,
        "Obsidian Gold text contrast should satisfy WCAG AAA (> 7.0)"
    );

    let applied = theme
        .apply_tdesktop_theme("// comment\nwindowBg: #FF112233;\nmsgOutBg: #445566;\n")
        .expect("valid .tdesktop-theme snippet must parse cleanly");
    assert_eq!(applied, 2, "two recognized palette tokens should override");
    assert_eq!(
        theme.tokens.window_bg,
        argb_to_rgba(0xFF11_2233),
        "windowBg must convert #AARRGGBB -> 0xRRGGBBAA via argb_to_rgba"
    );
    assert_eq!(
        theme.tokens.msg_out_bg, 0x4455_66FF,
        "6-digit #RRGGBB must append opaque alpha 0xFF"
    );

    let invalid = theme.apply_tdesktop_theme("broken_without_colon");
    assert!(invalid.is_err(), "malformed line without `;` must error");

    let daylight = LuxuryTheme::from_preset(ThemePreset::Daylight);
    assert!(
        !daylight.is_dark(),
        "Daylight preset must resolve to light theme tone"
    );
    let _ = peer_identity_color(123_456);
    assert_eq!(
        next_theme_preset(ThemePreset::Daylight),
        ThemePreset::ObsidianGold,
        "theme cycling must wrap cleanly back to ObsidianGold"
    );
}

#[test]
fn lock_free_bridge_and_qr_memoization_behave_cleanly() {
    let initial = UiSnapshot {
        auth: AuthState::QrTokenPending {
            login_url: "tg://login?token=AQIDBAUGBwg".to_owned(),
            expires_at_unix: 1_900_000_000,
        },
        ..UiSnapshot::default()
    };

    let (bridge, cmd_rx, event_tx) = UiBridge::standalone(initial);
    let mut ws = UiWorkspaceState::default();
    ws.sync_from_snapshot(&bridge.snapshot());
    let qr_first = ws.qr_cache.as_ref().expect("QR matrix must build once");
    assert!(
        qr_first.width >= 21 && qr_first.modules.len() == qr_first.width * qr_first.width,
        "QR code matrix dimensions must be square and >= 21 modules"
    );

    bridge.dispatch(CoreCommand::StartQrLogin);
    let received = cmd_rx.try_recv().expect("queued StartQrLogin must arrive");
    assert_eq!(
        received,
        CoreCommand::StartQrLogin,
        "bridge must forward StartQrLogin faithfully"
    );

    event_tx
        .send(CoreEvent::Toast {
            message: CompactString::const_new("Synced"),
        })
        .expect("bounded event channel accepts toast");
    assert_eq!(
        bridge.drain_pending_events().len(),
        1,
        "one pending CoreEvent must be drained"
    );

    let strength = assess_secret_strength("ghbdtn12");
    assert!(
        strength.keyboard_translit_hit.is_some(),
        "`ghbdtn12` should detect Latin-keyboard Russian word via zxcvbn-translit"
    );
    assert_ne!(
        strength.level,
        SecretStrengthLevel::Strong,
        "transliterated weak dictionary word must not score Strong"
    );
    assert!(
        QrMatrixCache::build("tg://login?token=test").is_ok(),
        "QrMatrixCache::build succeeds for valid login URL"
    );
}

fn assert_ime_text_input_behavior(
    input: &mut LuxuryTextInput,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<'_, LuxuryTextInput>,
) {
    input.replace_text_in_range(None, "Hi 🌍", window, cx);
    assert_eq!(
        input.text(),
        "Hi 🌍",
        "UTF-8 body must match inserted emoji"
    );
    let sel = input
        .selected_text_range(false, window, cx)
        .expect("selection range must exist");
    assert_eq!(
        sel.range,
        5..5,
        "UTF-16 cursor offset must account for surrogate pair"
    );

    input.replace_and_mark_text_in_range(None, "かな", Some(0..2), window, cx);
    assert!(
        input.marked_byte_range().is_some(),
        "IME composition must track marked byte range"
    );
    input.unmark_text(window, cx);
    assert!(
        input.marked_byte_range().is_none(),
        "unmark_text must clear composition range"
    );

    let bounds = input.bounds_for_range(
        0..5,
        Bounds::new(point(px(10.0), px(10.0)), size(px(200.0), px(24.0))),
        window,
        cx,
    );
    assert!(
        bounds.is_some(),
        "bounds_for_range must compute valid caret bounds"
    );
}

#[test]
fn command_palette_and_ime_text_input_handle_utf16_surrogates_and_shell_renders() {
    let snap = sample_authorized_snapshot();
    let matches = collect_palette_entries(&snap, "ghost", Locale::En);
    assert!(
        !matches.is_empty(),
        "palette query `ghost` must return Ghost Mode entry"
    );

    let mut app = TestApp::new();
    let (bridge, cmd_rx, _event_tx) = UiBridge::standalone(snap);

    let mut window = app.open_window(|window, cx| LuxuryGramShell::new(bridge, window, cx));
    window.draw();

    let composer_entity = window.read(|shell, _| shell.composer_input.clone());
    let timeline_actions = window.update(|shell, window, cx| {
        let settings = LuxurySettings {
            theme_preset: ThemePreset::TintedBlue,
            ..LuxurySettings::default()
        };
        cx.update_global::<LuxuryTheme, _>(|theme, _| theme.sync_from_settings(&settings));

        composer_entity.update(cx, |input, cx| {
            assert_ime_text_input_behavior(input, window, cx);
        });

        shell.state.overlay = ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode);
        shell.state.inspector_visibility = InspectorVisibility::Expanded;
        shell.state.inspector_tab = InspectorTab::Watcher;
        shell.state.push_toast("Ready", ToastSeverity::Info);
        shell.toggle_master_ghost(&shell.bridge.snapshot());
        shell.build_timeline_actions(cx)
    });
    let any_handle: gpui::AnyWindowHandle = window.handle().into();
    let _ = app.update(|cx| {
        cx.update_window(any_handle, |_, win, app_cx| {
            (timeline_actions.on_copy_clean_text)(
                "Read https://example.com/post?utm_source=tg&id=42".to_owned(),
                win,
                app_cx,
            );
        })
    });
    window.draw();

    let copied_text = app
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("on_copy_clean_text must populate GPUI clipboard");
    assert_eq!(
        copied_text, "Read https://example.com/post?id=42",
        "copied text must strip tracking params while preserving message text"
    );

    window.read(|shell, _| {
        assert_eq!(
            shell.state.render_telemetry.visible_message_count, 2,
            "live list() telemetry must report rendered row count from prior painted frame"
        );
    });

    let dispatched = cmd_rx
        .try_recv()
        .expect("Ghost toggle must dispatch SetGhostMode command");
    assert!(
        matches!(dispatched, CoreCommand::SetGhostMode { .. }),
        "first dispatched command must be SetGhostMode"
    );

    let win_opts = launch_window_options(None);
    assert!(
        win_opts
            .titlebar
            .as_ref()
            .is_some_and(|t| t.appears_transparent),
        "launch_window_options must request transparent custom titlebar chrome"
    );

    let pw = window.update(|_, _, cx| {
        cx.new(|cx| {
            LuxuryTextInput::new(
                "test-pw",
                "Password",
                InputLineMode::SingleLine,
                InputMaskMode::Password,
                cx,
            )
        })
    });
    window.read(|_, cx| {
        assert_eq!(
            pw.read(cx).text(),
            "",
            "newly initialized password field starts empty"
        );
    });
}

#[gpui::test]
fn attachment_picker_stages_selected_paths_via_gpui_prompt(cx: &mut gpui::TestAppContext) {
    let snap = sample_authorized_snapshot();
    let (bridge, _cmd_rx, _event_tx) = UiBridge::standalone(snap);
    let (view, vcx) = cx.add_window_view(|window, cx| LuxuryGramShell::new(bridge, window, cx));

    let temp_path = std::env::temp_dir().join("luxurygram-ui-attach-test.txt");
    std::fs::write(&temp_path, b"luxurygram-attachment-bytes")
        .expect("temporary attachment fixture must write");

    vcx.update_window_entity(&view, |shell, window, cx| {
        let actions = shell.build_composer_actions(cx);
        (actions.on_attach_files)(window, cx);
    });
    assert!(
        vcx.did_prompt_for_paths(),
        "attachment button must trigger GPUI prompt_for_paths"
    );

    let expected_path = temp_path.clone();
    vcx.simulate_path_prompt_response(move |options| {
        assert!(
            options.files && options.multiple,
            "file picker must request multi-file selection"
        );
        Some(vec![expected_path])
    });
    vcx.run_until_parked();

    vcx.read(|app| {
        let attachments = &view.read(app).state.composer.attachments;
        assert_eq!(attachments.len(), 1, "selected file must stage once");
        assert_eq!(
            attachments[0].file_path.as_ref(),
            Some(&temp_path),
            "staged attachment must retain picked PathBuf"
        );
        assert_eq!(
            attachments[0].file_name, "luxurygram-ui-attach-test.txt",
            "staged attachment must display picked basename"
        );
    });

    let _ = std::fs::remove_file(&temp_path);
}
