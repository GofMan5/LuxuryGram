//! Pre-login preview workspace seeding and immutable [`UiSnapshot`] projection helpers
//! shared by [`crate::engine::CoreEngine`].

use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use foldhash::HashMap;
use luxurygram_domain::{
    AccountId, AuthState, ConnectionPhase, ControlCenterSnapshot, DcId, DialogFilterBar,
    DialogRowFlags, DialogRowSnapshot, DialogSortMode, DownloadsSnapshot, FolderSpec, FullMsgId,
    FunStatSnapshot, GeneralToggles, InspectorSnapshot, LuxurySettings, MessageRowSnapshot, PeerId,
    PeerKind, PlayerSnapshot, ProxyConfig, ShowPeerIdMode, SpyToggles, TelemetrySnapshot,
    ToggleState, TopicId, UiSnapshot, WsTransportMode,
};
use luxurygram_l10n::{Locale, format_peer_id};

use crate::accounts::{CounterVisibility, MultiAccountManager};
use crate::engine_folders::{
    collect_dialog_folder_tags, compute_folder_badge, matches_folder, sanitize_single_line,
};
use crate::filters::FilterEngine;
use crate::ghost::{GhostEngine, ProxyPresence};
use crate::timeline::{FilterDisplayMode, TimelineManager, TimestampPrecision};
use crate::watcher::{AntiRecallAndWatcher, WatchedDialogState};
use crate::webapp_proxy::{UpstreamProxyMode, WebAppProxyConfig};

/// Mutable dialog metadata entry maintained by `CoreEngine`.
#[derive(Debug, Clone)]
pub(crate) struct DialogEntry {
    pub(crate) peer: PeerId,
    pub(crate) topic: TopicId,
    pub(crate) title: CompactString,
    pub(crate) username: Option<CompactString>,
    pub(crate) bio: CompactString,
    pub(crate) preview: CompactString,
    pub(crate) time_label: CompactString,
    pub(crate) last_message_unix: i64,
    pub(crate) unread_count: u32,
    pub(crate) unread_mentions: u32,
    pub(crate) flags: DialogRowFlags,
    pub(crate) status_label: CompactString,
    pub(crate) is_admin: ToggleState,
    pub(crate) action_label: Option<CompactString>,
    pub(crate) folder_ids: Vec<i32>,
}

/// Converts `LuxurySettings` locale string (`"en"` / `"ru"`) to [`Locale`].
#[must_use]
pub(crate) fn resolve_locale(settings: &LuxurySettings) -> Locale {
    if settings.locale_code.eq_ignore_ascii_case("ru") {
        Locale::Ru
    } else {
        Locale::En
    }
}

/// Formats a [`PeerId`] pill according to [`ShowPeerIdMode`].
#[must_use]
pub(crate) fn format_peer_id_pill(peer: PeerId, mode: ShowPeerIdMode) -> Option<CompactString> {
    match mode {
        ShowPeerIdMode::Hidden => None,
        ShowPeerIdMode::TelegramApi => {
            let api_raw = match peer.kind() {
                PeerKind::BasicGroup => peer.get().saturating_neg(),
                PeerKind::ChannelOrSupergroup => peer
                    .get()
                    .saturating_neg()
                    .saturating_sub(1_000_000_000_000),
                _ => peer.get(),
            };
            Some(format_peer_id(api_raw))
        }
        _ => Some(format_peer_id(peer.get())),
    }
}

/// Derives `WebAppProxyConfig` from persisted [`LuxurySettings`].
#[must_use]
pub(crate) fn proxy_to_webapp_config(settings: &LuxurySettings) -> WebAppProxyConfig {
    let dpi_bypass = if settings
        .general
        .contains(GeneralToggles::WEBAPP_PROXY_BYPASS)
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let mut cfg = WebAppProxyConfig {
        dpi_bypass,
        ..Default::default()
    };
    match &settings.proxy {
        ProxyConfig::Socks5 { host, port, auth } => {
            cfg.upstream_mode = UpstreamProxyMode::Socks5;
            cfg.upstream_host = host.to_string();
            cfg.upstream_port = *port;
            if let Some(creds) = auth {
                cfg.upstream_username = creds.username.to_string();
                cfg.upstream_password = creds.password.to_string();
            }
        }
        ProxyConfig::Http { host, port, auth } => {
            cfg.upstream_mode = UpstreamProxyMode::Http;
            cfg.upstream_host = host.to_string();
            cfg.upstream_port = *port;
            if let Some(creds) = auth {
                cfg.upstream_username = creds.username.to_string();
                cfg.upstream_password = creds.password.to_string();
            }
        }
        _ => {}
    }
    cfg
}

