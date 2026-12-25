//! Rich pre-login showcase workspace fixture builder used by [`crate::engine::CoreEngine`].

use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use foldhash::{HashMap, HashMapExt};
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, DcId, DialogFilterFlags, DialogRowFlags,
    DownloadCategory, DownloadItemSnapshot, DownloadStatus, FolderIcon, FolderSpec, FullMsgId,
    FunStatSnapshot, FunStatSummaryItem, MsgId, PeerId, PlayerSnapshot, RegexFilterSpec,
    SessionKeyId, ToggleState, TopicId,
};
use luxurygram_l10n::Locale;

use crate::accounts::MultiAccountManager;
use crate::engine_downloads::{build_tiny_preview_png, extract_accent_rgb};
use crate::engine_preview::DialogEntry;
use crate::engine_seed_media::seed_watcher_and_timeline;
use crate::error::CoreError;
use crate::filters::FilterEngine;
use crate::preview_transport::{PREVIEW_ALT_ACCOUNT_ID, PREVIEW_PRIMARY_ACCOUNT_ID};
use crate::timeline::TimelineManager;
use crate::watcher::AntiRecallAndWatcher;

/// Rich pre-login seed output injected into [`crate::engine::CoreEngine`] preview mode.
#[derive(Debug, Clone, Default)]
pub(crate) struct PreviewSeedData {
    pub(crate) active_account: Option<AccountId>,
    pub(crate) active_chat: Option<PeerId>,
    pub(crate) avatars: HashMap<PeerId, Bytes>,
    pub(crate) downloads: Vec<DownloadItemSnapshot>,
    pub(crate) player: PlayerSnapshot,
    pub(crate) funstat: FunStatSnapshot,
}

pub(crate) struct PreviewPeers {
    pub(crate) alice: PeerId,
    pub(crate) group: PeerId,
    pub(crate) channel: PeerId,
    pub(crate) music: PeerId,
    pub(crate) bot: PeerId,
    pub(crate) saved: PeerId,
}

/// Mutable workspace collections populated by [`seed_preview_workspace`].
pub(crate) struct PreviewWorkspaceSeed<'a> {
    pub(crate) accounts: &'a mut MultiAccountManager,
    pub(crate) timeline: &'a mut TimelineManager,
    pub(crate) watcher: &'a mut AntiRecallAndWatcher,
    pub(crate) filters: &'a mut FilterEngine,
    pub(crate) folders: &'a mut Vec<FolderSpec>,
    pub(crate) dialogs: &'a mut Vec<DialogEntry>,
    pub(crate) revision_counts: &'a mut HashMap<FullMsgId, u16>,
}

