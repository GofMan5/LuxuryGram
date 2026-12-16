//! Pure `LuxuryGram` domain models, `SoA` indices, invariants, and port traits.
//!
//! This crate enforces `#![forbid(unsafe_code)]` and intentionally permits zero I/O (`std::fs`,
//! `std::net`, `tokio`, `redb`) and zero UI (`gpui`) dependencies.

#![forbid(unsafe_code)]

pub mod boundary;
pub mod config;
pub mod error;
pub mod features;
pub mod ids;
pub mod kernels;
pub mod models;
pub mod ports;
pub mod settings;
pub mod updates;

pub use boundary::{
    ConnectionPhase, ControlCenterSnapshot, CoreCommand, CoreEvent, DialogRowFlags,
    DialogRowSnapshot, ForwardAttribution, InspectorSnapshot, MessageRowSnapshot,
    SendSoundOverride, TelemetrySnapshot, UiSnapshot,
};
pub use config::{LUXURY_PRODUCT_NAME, LUXURY_PRODUCT_VERSION};
pub use error::DomainError;
pub use features::{
    DialogFilterBar, DialogSortMode, DownloadCategory, DownloadItemSnapshot, DownloadScope,
    DownloadStatus, DownloadsSnapshot, FunStatSnapshot, FunStatSummaryItem, HiddenEntry,
    HotkeyAction, HotkeyBinding, MarkReadMode, MediaAttachmentKind, MediaMeta, PlayerSnapshot,
};
pub use ids::{
    AccountId, DcCluster, DcId, FilterEpoch, FullMsgId, MsgId, PeerId, PeerKind, SessionKeyId,
    TopicId,
};
pub use kernels::{
    ATTACH_SECONDS, ColdMessagePayloads, MessageChunkSoA, TimelineColumns, apply_grouping_columns,
    fold_rekey_anchor, is_unsafe_external_url, safe_cut_chars_with_ellipsis, safe_cut_utf8,
    strip_tracking_in_text, strip_tracking_params,
};
pub use models::{
    AccountNetworkPower, AccountProfile, AuthState, DialogFilterFlags, EntityKind, EntitySpan,
    FolderIcon, FolderSpec, MessageRecord, OnlineSession, ReactionCount, RegexFilterSpec,
    WatcherEvent, WatcherEventKind,
};
pub use ports::{
    ArchivePageQuery, ArchiveRepository, ArchiveTopicScope, AudioEnginePort, BoxFuture, ClockPort,
    MediaCachePort, RestoredSessionInfo, SearchIndexPort, SessionBlob, SessionVaultPort,
    SettingsRepository, TranslatorPort, TransportPort,
};
pub use settings::{
    AppIconKind, ChannelBottomButton, ComposerVisibility, ContextMenuVisibility, GeneralToggles,
    GhostConfig, GhostFlags, GhostProfile, GhostReadBehavior, GhostSendWithoutSound,
    GhostStoryRestoreSnapshot, LuxurySettings, MAX_CUSTOM_MARK_LEN, MAX_GHOST_ACCOUNT_PROFILES,
    MAX_PREMIUM_ACCOUNTS, MAX_SETTINGS_BYTES, MAX_STANDARD_ACCOUNTS, MsgFlags, ProxyAuth,
    ProxyConfig, ShowPeerIdMode, SpyToggles, ThemePreset, ToggleState, TranslatorProvider,
    WsTransportMode,
};
pub use updates::{
    MediaDownloadOutput, TransportDialog, TransportTransferProgress, TransportUpdate,
};

#[cfg(test)]
mod tests {
    use compact_str::CompactString;
    use proptest::prelude::*;
    use rstest::rstest;
    use smallvec::SmallVec;

    use super::*;