/// Maps persisted [`ProxyConfig`] to [`ProxyPresence`] for Ghost scheduling math.
#[must_use]
pub(crate) const fn proxy_presence(proxy: &ProxyConfig) -> ProxyPresence {
    if proxy.is_explicit_proxy() {
        ProxyPresence::Proxied
    } else {
        ProxyPresence::Direct
    }
}

/// Resolves live [`ConnectionPhase`] from account network power and WebSocket mode.
#[must_use]
pub(crate) fn compute_connection_phase(
    settings: &LuxurySettings,
    accounts: &MultiAccountManager,
    active: Option<AccountId>,
    auth: &AuthState,
    rtt_ms: u32,
) -> ConnectionPhase {
    if let Some(acc) = active
        && accounts.is_powered_off(acc)
    {
        return ConnectionPhase::PoweredOff;
    }
    if !matches!(auth, AuthState::Authorized { .. }) || rtt_ms == 0 {
        return ConnectionPhase::Connecting;
    }
    let dc_id = active
        .and_then(|id| accounts.get(id))
        .map_or(DcId::DC1, |p| p.home_dc);
    ConnectionPhase::Connected {
        via_websocket: !matches!(settings.ws_transport_mode, WsTransportMode::Off)
            && !settings.proxy.is_explicit_proxy(),
        dc_id,
        rtt_ms,
    }
}

/// Mutable state view passed into snapshot assembly so we keep argument count compact.
pub(crate) struct SnapshotInputs<'a> {
    pub(crate) auth: &'a AuthState,
    pub(crate) accounts: &'a MultiAccountManager,
    pub(crate) ghost: &'a GhostEngine,
    pub(crate) timeline: &'a TimelineManager,
    pub(crate) watcher: &'a AntiRecallAndWatcher,
    pub(crate) filters: &'a FilterEngine,
    pub(crate) settings: &'a LuxurySettings,
    pub(crate) folders: &'a [FolderSpec],
    pub(crate) dialogs: &'a [DialogEntry],
    pub(crate) active_folder_id: i32,
    pub(crate) active_chat: Option<PeerId>,
    pub(crate) active_topic: TopicId,
    pub(crate) revision_counts: &'a HashMap<FullMsgId, u16>,
    pub(crate) translations: &'a HashMap<FullMsgId, CompactString>,
    pub(crate) rekeys: Arc<[(FullMsgId, FullMsgId)]>,
    pub(crate) avatars: &'a HashMap<PeerId, Bytes>,
    pub(crate) media_thumbs: &'a HashMap<FullMsgId, Bytes>,
    pub(crate) downloads: DownloadsSnapshot,
    pub(crate) player: PlayerSnapshot,
    pub(crate) funstat: FunStatSnapshot,
    pub(crate) hidden_entries_revealed: ToggleState,
    pub(crate) telemetry: TelemetrySnapshot,
    pub(crate) last_rtt_ms: u32,
}

