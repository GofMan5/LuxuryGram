//! Wave 5B parity regression tests (`Issue #2`, `Issue #4`, `Issue #6`, and all overlays).

use std::collections::BTreeSet;

use bytes::Bytes;
use compact_str::CompactString;
use gpui::{EntityInputHandler as _, TestApp, TextRun, px};
use luxurygram_domain::features::{
    DownloadCategory, DownloadItemSnapshot, DownloadScope, DownloadStatus, DownloadsSnapshot,
    FunStatSnapshot, FunStatSummaryItem, MediaAttachmentKind, MediaMeta, PlayerSnapshot,
};
use luxurygram_domain::models::{
    AccountNetworkPower, AccountProfile, AuthState, DialogFilterFlags, EntityKind, EntitySpan,
    FolderIcon, FolderSpec,
};
use luxurygram_domain::settings::{GeneralToggles, MsgFlags, SpyToggles, ThemePreset};
use luxurygram_domain::{
    AccountId, ConnectionPhase, CoreEvent, DcId, DialogRowFlags, DialogRowSnapshot, FullMsgId,
    MessageRowSnapshot, MsgId, PeerId, SessionKeyId, ToggleState, TopicId, UiSnapshot,
};
use smallvec::SmallVec;

use crate::fonts::{
    ISSUE_4_UNICODE_SAMPLES, PERSIAN_UI_FONT_FAMILY, PRIMARY_UI_FONT_FAMILY,
    RARE_UNICODE_FALLBACK_FAMILIES, luxury_mono_font, luxury_ui_font,
};
use crate::modal_state::{
    ContextMenuState, ContextMenuTarget, MessageShotOptions, can_select_between,
    select_range_between, toggle_with_range_extension,
};
use crate::modals::message_shot::encode_message_shot_png;
use crate::state::{ActiveOverlay, ControlCenterTab, OnboardingMode};
use crate::{LuxuryGramShell, UiBridge};

fn msg_row(
    peer: PeerId,
    raw_id: i32,
    text: &'static str,
    media: Option<MediaMeta>,
) -> MessageRowSnapshot {
    MessageRowSnapshot {
        id: FullMsgId::new(
            peer,
            MsgId::try_new(i64::from(raw_id)).expect("positive msg id"),
        ),
        sender: peer,
        sender_name: CompactString::const_new("Tester"),
        time_label: CompactString::const_new("12:00"),
        date_label: CompactString::const_new("Today"),
        show_date_header: raw_id == 1,
        first_in_group: true,
        flags: MsgFlags::OUTGOING,
        reply_preview: None,
        text: CompactString::const_new(text),
        entities: SmallVec::new(),
        reactions: SmallVec::new(),
        revision_count: 0,
        translated_text: None,
        media,
        avatar_bytes: None,
        media_bytes: None,
    }
}

#[test]
fn issue_6_persistent_select_between_extends_above_and_below() {
    let peer = PeerId::try_new(1001).expect("peer");
    let rows = vec![
        msg_row(peer, 1, "one", None),
        msg_row(peer, 2, "two", None),
        msg_row(peer, 3, "three", None),
        msg_row(peer, 4, "four", None),
        msg_row(peer, 5, "five", None),
        msg_row(peer, 6, "six", None),
    ];

    let mut selected = BTreeSet::new();
    let mut range_active = ToggleState::Disabled;
    assert!(!can_select_between(&selected, &rows, 100));

    let _ = selected.insert(rows[2].id);
    assert!(!can_select_between(&selected, &rows, 100));
    let _ = selected.insert(rows[4].id);
    assert!(can_select_between(&selected, &rows, 100));

    let span = select_range_between(&mut selected, &mut range_active, &rows, 100);
    assert!(span.is_some());
    assert!(range_active.is_enabled());
    assert_eq!(selected.len(), 3, "rows 3,4,5 (indices 2..=4) selected");

    toggle_with_range_extension(&mut selected, &mut range_active, rows[0].id, &rows, 100);
    assert_eq!(
        selected.len(),
        5,
        "extending above adds indices 0,1 automatically"
    );

    toggle_with_range_extension(&mut selected, &mut range_active, rows[5].id, &rows, 100);
    assert_eq!(
        selected.len(),
        6,
        "extending below adds index 5 automatically"
    );
}