/// Populates a pre-login showcase workspace so every UI pane works immediately before sign-in.
pub(crate) fn seed_preview_workspace(
    target: PreviewWorkspaceSeed<'_>,
    locale: Locale,
) -> Result<PreviewSeedData, CoreError> {
    let PreviewWorkspaceSeed {
        accounts,
        timeline,
        watcher,
        filters,
        folders,
        dialogs,
        revision_counts,
    } = target;
    let acc_id = AccountId::try_new(PREVIEW_PRIMARY_ACCOUNT_ID)?;
    let acc_alt = AccountId::try_new(PREVIEW_ALT_ACCOUNT_ID)?;
    accounts.upsert_account(AccountProfile {
        id: acc_id,
        session_key: SessionKeyId::try_new("preview-primary")?,
        display_name: CompactString::const_new("Luxury Preview"),
        username: Some(CompactString::const_new("luxury_preview")),
        phone_masked: CompactString::const_new("+1 *** **00"),
        is_premium: true,
        home_dc: DcId::DC1,
        unread_count: 5,
        network_power: AccountNetworkPower::Online,
    })?;
    accounts.upsert_account(AccountProfile {
        id: acc_alt,
        session_key: SessionKeyId::try_new("preview-work")?,
        display_name: CompactString::const_new("Luxury Studio"),
        username: Some(CompactString::const_new("luxury_studio")),
        phone_masked: CompactString::const_new("+44 *** **12"),
        is_premium: true,
        home_dc: DcId::try_new(2)?,
        unread_count: 1,
        network_power: AccountNetworkPower::Online,
    })?;
    accounts.select_account(acc_id)?;

    let peers = PreviewPeers {
        alice: PeerId::try_new(100_042)?,
        group: PeerId::try_new(-1_001_444_111_222)?,
        channel: PeerId::try_new(-1_001_555_000_123)?,
        music: PeerId::try_new(-1_001_666_888_777)?,
        bot: PeerId::try_new(777_001)?,
        saved: PeerId::try_new(acc_id.get())?,
    };
    seed_folders_and_dialogs(&peers, locale, folders, dialogs);
    seed_watcher_and_timeline(acc_id, &peers, timeline, watcher, revision_counts)?;

    filters.reload_rules(vec![RegexFilterSpec {
        id: 1,
        dialog_scope: None,
        pattern: "(?i)airdrop.*claim".to_owned(),
        case_insensitive: true,
        reversed: false,
        enabled: true,
        excluded_dialogs: Vec::new(),
    }]);

    let cover_png = build_tiny_preview_png(48, 48, [212, 168, 83], [28, 36, 58]);
    let accent_rgb = extract_accent_rgb(&cover_png).or(Some(0xD4_A853));
    let player = PlayerSnapshot {
        track_id: Some(FullMsgId::new(peers.alice, MsgId::try_new(105)?)),
        track_title: CompactString::const_new("Midnight Silk (Lossless)"),
        artist: CompactString::const_new("Luxury Music Studio"),
        duration_secs: 214,
        position_secs: 64,
        is_playing: false,
        cover_bytes: Some(cover_png),
        adaptive_accent_rgb: accent_rgb,
    };

    Ok(PreviewSeedData {
        active_account: Some(acc_id),
        active_chat: Some(peers.alice),
        avatars: seed_preview_avatars(&peers),
        downloads: seed_downloads(acc_id, acc_alt, &peers),
        player,
        funstat: seed_funstat(peers.alice),
    })
}

fn seed_preview_avatars(peers: &PreviewPeers) -> HashMap<PeerId, Bytes> {
    let mut map = HashMap::new();
    // Leave group/channel/music/bot/saved without avatar bytes so GPUI renders
    // crisp Telegram-style initials on deterministic circle gradients.
    map.insert(
        peers.alice,
        build_tiny_preview_png(32, 32, [212, 168, 83], [120, 74, 34]),
    );
    map
}

fn seed_folders_and_dialogs(
    peers: &PreviewPeers,
    locale: Locale,
    folders: &mut Vec<FolderSpec>,
    dialogs: &mut Vec<DialogEntry>,
) {
    seed_folders(peers, locale, folders);
    seed_dialogs(peers, dialogs);
}

fn seed_folders(peers: &PreviewPeers, locale: Locale, folders: &mut Vec<FolderSpec>) {
    let all_title = if locale == Locale::Ru {
        "Все чаты"
    } else {
        "All Chats"
    };
    *folders = vec![
        FolderSpec {
            id: 0,
            title: CompactString::const_new(all_title),
            icon: FolderIcon::All,
            unread_count: 5,
            has_unmuted_unread: true,
            flags: DialogFilterFlags::empty(),
            pinned_peers: Vec::new(),
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
            color_id: None,
        },
        FolderSpec {
            id: 1,
            title: CompactString::const_new("Work"),
            icon: FolderIcon::Groups,
            unread_count: 4,
            has_unmuted_unread: true,
            flags: DialogFilterFlags::CONTACTS
                | DialogFilterFlags::GROUPS
                | DialogFilterFlags::EXCLUDE_ARCHIVED,
            pinned_peers: vec![peers.alice],
            include_peers: vec![peers.alice, peers.group, peers.saved],
            exclude_peers: Vec::new(),
            color_id: Some(2),
        },
        FolderSpec {
            id: 2,
            title: CompactString::const_new("Channels"),
            icon: FolderIcon::Channels,
            unread_count: 1,
            has_unmuted_unread: true,
            flags: DialogFilterFlags::BROADCASTS | DialogFilterFlags::EXCLUDE_ARCHIVED,
            pinned_peers: Vec::new(),
            include_peers: vec![peers.channel, peers.music],
            exclude_peers: Vec::new(),
            color_id: Some(4),
        },
        FolderSpec {
            id: 3,
            title: CompactString::const_new("Bots"),
            icon: FolderIcon::Bots,
            unread_count: 0,
            has_unmuted_unread: false,
            flags: DialogFilterFlags::BOTS | DialogFilterFlags::EXCLUDE_ARCHIVED,
            pinned_peers: Vec::new(),
            include_peers: vec![peers.bot],
            exclude_peers: Vec::new(),
            color_id: Some(5),
        },
    ];
}