/// Projects all engine subsystems into a single immutable [`UiSnapshot`].
#[must_use]
pub(crate) fn build_ui_snapshot(inputs: SnapshotInputs<'_>) -> UiSnapshot {
    let active_account = inputs.accounts.active_account();
    let counter_vis = if inputs
        .settings
        .general
        .contains(GeneralToggles::HIDE_NOTIFICATION_COUNTERS)
    {
        CounterVisibility::Hidden
    } else {
        CounterVisibility::Visible
    };
    let folders = project_folder_rows(inputs.folders, inputs.dialogs, inputs.settings, counter_vis);
    let dialogs = project_dialog_rows(&inputs, active_account, counter_vis);

    let precision = if inputs
        .settings
        .general
        .contains(GeneralToggles::SHOW_MESSAGE_SECONDS)
    {
        TimestampPrecision::Seconds
    } else {
        TimestampPrecision::Minutes
    };

    let messages: Arc<[MessageRowSnapshot]> = if let Some(peer) = inputs.active_chat {
        inputs.timeline.build_snapshot_rows_cached(
            &crate::timeline::TimelineSnapshotQuery {
                peer,
                topic: inputs.active_topic,
                precision,
                filter_mode: FilterDisplayMode::HideFiltered,
                revision_counts: inputs.revision_counts,
                translations: inputs.translations,
                utc_offset_seconds: 0,
            },
            Some(inputs.avatars),
            Some(inputs.media_thumbs),
        )
    } else {
        Arc::from([])
    };

    let inspector = build_inspector_snapshot(&inputs, precision);
    let effective_ghost = inputs.ghost.effective_profile(active_account).flags;
    let connection = compute_connection_phase(
        inputs.settings,
        inputs.accounts,
        active_account,
        inputs.auth,
        inputs.last_rtt_ms,
    );

    let mut telemetry = inputs.telemetry;
    telemetry.rendered_feed_rows = messages.len();
    telemetry.total_feed_rows = messages.len();

    let accounts_slice: Arc<[luxurygram_domain::AccountProfile]> =
        if inputs.hidden_entries_revealed.is_enabled() {
            Arc::from(inputs.accounts.accounts().to_vec())
        } else {
            Arc::from(
                inputs
                    .accounts
                    .accounts()
                    .iter()
                    .filter(|acc| !inputs.settings.hidden_accounts.contains(&acc.id))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        };

    UiSnapshot {
        generation: 0,
        auth: inputs.auth.clone(),
        accounts: accounts_slice,
        active_account,
        connection,
        folders: Arc::from(folders),
        active_folder_id: inputs.active_folder_id,
        dialogs: Arc::from(dialogs),
        active_chat: inputs.active_chat,
        active_topic: inputs.active_topic,
        messages,
        rekeys: inputs.rekeys,
        inspector,
        control_center: ControlCenterSnapshot {
            settings: inputs.settings.clone(),
            filters: Arc::from(inputs.filters.specs().to_vec()),
            effective_ghost,
        },
        downloads: inputs.downloads,
        player: inputs.player,
        funstat: inputs.funstat,
        dialog_sort_mode: inputs.settings.dialog_sort_mode,
        dialog_filter_bar: inputs.settings.dialog_filter_bar,
        hidden_entries_revealed: inputs.hidden_entries_revealed.is_enabled(),
        telemetry,
    }
}

fn project_folder_rows(
    folders: &[FolderSpec],
    dialogs: &[DialogEntry],
    settings: &LuxurySettings,
    counter_vis: CounterVisibility,
) -> Vec<FolderSpec> {
    let locale = resolve_locale(settings);
    let hide_all_folder = settings
        .general
        .contains(GeneralToggles::HIDE_ALL_CHATS_FOLDER);
    folders
        .iter()
        .filter(|folder| !(hide_all_folder && folder.id == 0))
        .cloned()
        .map(|mut folder| {
            if folder.id == 0 && (folder.title == "All Chats" || folder.title == "Все чаты")
            {
                folder.title = CompactString::const_new(if locale == Locale::Ru {
                    "Все чаты"
                } else {
                    "All Chats"
                });
            }
            if counter_vis == CounterVisibility::Hidden {
                folder.unread_count = 0;
                folder.has_unmuted_unread = false;
            } else {
                let (unread, has_unmuted) = compute_folder_badge(dialogs, &folder);
                folder.unread_count = unread;
                folder.has_unmuted_unread = has_unmuted;
            }
            folder
        })
        .collect()
}

fn project_dialog_rows(
    inputs: &SnapshotInputs<'_>,
    active_account: Option<AccountId>,
    counter_vis: CounterVisibility,
) -> Vec<DialogRowSnapshot> {
    let hide_counters = counter_vis == CounterVisibility::Hidden;
    let revealed = inputs.hidden_entries_revealed.is_enabled();
    let active_folder = inputs
        .folders
        .iter()
        .find(|f| f.id == inputs.active_folder_id);

    let mut filtered: Vec<&DialogEntry> = inputs
        .dialogs
        .iter()
        .filter(|d| match active_folder {
            Some(folder) => matches_folder(d, folder),
            None => inputs.active_folder_id == 0 && !d.flags.contains(DialogRowFlags::IS_ARCHIVED),
        })
        .filter(|d| revealed || !inputs.settings.hidden_chats.contains(&d.peer))
        .filter(|d| match inputs.settings.dialog_filter_bar {
            DialogFilterBar::Unread => d.unread_count > 0 || d.unread_mentions > 0,
            DialogFilterBar::AdminsOnly => d.is_admin.is_enabled(),
            _ => true,
        })
        .collect();

    let is_folder_pinned = |d: &DialogEntry| -> bool {
        if let Some(folder) = active_folder
            && folder.id != 0
        {
            folder.pinned_peers.contains(&d.peer)
        } else {
            d.flags.contains(DialogRowFlags::PINNED)
        }
    };

    match inputs.settings.dialog_sort_mode {
        DialogSortMode::Default => {
            filtered.sort_by_key(|d| !is_folder_pinned(d));
        }
        DialogSortMode::DateNewestFirst => {
            filtered.sort_by(|a, b| {
                b.last_message_unix
                    .cmp(&a.last_message_unix)
                    .then_with(|| a.peer.get().cmp(&b.peer.get()))
            });
        }
        DialogSortMode::DateOldestFirst => {
            filtered.sort_by(|a, b| {
                a.last_message_unix
                    .cmp(&b.last_message_unix)
                    .then_with(|| a.peer.get().cmp(&b.peer.get()))
            });
        }
        _ => {}
    }

    filtered
        .into_iter()
        .map(|d| {
            let mut flags = d.flags;
            flags.set(DialogRowFlags::PINNED, is_folder_pinned(d));
            if let Some(acc) = active_account {
                let watched = inputs.watcher.is_watched(acc, d.peer) == WatchedDialogState::Watched;
                flags.set(DialogRowFlags::WATCHED, watched);
            }
            let streamer = inputs.settings.spy.contains(SpyToggles::STREAMER_MODE);
            DialogRowSnapshot {
                peer: d.peer,
                topic: d.topic,
                title: d.title.clone(),
                preview: if streamer {
                    CompactString::const_new("[hidden in streamer mode]")
                } else {
                    sanitize_single_line(&d.preview)
                },
                time_label: d.time_label.clone(),
                unread_count: if hide_counters { 0 } else { d.unread_count },
                unread_mentions: if hide_counters { 0 } else { d.unread_mentions },
                flags,
                action_label: d.action_label.clone(),
                status_label: d.status_label.clone(),
                folder_tags: collect_dialog_folder_tags(d, inputs.folders),
                avatar_bytes: inputs.avatars.get(&d.peer).cloned(),
            }
        })
        .collect()
}

fn build_inspector_snapshot(
    inputs: &SnapshotInputs<'_>,
    precision: TimestampPrecision,
) -> InspectorSnapshot {
    let Some(peer) = inputs.active_chat else {
        return InspectorSnapshot::default();
    };
    let dialog = inputs.dialogs.iter().find(|d| d.peer == peer);
    let title = dialog.map_or_else(|| CompactString::from("Chat"), |d| d.title.clone());
    let username = dialog.and_then(|d| d.username.clone());
    let bio = dialog.map_or_else(CompactString::default, |d| d.bio.clone());

    let (deleted_history, watcher_events, online_sessions) =
        if let Some(acc) = inputs.accounts.active_account() {
            let scope =
                luxurygram_domain::ArchiveTopicScope::TopicWithLegacyFallback(inputs.active_topic);
            let deleted_rows: Vec<MessageRowSnapshot> = inputs
                .watcher
                .query_deleted(acc, peer, scope)
                .into_iter()
                .map(|entry| {
                    let rec = &entry.record;
                    MessageRowSnapshot {
                        id: rec.id,
                        sender: rec.sender,
                        sender_name: rec.sender_name.clone(),
                        time_label: crate::message_details::format_clock_time(
                            rec.date_unix,
                            0,
                            precision,
                        ),
                        date_label: crate::message_details::format_calendar_date(rec.date_unix, 0),
                        show_date_header: false,
                        first_in_group: true,
                        flags: rec.flags,
                        reply_preview: None,
                        text: rec.text.clone(),
                        entities: rec.entities.clone(),
                        reactions: rec.reactions.clone(),
                        revision_count: inputs.revision_counts.get(&rec.id).copied().unwrap_or(0),
                        translated_text: None,
                        media: rec.media.clone(),
                        avatar_bytes: inputs.avatars.get(&rec.sender).cloned(),
                        media_bytes: inputs
                            .media_thumbs
                            .get(&rec.id)
                            .cloned()
                            .or_else(|| rec.media.as_ref().and_then(|m| m.thumbnail_bytes.clone())),
                    }
                })
                .collect();
            (
                Arc::from(deleted_rows),
                Arc::from(inputs.watcher.watch_events(acc, peer)),
                Arc::from(inputs.watcher.online_sessions(acc, peer)),
            )
        } else {
            (Arc::from([]), Arc::from([]), Arc::from([]))
        };

    InspectorSnapshot {
        peer: Some(peer),
        title,
        username,
        formatted_peer_id: format_peer_id_pill(peer, inputs.settings.show_peer_id),
        bio,
        deleted_history,
        watcher_events,
        online_sessions,
    }
}