#[test]
fn issue_4_rare_unicode_fallbacks_and_utf16_input_work() {
    let font = luxury_ui_font();
    assert_eq!(font.family.as_ref(), PRIMARY_UI_FONT_FAMILY);
    let fallback_list = font
        .fallbacks
        .as_ref()
        .expect("fallback chain must exist")
        .fallback_list();
    assert!(fallback_list.iter().any(|f| f == PERSIAN_UI_FONT_FAMILY));
    for expected in RARE_UNICODE_FALLBACK_FAMILIES {
        assert!(
            fallback_list.iter().any(|f| f == expected),
            "missing fallback font family {expected}"
        );
    }
    let emoji_idx = fallback_list.iter().position(|f| f == "Segoe UI Emoji");
    let symbol_idx = fallback_list.iter().position(|f| f == "Segoe UI Symbol");
    assert!(
        matches!((emoji_idx, symbol_idx), (Some(e), Some(s)) if e < s),
        "color emoji must precede symbol"
    );

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(UiSnapshot::default());
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));

    let sample_str = ISSUE_4_UNICODE_SAMPLES
        .iter()
        .map(|(g, _)| *g)
        .collect::<Vec<_>>()
        .join(" ");

    let composer = window.read(|shell, _| shell.composer_input.clone());
    window.update(|_, win, cx| {
        let font_names = win.text_system().all_font_names();
        if !font_names.is_empty() {
            assert!(font_names.iter().any(|f| f == PRIMARY_UI_FONT_FAMILY));
            assert!(font_names.iter().any(|f| f == PERSIAN_UI_FONT_FAMILY));
        }

        let mono_sample = "fn main() { let s = \"Привет سلام 🔥\"; }";
        let mono_shaped = win.text_system().shape_line(
            mono_sample.into(),
            px(12.0),
            &[TextRun {
                len: mono_sample.len(),
                font: luxury_mono_font(""),
                color: gpui::black(),
                ..Default::default()
            }],
        );
        assert!(mono_shaped.width >= px(0.0));

        let shaped = win.text_system().shape_line(
            sample_str.clone().into(),
            px(14.0),
            &[TextRun {
                len: sample_str.len(),
                font: font.clone(),
                color: gpui::black(),
                ..Default::default()
            }],
        );
        assert!(shaped.width >= px(0.0));

        composer.update(cx, |input, cx| {
            input.replace_text_in_range(None, &sample_str, win, cx);
            assert_eq!(input.text(), sample_str);
            let sel = input
                .selected_text_range(false, win, cx)
                .expect("selection range present");
            assert_eq!(sel.range.end, sample_str.encode_utf16().count());
        });
    });
}

fn sample_wave5_messages(peer: PeerId) -> Vec<MessageRowSnapshot> {
    let mut pre_row = msg_row(
        peer,
        1,
        "fn hello() {} && ||spoiler||",
        Some(MediaMeta {
            kind: MediaAttachmentKind::Photo,
            width: Some(1280),
            height: Some(720),
            album_group_id: Some(901),
            ..MediaMeta::default()
        }),
    );
    pre_row.entities.push(EntitySpan {
        start: 0,
        end: 13,
        kind: EntityKind::Pre,
        payload: Some(CompactString::const_new("rust")),
    });
    pre_row.entities.push(EntitySpan {
        start: 17,
        end: 28,
        kind: EntityKind::Spoiler,
        payload: None,
    });

    vec![
        pre_row,
        msg_row(
            peer,
            2,
            "video",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Video,
                duration_secs: Some(14),
                ..MediaMeta::default()
            }),
        ),
        msg_row(
            peer,
            3,
            "",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Voice,
                duration_secs: Some(9),
                waveform: Some(vec![4, 15, 28, 12]),
                ..MediaMeta::default()
            }),
        ),
        msg_row(
            peer,
            4,
            "",
            Some(MediaMeta {
                kind: MediaAttachmentKind::VideoNote,
                duration_secs: Some(5),
                ..MediaMeta::default()
            }),
        ),
        msg_row(
            peer,
            5,
            "",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Sticker,
                ..MediaMeta::default()
            }),
        ),
        msg_row(
            peer,
            6,
            "report",
            Some(MediaMeta {
                kind: MediaAttachmentKind::Document,
                file_name: Some(CompactString::const_new("audit.pdf")),
                size_bytes: Some(2048),
                ..MediaMeta::default()
            }),
        ),
        msg_row(
            peer,
            7,
            "https://luxurygram.example",
            Some(MediaMeta {
                kind: MediaAttachmentKind::WebPage,
                webpage_title: Some(CompactString::const_new("LuxuryGram")),
                webpage_url: Some("https://luxurygram.example".into()),
                ..MediaMeta::default()
            }),
        ),
    ]
}