fn seed_dialogs(peers: &PreviewPeers, dialogs: &mut Vec<DialogEntry>) {
    let base_ts = 1_760_000_000_i64;
    let mut entries = seed_primary_dialogs(peers, base_ts);
    entries.extend(seed_secondary_dialogs(peers, base_ts));
    *dialogs = entries;
}

fn seed_primary_dialogs(peers: &PreviewPeers, base_ts: i64) -> Vec<DialogEntry> {
    vec![
        DialogEntry {
            peer: peers.alice,
            topic: TopicId::NONE,
            title: CompactString::const_new("Elena Voronova"),
            username: Some(CompactString::const_new("elena_v")),
            bio: CompactString::const_new("LuxuryGram Ghost & Watcher QA preview"),
            preview: CompactString::const_new("Did Anti-Recall keep that deleted draft?"),
            time_label: CompactString::const_new("14:20"),
            last_message_unix: base_ts,
            unread_count: 1,
            unread_mentions: 0,
            flags: DialogRowFlags::PINNED
                | DialogRowFlags::ONLINE
                | DialogRowFlags::WATCHED
                | DialogRowFlags::IS_CONTACT
                | DialogRowFlags::LAST_OUT
                | DialogRowFlags::LAST_READ,
            status_label: CompactString::const_new("в сети"),
            is_admin: ToggleState::Disabled,
            action_label: None,
            folder_ids: vec![0, 1],
        },
        DialogEntry {
            peer: peers.group,
            topic: TopicId::NONE,
            title: CompactString::const_new("Rust & GPUI Architecture"),
            username: Some(CompactString::const_new("luxury_gpui")),
            bio: CompactString::const_new("Pure-Rust GPUI client engineering & PGO tuning"),
            preview: CompactString::const_new("Zero-copy SoA timeline & MessageShot PNG benchmark"),
            time_label: CompactString::const_new("14:18"),
            last_message_unix: base_ts - 120,
            unread_count: 3,
            unread_mentions: 1,
            flags: DialogRowFlags::PINNED,
            status_label: CompactString::const_new("1,420 members"),
            is_admin: ToggleState::Enabled,
            action_label: Some(CompactString::const_new("typing...")),
            folder_ids: vec![0, 1],
        },
        DialogEntry {
            peer: peers.channel,
            topic: TopicId::NONE,
            title: CompactString::const_new("LuxuryGram Updates"),
            username: Some(CompactString::const_new("luxurygram_news")),
            bio: CompactString::const_new("Official architecture & Pure-Rust GPUI releases"),
            preview: CompactString::const_new("Pure-Rust engine & SoA timeline online."),
            time_label: CompactString::const_new("13:05"),
            last_message_unix: base_ts - 4_500,
            unread_count: 1,
            unread_mentions: 0,
            flags: DialogRowFlags::empty(),
            status_label: CompactString::const_new("48,200 subscribers"),
            is_admin: ToggleState::Enabled,
            action_label: None,
            folder_ids: vec![0, 2],
        },
    ]
}