    #[test]
    fn validates_domain_ids_and_service_peer() {
        assert!(AccountId::try_new(0).is_err());
        assert!(AccountId::try_new(-5).is_err());
        let acc = AccountId::try_new(123_456).expect("positive account id");
        assert_eq!(acc.get(), 123_456);

        assert!(PeerId::try_new(0).is_err());
        assert_eq!(
            PeerId::try_new(42).expect("positive user").kind(),
            PeerKind::User
        );
        assert_eq!(
            PeerId::try_new(-999).expect("basic group").kind(),
            PeerKind::BasicGroup
        );
        assert_eq!(
            PeerId::try_new(-1_001_234_567_890).expect("channel").kind(),
            PeerKind::ChannelOrSupergroup
        );
        assert!(
            PeerId::try_new(777_000)
                .expect("service peer")
                .is_service_notifications()
        );

        assert!(MsgId::try_new(0).is_err());
        assert!(
            MsgId::try_new(-10)
                .expect("local pending")
                .is_local_pending()
        );
        assert!(!MsgId::try_new(10).expect("server id").is_local_pending());

        assert!(TopicId::try_new(-1).is_err());
        assert_eq!(TopicId::try_new(0).expect("none"), TopicId::NONE);

        assert!(DcId::try_new(0).is_err());
        assert!(DcId::try_new(99).is_err());
        assert_eq!(DcId::try_new(203).expect("dc203").get(), 203);

        assert!(SessionKeyId::try_new("").is_err());
        assert!(SessionKeyId::try_new("../bad").is_err());
        assert_eq!(
            SessionKeyId::try_new("Work_1").expect("valid key").as_str(),
            "work_1"
        );
    }

    #[test]
    fn ghost_master_toggle_respects_shift_locks_and_cap() {
        let flags = GhostFlags::SUPPRESS_READ_MESSAGES
            | GhostFlags::LOCK_READ_MESSAGES
            | GhostFlags::LOCK_ONLINE_PACKETS;

        let toggled_on = flags.apply_master_toggle(ToggleState::Enabled);
        assert!(toggled_on.contains(GhostFlags::SUPPRESS_READ_MESSAGES));
        assert!(!toggled_on.contains(GhostFlags::SUPPRESS_ONLINE_PACKETS));
        assert!(toggled_on.contains(GhostFlags::SUPPRESS_READ_STORIES));

        let toggled_off = toggled_on.apply_master_toggle(ToggleState::Disabled);
        assert!(toggled_off.contains(GhostFlags::SUPPRESS_READ_MESSAGES));
        assert!(!toggled_off.contains(GhostFlags::SUPPRESS_READ_STORIES));

        let mut cfg = GhostConfig::default();
        for idx in 1..=MAX_GHOST_ACCOUNT_PROFILES {
            let raw_id = i64::try_from(idx).expect("small index fits i64");
            cfg.set_account_profile(
                AccountId::try_new(raw_id).expect("positive"),
                GhostProfile::default(),
            )
            .expect("within 64 cap");
        }
        let overflow = AccountId::try_new(999).expect("positive");
        assert!(
            cfg.set_account_profile(overflow, GhostProfile::default())
                .is_err()
        );
    }

    #[test]
    fn settings_validation_rejects_out_of_range_values() {
        let valid = LuxurySettings::default();
        assert!(valid.validate().is_ok());

        let bad_radius = LuxurySettings {
            avatar_corners: 24,
            ..LuxurySettings::default()
        };
        assert!(bad_radius.validate().is_err());

        let bad_proxy = LuxurySettings {
            proxy: ProxyConfig::Mtproto {
                host: CompactString::const_new("127.0.0.1"),
                port: 443,
                secret_hex: CompactString::const_new("short"),
            },
            ..LuxurySettings::default()
        };
        assert!(bad_proxy.validate().is_err());

        let vmess_ok = ProxyConfig::Vmess {
            uri: "vmess://eyJhZGQiOiIxMjcuMC4wLjEiLCJwb3J0IjoiNDQzIn0=".to_owned(),
            host: CompactString::const_new("127.0.0.1"),
            port: 443,
        };
        assert!(vmess_ok.validate().is_ok());
        assert!(format!("{vmess_ok:?}").contains("<redacted>"));

        let vless_bad = ProxyConfig::Vless {
            uri: "socks5://wrong".to_owned(),
            host: CompactString::const_new("127.0.0.1"),
            port: 443,
        };
        assert!(vless_bad.validate().is_err());

        let snap = UiSnapshot::default();
        let json = serde_json::to_string(&snap).expect("serialize snapshot");
        let parsed: UiSnapshot = serde_json::from_str(&json).expect("deserialize snapshot");
        assert_eq!(parsed, snap);

        let cmd = CoreCommand::SendMediaMessage {
            peer: PeerId::try_new(42).expect("peer"),
            topic: TopicId::NONE,
            path: "photo.png".to_owned(),
            caption: Some("hi".to_owned()),
            sound: SendSoundOverride::ForceSilent,
        };
        let cmd_json = serde_json::to_string(&cmd).expect("serialize cmd");
        let cmd_parsed: CoreCommand = serde_json::from_str(&cmd_json).expect("deserialize cmd");
        assert_eq!(cmd_parsed, cmd);
    }