fn populated_wave5_snapshot() -> UiSnapshot {
    let acct = AccountId::try_new(77).expect("acct");
    let peer = PeerId::try_new(-1_001_555_000_000).expect("channel peer");
    let dc2 = DcId::try_new(2).expect("dc2");
    let m1 = FullMsgId::new(peer, MsgId::try_new(1).expect("m1"));
    let messages = sample_wave5_messages(peer);

    let mut snap = UiSnapshot {
        auth: AuthState::Authorized { account: acct },
        active_account: Some(acct),
        connection: ConnectionPhase::Connected {
            via_websocket: true,
            dc_id: dc2,
            rtt_ms: 19,
        },
        accounts: vec![AccountProfile {
            id: acct,
            session_key: SessionKeyId::default_profile(),
            display_name: CompactString::const_new("Owner"),
            username: Some(CompactString::const_new("owner")),
            phone_masked: CompactString::const_new("+1***"),
            is_premium: true,
            home_dc: dc2,
            unread_count: 1,
            network_power: AccountNetworkPower::Online,
        }]
        .into(),
        folders: (0..6)
            .map(|ix| FolderSpec {
                id: ix,
                title: CompactString::from(format!("F{ix}")),
                icon: FolderIcon::Custom(u32::try_from(ix).unwrap_or(0)),
                unread_count: u32::try_from(ix).unwrap_or(0),
                has_unmuted_unread: ix % 2 == 1,
                flags: DialogFilterFlags::empty(),
                pinned_peers: Vec::new(),
                include_peers: Vec::new(),
                exclude_peers: Vec::new(),
                color_id: Some(ix),
            })
            .collect::<Vec<_>>()
            .into(),
        dialogs: vec![sample_wave5_dialog(peer)].into(),
        active_chat: Some(peer),
        messages: messages.into(),
        player: PlayerSnapshot {
            track_id: Some(m1),
            track_title: CompactString::const_new("Obsidian Theme"),
            artist: CompactString::const_new("Luxury Audio"),
            duration_secs: 180,
            position_secs: 45,
            is_playing: true,
            cover_bytes: None,
            adaptive_accent_rgb: Some(0x00D4_AF37),
        },
        downloads: DownloadsSnapshot {
            category: DownloadCategory::All,
            scope: DownloadScope::ActiveAccount,
            items: vec![DownloadItemSnapshot {
                id: m1,
                account: acct,
                category: DownloadCategory::Other,
                file_name: CompactString::const_new("audit.pdf"),
                mime_type: CompactString::const_new("application/pdf"),
                total_bytes: 2048,
                downloaded_bytes: 1024,
                status: DownloadStatus::Downloading,
                local_path: None,
                timestamp_unix: 1_700_000_000,
            }]
            .into(),
        },
        funstat: FunStatSnapshot {
            peer: Some(peer),
            reputation_label: CompactString::const_new("Trusted"),
            summary_chips: vec![CompactString::const_new("Msgs: 420")].into(),
            history_items: vec![FunStatSummaryItem {
                label: CompactString::const_new("Joined"),
                value: CompactString::const_new("2025"),
                detail: None,
            }]
            .into(),
            ..FunStatSnapshot::default()
        },
        ..UiSnapshot::default()
    };
    snap.control_center.settings.general |=
        GeneralToggles::FIT_ALL_FOLDER_TABS | GeneralToggles::COMPACT_SELECTION_TOOLBAR;
    snap.control_center.settings.spy |= SpyToggles::RECEIVE_ONLY_MODE;
    snap
}

fn sample_wave5_dialog(peer: PeerId) -> DialogRowSnapshot {
    DialogRowSnapshot {
        peer,
        topic: TopicId::NONE,
        title: CompactString::const_new("Luxury Channel"),
        preview: CompactString::const_new("Line1\nLine2\tLine3"),
        time_label: CompactString::const_new("12:00"),
        unread_count: 2,
        unread_mentions: 0,
        flags: DialogRowFlags::PINNED
            | DialogRowFlags::MUTED
            | DialogRowFlags::WATCHED
            | DialogRowFlags::LAST_OUT
            | DialogRowFlags::LAST_READ,
        action_label: Some(CompactString::const_new("Draft: wip")),
        status_label: CompactString::const_new("online"),
        folder_tags: SmallVec::from_iter([
            (CompactString::const_new("AI"), Some(2)),
            (CompactString::const_new("Только чаты"), Some(0)),
        ]),
        avatar_bytes: None,
    }
}