fn seed_secondary_dialogs(peers: &PreviewPeers, base_ts: i64) -> Vec<DialogEntry> {
    vec![
        DialogEntry {
            peer: peers.music,
            topic: TopicId::NONE,
            title: CompactString::const_new("Luxury Music Studio"),
            username: Some(CompactString::const_new("luxury_audio")),
            bio: CompactString::const_new("Lossless covers & adaptive palette swatches"),
            preview: CompactString::const_new("Midnight Silk (Lossless) uploaded"),
            time_label: CompactString::const_new("12:40"),
            last_message_unix: base_ts - 6_000,
            unread_count: 0,
            unread_mentions: 0,
            flags: DialogRowFlags::MUTED,
            status_label: CompactString::const_new("12,400 subscribers"),
            is_admin: ToggleState::Enabled,
            action_label: None,
            folder_ids: vec![0, 2],
        },
        DialogEntry {
            peer: peers.bot,
            topic: TopicId::NONE,
            title: CompactString::const_new("Luxury Companion Bot"),
            username: Some(CompactString::const_new("LuxuryAssistantBot")),
            bio: CompactString::const_new("Diagnostics, filter sync, and settings cloud backup"),
            preview: CompactString::const_new("/status — all DC WebSocket transports healthy"),
            time_label: CompactString::const_new("11:12"),
            last_message_unix: base_ts - 11_000,
            unread_count: 0,
            unread_mentions: 0,
            flags: DialogRowFlags::IS_BOT,
            status_label: CompactString::const_new("bot"),
            is_admin: ToggleState::Disabled,
            action_label: None,
            folder_ids: vec![0, 3],
        },
        DialogEntry {
            peer: peers.saved,
            topic: TopicId::NONE,
            title: CompactString::const_new("Saved Messages"),
            username: None,
            bio: CompactString::const_new("Encrypted notes & settings backup archive"),
            preview: CompactString::const_new("LuxurySettings JSON backup ready"),
            time_label: CompactString::const_new("09:30"),
            last_message_unix: base_ts - 17_000,
            unread_count: 0,
            unread_mentions: 0,
            flags: DialogRowFlags::IS_CONTACT
                | DialogRowFlags::LAST_OUT
                | DialogRowFlags::LAST_READ,
            status_label: CompactString::const_new("last seen recently"),
            is_admin: ToggleState::Disabled,
            action_label: None,
            folder_ids: vec![0, 1],
        },
        DialogEntry {
            peer: PeerId::try_new(-1_001_777_999_000).expect("-1001777999000 != 0"),
            topic: TopicId::NONE,
            title: CompactString::const_new("Legacy Releases Archive"),
            username: Some(CompactString::const_new("luxury_archive")),
            bio: CompactString::const_new("Archived build logs and superseded release notes"),
            preview: CompactString::const_new("v1.0.18 archived package checksums"),
            time_label: CompactString::const_new("Yesterday"),
            last_message_unix: base_ts - 86_400,
            unread_count: 2,
            unread_mentions: 0,
            flags: DialogRowFlags::IS_ARCHIVED | DialogRowFlags::MUTED,
            status_label: CompactString::const_new("archived"),
            is_admin: ToggleState::Disabled,
            action_label: None,
            folder_ids: Vec::new(),
        },
    ]
}