    #[test]
    fn soa_grouping_and_rekeys_match_telegram_rules() {
        let p1 = PeerId::try_new(100).expect("peer1");
        let p2 = PeerId::try_new(-1_000_000_000_001).expect("peer2");
        let mut chunk = MessageChunkSoA::with_capacity(4);
        let mk = |peer: PeerId, msg: i64, ts: i64, flags: MsgFlags| MessageRecord {
            id: FullMsgId::new(peer, MsgId::try_new(msg).expect("nonzero")),
            topic: TopicId::NONE,
            sender: p1,
            sender_name: CompactString::const_new("Alice"),
            reply_to: None,
            date_unix: ts,
            edit_date_unix: None,
            flags,
            text: CompactString::const_new("hello"),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            media: None,
        };

        // Day 0: two messages 100s apart from sender slot 1 -> attached.
        chunk.push(mk(p1, -1, 100, MsgFlags::OUTGOING), 1, None);
        chunk.push(mk(p1, 2, 200, MsgFlags::OUTGOING), 1, None);
        // Day 0: 901s later -> new group on same day.
        chunk.push(mk(p1, 3, 1_101, MsgFlags::OUTGOING), 1, None);
        // Day 1: new day -> new date header + new group.
        chunk.push(mk(p2, 2, 90_000, MsgFlags::empty()), 1, None);

        chunk.recompute_grouping(0);
        assert_eq!(chunk.hot.show_date_header, vec![true, false, false, true]);
        assert_eq!(chunk.hot.first_in_group, vec![true, false, true, true]);

        let old_pending = FullMsgId::new(p1, MsgId::try_new(-1).expect("neg"));
        let new_server = FullMsgId::new(p1, MsgId::try_new(500).expect("pos"));
        let anchor = fold_rekey_anchor(old_pending, &[(old_pending, new_server)]);
        assert_eq!(anchor, new_server);
        // Another peer with numeric id 2 must remain unaffected when rekeying p1's -1.
        chunk.apply_rekeys(&[(old_pending, new_server)]);
        assert_eq!(chunk.hot.msg_ids[0], MsgId::try_new(500).expect("rekeyed"));
        assert_eq!(
            chunk.hot.msg_ids[3],
            MsgId::try_new(2).expect("p2 untouched")
        );
    }