#[test]
fn wave5_overlays_media_kinds_and_message_shot_png_render_cleanly() {
    let png = encode_message_shot_png(MessageShotOptions::default())
        .expect("message shot must encode valid PNG");
    assert!(png.starts_with(b"\x89PNG"), "PNG magic header must match");

    let snap = populated_wave5_snapshot();
    let peer = snap.active_chat.expect("active chat");
    let msg1 = snap.messages[0].id;
    let msg2 = snap.messages[2].id;

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(snap);
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));

    let overlays = [
        ActiveOverlay::MediaViewer(msg1),
        ActiveOverlay::MessageShot(msg1),
        ActiveOverlay::MessageDetails(msg1),
        ActiveOverlay::ExpandedPlayer,
        ActiveOverlay::WatcherModal,
        ActiveOverlay::FunStatModal(peer),
        ActiveOverlay::DownloadsModal,
        ActiveOverlay::HiddenVault,
        ActiveOverlay::ControlCenter(ControlCenterTab::Appearance),
        ActiveOverlay::ControlCenter(ControlCenterTab::Network),
        ActiveOverlay::ControlCenter(ControlCenterTab::FunStat),
        ActiveOverlay::ControlCenter(ControlCenterTab::Hotkeys),
        ActiveOverlay::ControlCenter(ControlCenterTab::About),
        ActiveOverlay::ContextMenu(ContextMenuState {
            target: ContextMenuTarget::Dialog {
                peer,
                topic: TopicId::NONE,
                is_pinned: ToggleState::Enabled,
                is_muted: ToggleState::Enabled,
                is_watched: ToggleState::Enabled,
                is_hidden: ToggleState::Disabled,
            },
            position_x: 120.0,
            position_y: 120.0,
            show_saved_submenu: ToggleState::Disabled,
        }),
    ];

    for overlay in overlays {
        window.update(|shell, _, cx| {
            shell.state.composer.selected_messages.insert(msg1);
            shell.state.composer.selected_messages.insert(msg2);
            shell.state.overlay = overlay;
            shell.handle_core_event(
                CoreEvent::SettingsBackupReady {
                    json: "{\"ok\":true}".to_owned(),
                },
                cx,
            );
            shell.state.onboarding_mode = OnboardingMode::BotToken;
        });
        window.draw();
    }
}

#[test]
fn wave6_tdesktop_classic_dark_main_menu_avatars_and_inline_media_render() {
    let default_theme = crate::theme::LuxuryTheme::default();
    assert_eq!(default_theme.preset, ThemePreset::ClassicDark);
    assert_eq!(default_theme.window_bg, gpui::rgba(0x0E16_21FF));
    assert_eq!(default_theme.sidebar_bg, gpui::rgba(0x1721_2BFF));
    assert_eq!(default_theme.input_bg, gpui::rgba(0x242F_3DFF));

    let png_bytes = Bytes::from(
        encode_message_shot_png(MessageShotOptions::default()).expect("valid PNG fixture"),
    );
    let mut snap = populated_wave5_snapshot();
    let mut dialogs = snap.dialogs.to_vec();
    dialogs[0].avatar_bytes = Some(png_bytes.clone());
    snap.dialogs = dialogs.into();
    let mut messages = snap.messages.to_vec();
    messages[0].avatar_bytes = Some(png_bytes.clone());
    messages[0].media_bytes = Some(png_bytes);
    messages[0].text = CompactString::default();
    messages[0].flags.remove(MsgFlags::EDITED);
    snap.messages = messages.into();

    let mut app = TestApp::new();
    let (bridge, _, _) = UiBridge::standalone(snap);
    let mut window = app.open_window(|w, cx| LuxuryGramShell::new(bridge, w, cx));
    window.draw();

    window.update(|shell, _, cx| {
        shell.state.main_menu_open = ToggleState::Enabled;
        shell.state.main_menu_accounts_expanded = ToggleState::Enabled;
        cx.notify();
    });
    window.draw();

    window.read(|shell, cx| {
        assert!(shell.state.main_menu_open.is_enabled());
        assert_eq!(
            crate::theme::LuxuryTheme::of(cx).preset,
            ThemePreset::ClassicDark
        );
    });
}