fn seed_downloads(
    acc_id: AccountId,
    acc_alt: AccountId,
    peers: &PreviewPeers,
) -> Vec<DownloadItemSnapshot> {
    let base_ts = 1_760_000_000_i64;
    vec![
        DownloadItemSnapshot {
            id: FullMsgId::new(peers.alice, MsgId::try_new(108).expect("108 != 0")),
            account: acc_id,
            category: DownloadCategory::Other,
            file_name: CompactString::const_new("LuxuryGram_SoA_Spec.pdf"),
            mime_type: CompactString::const_new("application/pdf"),
            total_bytes: 2_480_128,
            downloaded_bytes: 2_480_128,
            status: DownloadStatus::Completed,
            local_path: Some("downloads/LuxuryGram_SoA_Spec.pdf".to_owned()),
            timestamp_unix: base_ts - 600,
        },
        DownloadItemSnapshot {
            id: FullMsgId::new(peers.alice, MsgId::try_new(104).expect("104 != 0")),
            account: acc_id,
            category: DownloadCategory::Video,
            file_name: CompactString::const_new("gpui_scroll_120fps.mp4"),
            mime_type: CompactString::const_new("video/mp4"),
            total_bytes: 4_812_900,
            downloaded_bytes: 3_120_000,
            status: DownloadStatus::Downloading,
            local_path: None,
            timestamp_unix: base_ts - 300,
        },
        DownloadItemSnapshot {
            id: FullMsgId::new(peers.music, MsgId::try_new(105).expect("105 != 0")),
            account: acc_alt,
            category: DownloadCategory::Music,
            file_name: CompactString::const_new("Midnight_Silk_Lossless.flac"),
            mime_type: CompactString::const_new("audio/flac"),
            total_bytes: 24_500_000,
            downloaded_bytes: 9_800_000,
            status: DownloadStatus::Paused,
            local_path: None,
            timestamp_unix: base_ts - 150,
        },
        DownloadItemSnapshot {
            id: FullMsgId::new(peers.alice, MsgId::try_new(103).expect("103 != 0")),
            account: acc_id,
            category: DownloadCategory::Compressed,
            file_name: CompactString::const_new("luxury_theme_showcase.png"),
            mime_type: CompactString::const_new("image/png"),
            total_bytes: 384_120,
            downloaded_bytes: 384_120,
            status: DownloadStatus::Completed,
            local_path: Some("cache://media/100042_103".to_owned()),
            timestamp_unix: base_ts - 780,
        },
    ]
}

fn seed_funstat(peer: PeerId) -> FunStatSnapshot {
    FunStatSnapshot {
        peer: Some(peer),
        loading: false,
        reputation_label: CompactString::const_new("Trusted (+48)"),
        summary_chips: Arc::from([
            CompactString::const_new("Groups: 19"),
            CompactString::const_new("Messages: 4,210"),
            CompactString::const_new("Gifts: 6"),
        ]),
        paid_endpoints_json: None,
        history_items: Arc::from([
            FunStatSummaryItem {
                label: CompactString::const_new("Display Name"),
                value: CompactString::const_new("Elena Voronova"),
                detail: Some(CompactString::const_new("Previously: Elena V.")),
            },
            FunStatSummaryItem {
                label: CompactString::const_new("Username"),
                value: CompactString::const_new("@elena_v"),
                detail: Some(CompactString::const_new("Verified 240d")),
            },
        ]),
        error_summary: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_seed_initials_locale_and_archived_sample() {
        let peers = PreviewPeers {
            alice: PeerId::try_new(100_042).expect("100042 != 0"),
            group: PeerId::try_new(-1_001_444_111_222).expect("group != 0"),
            channel: PeerId::try_new(-1_001_555_000_123).expect("channel != 0"),
            music: PeerId::try_new(-1_001_666_888_777).expect("music != 0"),
            bot: PeerId::try_new(777_001).expect("bot != 0"),
            saved: PeerId::try_new(PREVIEW_PRIMARY_ACCOUNT_ID).expect("saved != 0"),
        };
        let avatars = seed_preview_avatars(&peers);
        assert_eq!(avatars.len(), 1, "only Alice keeps portrait avatar bytes");
        assert!(avatars.contains_key(&peers.alice), "Alice avatar seeded");

        let (mut folders_en, mut dialogs) = (Vec::new(), Vec::new());
        seed_folders_and_dialogs(&peers, Locale::En, &mut folders_en, &mut dialogs);
        assert_eq!(folders_en[0].title, "All Chats", "EN All Chats title");

        let (mut folders_ru, mut dialogs_ru) = (Vec::new(), Vec::new());
        seed_folders_and_dialogs(&peers, Locale::Ru, &mut folders_ru, &mut dialogs_ru);
        assert_eq!(folders_ru[0].title, "Все чаты", "RU Все чаты title");

        let archived = dialogs
            .iter()
            .filter(|d| d.flags.contains(DialogRowFlags::IS_ARCHIVED))
            .count();
        let active = dialogs.len() - archived;
        assert_eq!(active, 6, "6 non-archived preview dialogs kept");
        assert_eq!(archived, 1, "1 archived preview sample seeded");
    }
}