    #[rstest]
    #[case(
        "https://example.com/p?utm_source=tg&keep=1#frag",
        "https://example.com/p?keep=1#frag"
    )]
    #[case(
        "https://youtube.com/watch?v=abc&si=deadbeef&feature=share",
        "https://youtube.com/watch?v=abc"
    )]
    #[case(
        "https://x.com/user/status/42?s=20&t=xyz",
        "https://x.com/user/status/42"
    )]
    #[case("https://x.com/user?s=20", "https://x.com/user?s=20")]
    #[case("youtu.be/dQw4w9WgXcQ?si=track123", "youtu.be/dQw4w9WgXcQ")]
    #[case(
        "https://open.spotify.com/track/123?si=abc&amp;nd=1",
        "https://open.spotify.com/track/123?nd=1"
    )]
    fn strips_tracking_parameters_accurately(#[case] input: &str, #[case] expected: &str) {
        assert_eq!(strip_tracking_params(input).as_str(), expected);
    }

    #[test]
    fn strips_tracking_in_free_text_and_blocks_unsafe_urls() {
        let text = "Check (https://example.com/?fbclid=1&ok=2)! Also youtu.be/abc?si=99.";
        assert_eq!(
            strip_tracking_in_text(text),
            "Check (https://example.com/?ok=2)! Also youtu.be/abc."
        );

        assert!(is_unsafe_external_url("file:///C:/Windows/win.ini"));
        assert!(is_unsafe_external_url("C:\\Users\\test.exe"));
        assert!(is_unsafe_external_url("ms-msdt:/id"));
        assert!(is_unsafe_external_url("javascript:alert(1)"));
        assert!(!is_unsafe_external_url("https://luxurygram.example/path"));
        assert!(!is_unsafe_external_url("tg://resolve?domain=telegram"));
    }

    proptest! {
        #[test]
        fn safe_cut_utf8_never_panics_and_stays_valid_utf8(
            s in "\\PC{0,120}",
            max_bytes in 0usize..160
        ) {
            let cut = safe_cut_utf8(&s, max_bytes);
            prop_assert!(cut.len() <= max_bytes);
            prop_assert!(s.starts_with(cut));
            prop_assert!(core::str::from_utf8(cut.as_bytes()).is_ok());
        }

        #[test]
        fn grouping_invariants_preserve_lengths_and_first_row_headers(
            dates in proptest::collection::vec(0i64..2_000_000_000, 1..64),
            senders in proptest::collection::vec(0u32..5, 1..64),
        ) {
            let len = dates.len().min(senders.len());
            let mut sorted_dates = dates[..len].to_vec();
            sorted_dates.sort_unstable();
            let flags = vec![MsgFlags::empty(); len];
            let mut show_date = vec![false; len];
            let mut first_group = vec![false; len];

            apply_grouping_columns(
                &sorted_dates,
                &senders[..len],
                &flags,
                &mut show_date,
                &mut first_group,
                0,
            );
            prop_assert!(show_date[0]);
            prop_assert!(first_group[0]);
            for ix in 0..len {
                if show_date[ix] {
                    prop_assert!(first_group[ix]);
                }
            }
        }
    }

    #[test]
    fn vmess_vless_proxy_validation_and_debug_redaction() {
        let vmess = ProxyConfig::Vmess {
            uri: "vmess://secret-token-payload".to_owned(),
            host: CompactString::const_new("edge.example"),
            port: 443,
        };
        assert!(vmess.validate().is_ok());
        let vmess_dbg = format!("{vmess:?}");
        assert!(!vmess_dbg.contains("secret-token-payload"));
        assert!(vmess_dbg.contains("<redacted>"));

        let bad_vless = ProxyConfig::Vless {
            uri: "https://wrong.scheme".to_owned(),
            host: CompactString::const_new("edge.example"),
            port: 443,
        };
        assert!(bad_vless.validate().is_err());
    }

    #[test]
    fn settings_serde_defaults_preserve_legacy_json_and_validate_hotkeys() {
        let parsed: LuxurySettings =
            serde_json::from_str("{}").expect("empty legacy settings JSON");
        assert_eq!(parsed.dialog_sort_mode, DialogSortMode::Default);
        assert_eq!(parsed.hotkeys.len(), 0);
        assert_eq!(parsed.hidden_chats.len(), 0);

        let mut dup = LuxurySettings::default();
        dup.hotkeys.push(HotkeyBinding {
            action: HotkeyAction::ToggleGhostMode,
            chord: CompactString::const_new("Ctrl+G"),
        });
        dup.hotkeys.push(HotkeyBinding {
            action: HotkeyAction::ToggleStreamerMode,
            chord: CompactString::const_new("ctrl+g"),
        });
        assert!(dup.validate().is_err());
    }

    #[test]
    fn media_meta_debug_redacts_raw_bytes_and_waveforms() {
        let meta = MediaMeta {
            kind: MediaAttachmentKind::Voice,
            file_name: Some(CompactString::const_new("voice.ogg")),
            size_bytes: Some(12_345),
            mime_type: Some(CompactString::const_new("audio/ogg")),
            duration_secs: Some(7),
            width: None,
            height: None,
            waveform: Some(vec![1, 2, 3, 4]),
            webpage_title: None,
            webpage_description: None,
            webpage_url: None,
            album_group_id: Some(99),
            thumbnail_bytes: Some(bytes::Bytes::from_static(b"\xff\xd8\xff")),
        };
        let dbg = format!("{meta:?}");
        assert!(dbg.contains("waveform_len: Some(4)"));
        assert!(dbg.contains("thumbnail_len: Some(3)"));
    }

    #[test]
    fn wave6_defaults_use_classic_dark_circle_avatars_and_hidden_peer_ids() {
        let defaults = LuxurySettings::default();
        assert_eq!(defaults.theme_preset, ThemePreset::ClassicDark);
        assert_eq!(ThemePreset::default(), ThemePreset::ClassicDark);
        assert_eq!(defaults.avatar_corners, 23);
        assert_eq!(defaults.show_peer_id, ShowPeerIdMode::Hidden);
        assert_eq!(ShowPeerIdMode::default(), ShowPeerIdMode::Hidden);
        assert!(defaults.validate().is_ok());

        let flags = DialogFilterFlags::CONTACTS | DialogFilterFlags::EXCLUDE_ARCHIVED;
        assert!(flags.contains(DialogFilterFlags::CONTACTS));
        assert!(flags.contains(DialogFilterFlags::EXCLUDE_ARCHIVED));
    }

    #[test]
    fn accent_override_rgb_serde_and_validation() {
        let legacy: LuxurySettings =
            serde_json::from_str("{}").expect("legacy JSON without accent_override_rgb");
        assert_eq!(
            legacy.accent_override_rgb, None,
            "missing accent_override_rgb must default to None"
        );

        let gold = LuxurySettings {
            accent_override_rgb: Some(0x00D4_AF37),
            ..LuxurySettings::default()
        };
        assert!(
            gold.validate().is_ok(),
            "24-bit RGB accent override must validate cleanly"
        );
        let roundtrip: LuxurySettings = serde_json::from_str(
            &serde_json::to_string(&gold).expect("serialize accent_override_rgb"),
        )
        .expect("deserialize accent_override_rgb");
        assert_eq!(
            roundtrip.accent_override_rgb,
            Some(0x00D4_AF37),
            "accent_override_rgb must roundtrip via serde JSON"
        );

        let invalid = LuxurySettings {
            accent_override_rgb: Some(0x0100_0000),
            ..LuxurySettings::default()
        };
        assert!(
            matches!(
                invalid.validate(),
                Err(DomainError::OutOfRange {
                    field: "accent_override_rgb",
                    ..
                })
            ),
            "accent_override_rgb > 0x00FF_FFFF must return OutOfRange"
        );

        let restored = RestoredSessionInfo {
            session_key: SessionKeyId::try_new("main").expect("valid session key"),
            account_id: Some(AccountId::try_new(42).expect("positive account id")),
            home_dc: DcId::try_new(2).expect("valid dc"),
        };
        assert_eq!(
            restored.home_dc.get(),
            2,
            "RestoredSessionInfo must retain home_dc"
        );
    }

    #[test]
    fn workspace_product_version_is_zero_zero_one() {
        assert_eq!(
            LUXURY_PRODUCT_VERSION, "0.0.1",
            "LUXURY_PRODUCT_VERSION must match Wave 13 0.0.1 release baseline"
        );
        assert_eq!(
            LUXURY_PRODUCT_VERSION,
            env!("CARGO_PKG_VERSION"),
            "LUXURY_PRODUCT_VERSION must stay aligned with workspace package version"
        );
        assert_eq!(
            LUXURY_PRODUCT_NAME, "LuxuryGram Desktop",
            "LUXURY_PRODUCT_NAME must preserve product branding"
        );
    }
}
