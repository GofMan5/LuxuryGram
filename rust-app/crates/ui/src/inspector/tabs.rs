//! Telegram Desktop-faithful flat Profile Info body inside the right inspector drawer:
//! `76px` circular avatar + identity header, sleek 3-tile quick actions, icon+subtitle detail rows,
//! `8px` `tdesktop` recessed section dividers, and clickable shared/Anti-Recall/Watcher counter rows.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::SpyToggles;
use luxurygram_domain::{
    CoreCommand, DialogRowFlags, DialogRowSnapshot, FullMsgId, MediaAttachmentKind, PeerId,
    ToggleState, UiSnapshot,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::InspectorActions;
use crate::callbacks::UiValueCallback;
use crate::components::widgets::{
    AvatarWatchRing, PeerStatusDot, peer_avatar, tdesktop_section_divider,
};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modals::render_funstat_profile_card;
use crate::state::{ActiveOverlay, InspectorTab};
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_profile_tab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let open_fs = Rc::clone(&actions.on_open_overlay);
    let open_funstat_cb: UiValueCallback<PeerId> =
        Rc::new(move |peer, window, cx| open_fs(ActiveOverlay::FunStatModal(peer), window, cx));
    let funstat_card = render_funstat_profile_card(
        snapshot,
        ToggleState::Disabled,
        theme,
        &actions.on_command,
        &open_funstat_cb,
    );

    let mut col = div()
        .flex()
        .flex_col()
        .w_full()
        .child(render_profile_hero(snapshot, locale, theme, actions))
        .child(render_profile_details(snapshot, locale, theme))
        .child(tdesktop_section_divider(theme))
        .child(render_profile_nav_list(snapshot, locale, theme, actions));

    if let Some(fs_card) = funstat_card {
        col = col
            .child(tdesktop_section_divider(theme))
            .child(div().p(theme.scaled_px(14.0)).child(fs_card));
    }

    col
}

fn find_first_media_id(snapshot: &UiSnapshot) -> Option<FullMsgId> {
    snapshot.messages.iter().rev().find_map(|m| {
        m.media
            .as_ref()
            .filter(|meta| {
                matches!(
                    meta.kind,
                    MediaAttachmentKind::Photo
                        | MediaAttachmentKind::Video
                        | MediaAttachmentKind::VideoNote
                )
            })
            .map(|_| m.id)
    })
}

fn count_shared_media_items(snapshot: &UiSnapshot) -> usize {
    snapshot
        .messages
        .iter()
        .filter(|m| {
            m.media.as_ref().is_some_and(|meta| {
                matches!(
                    meta.kind,
                    MediaAttachmentKind::Photo
                        | MediaAttachmentKind::Video
                        | MediaAttachmentKind::Document
                        | MediaAttachmentKind::Voice
                        | MediaAttachmentKind::VideoNote
                )
            })
        })
        .count()
}

fn render_profile_nav_list(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let info = &snapshot.inspector;
    let first_media_id = find_first_media_id(snapshot);
    let media_count = count_shared_media_items(snapshot);
    let edited_count = snapshot
        .messages
        .iter()
        .filter(|m| m.revision_count > 0)
        .count()
        .max(info.watcher_events.len());

    let on_deleted = Rc::clone(&actions.on_select_tab);
    let on_edits = Rc::clone(&actions.on_select_tab);
    let on_watcher = Rc::clone(&actions.on_select_tab);
    let open_media = Rc::clone(&actions.on_open_overlay);
    let open_watcher_modal = Rc::clone(&actions.on_open_overlay);
    let open_funstat_row = Rc::clone(&actions.on_open_overlay);
    let target_peer = info.peer;

    div()
        .flex()
        .flex_col()
        .w_full()
        .py(theme.scaled_px(6.0))
        .child(profile_nav_row(
            "inspector-nav-media",
            UiIconRef::new(common_icons::MEDIA, "🖼", theme.scaled(18.0)),
            match locale {
                Locale::Ru => "Медиа и файлы",
                _ => "Shared Media & Files",
            },
            SharedString::from(media_count.to_string()),
            theme,
            move |window, cx| {
                let target = first_media_id
                    .map_or(ActiveOverlay::DownloadsModal, ActiveOverlay::MediaViewer);
                open_media(target, window, cx);
            },
        ))
        .child(profile_nav_row(
            "inspector-nav-deleted",
            UiIconRef::new(luxury_icons::TRASH_BIN, "🗑", theme.scaled(18.0)),
            match locale {
                Locale::Ru => "Сохранённые удалённые",
                _ => "Saved Deleted Messages",
            },
            SharedString::from(info.deleted_history.len().to_string()),
            theme,
            move |window, cx| on_deleted(InspectorTab::DeletedHistory, window, cx),
        ))
        .child(profile_nav_row(
            "inspector-nav-edits",
            UiIconRef::new(luxury_icons::EDITS_HISTORY, "✎", theme.scaled(18.0)),
            match locale {
                Locale::Ru => "История редактирований",
                _ => "Edit Revisions",
            },
            SharedString::from(edited_count.to_string()),
            theme,
            move |window, cx| on_edits(InspectorTab::EditsHistory, window, cx),
        ))
        .child(profile_nav_row(
            "inspector-nav-watcher",
            UiIconRef::new(common_icons::EYE, "👁", theme.scaled(18.0)),
            lookup(locale, LangKey::WatcherTitle),
            SharedString::from(info.online_sessions.len().to_string()),
            theme,
            move |window, cx| on_watcher(InspectorTab::Watcher, window, cx),
        ))
        .child(profile_nav_row(
            "inspector-nav-watcher-modal",
            UiIconRef::new(
                common_icons::SECTION_NOTIFICATIONS,
                "📜",
                theme.scaled(18.0),
            ),
            match locale {
                Locale::Ru => "Журнал активности и сессии",
                _ => "Watcher Activity Log",
            },
            SharedString::from("→"),
            theme,
            move |window, cx| open_watcher_modal(ActiveOverlay::WatcherModal, window, cx),
        ))
        .when_some(target_peer, |el, peer| {
            el.child(profile_nav_row(
                "inspector-nav-funstat-modal",
                UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", theme.scaled(18.0)),
                "FunStat",
                SharedString::from("→"),
                theme,
                move |window, cx| {
                    open_funstat_row(ActiveOverlay::FunStatModal(peer), window, cx);
                },
            ))
        })
}

fn render_profile_hero(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let info = &snapshot.inspector;
    let peer_raw = info.peer.map_or(0, PeerId::get);
    let streamer_mode = snapshot
        .control_center
        .settings
        .spy
        .contains(SpyToggles::STREAMER_MODE);
    let dialog: Option<&DialogRowSnapshot> = snapshot
        .active_chat
        .and_then(|peer| snapshot.dialogs.iter().find(|d| d.peer == peer));
    let watched = dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::WATCHED));
    let is_online = dialog.is_some_and(|d| d.flags.contains(DialogRowFlags::ONLINE));
    let privacy = if streamer_mode {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let watch_state = if watched {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let status_sub = resolve_inspector_status(dialog, privacy, locale);
    let watch_ring = if watched {
        AvatarWatchRing::Watched
    } else {
        AvatarWatchRing::Inactive
    };
    let status_dot = if is_online && !streamer_mode {
        PeerStatusDot::Online
    } else {
        PeerStatusDot::Offline
    };
    let display_title = if streamer_mode {
        "Hidden in Streamer Mode"
    } else {
        info.title.as_str()
    };
    let avatar_bytes = if streamer_mode {
        None
    } else {
        dialog.and_then(|d| d.avatar_bytes.as_deref())
    };
    let tiles = render_profile_action_tiles(info.peer, watch_state, locale, theme, actions);

    div()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .px(theme.scaled_px(18.0))
        .pt(theme.scaled_px(18.0))
        .pb(theme.scaled_px(14.0))
        .gap(theme.scaled_px(12.0))
        .child(peer_avatar(
            peer_raw,
            display_title,
            avatar_bytes,
            theme.scaled(76.0),
            status_dot,
            watch_ring,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .w_full()
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(16.5))
                        .font_weight(FontWeight::BOLD)
                        .child(display_title.to_owned()),
                )
                .child(
                    div()
                        .text_color(if is_online && !streamer_mode {
                            theme.accent_hover
                        } else {
                            theme.text_muted
                        })
                        .text_size(theme.scaled_px(12.5))
                        .child(status_sub),
                ),
        )
        .child(tiles)
}

fn render_profile_details(snapshot: &UiSnapshot, locale: Locale, theme: &LuxuryTheme) -> Div {
    let info = &snapshot.inspector;
    let streamer_mode = snapshot
        .control_center
        .settings
        .spy
        .contains(SpyToggles::STREAMER_MODE);
    if streamer_mode {
        return div();
    }

    let mut rows = div()
        .flex()
        .flex_col()
        .w_full()
        .border_t_1()
        .border_color(theme.border_subtle)
        .py(theme.scaled_px(6.0));

    if !info.bio.is_empty() {
        rows = rows.child(profile_detail_row(
            UiIconRef::new(common_icons::SECTION_INFO, "ℹ", theme.scaled(18.0)),
            match locale {
                Locale::Ru => "О себе",
                _ => "Bio",
            },
            info.bio.as_str(),
            theme.text_primary,
            theme,
        ));
    }
    if let Some(uname) = info.username.as_deref() {
        rows = rows.child(profile_detail_row(
            UiIconRef::new(common_icons::PROFILE, "@", theme.scaled(18.0)),
            match locale {
                Locale::Ru => "Имя пользователя",
                _ => "Username",
            },
            &format!("@{uname}"),
            theme.active_text,
            theme,
        ));
    }
    if let Some(pid) = info.formatted_peer_id.as_deref() {
        rows = rows.child(profile_detail_row(
            UiIconRef::new(common_icons::SECTION_SETTINGS, "#", theme.scaled(18.0)),
            "ID",
            pid,
            theme.text_primary,
            theme,
        ));
    }
    rows
}

fn resolve_inspector_status(
    dialog: Option<&DialogRowSnapshot>,
    streamer_hidden: ToggleState,
    locale: Locale,
) -> String {
    if streamer_hidden.is_enabled() {
        return match locale {
            Locale::Ru => "скрыт (Streamer Mode)".to_owned(),
            _ => "hidden (Streamer Mode)".to_owned(),
        };
    }
    if let Some(d) = dialog {
        if !d.status_label.trim().is_empty() {
            return d.status_label.to_string();
        }
        if d.flags.contains(DialogRowFlags::ONLINE) {
            return match locale {
                Locale::Ru => "в сети".to_owned(),
                _ => "online".to_owned(),
            };
        }
    }
    match locale {
        Locale::Ru => "был(а) недавно".to_owned(),
        _ => "last seen recently".to_owned(),
    }
}

fn render_profile_action_tiles(
    peer: Option<PeerId>,
    watch_state: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &InspectorActions,
) -> Div {
    let watched = watch_state.is_enabled();
    let emit_watch = Rc::clone(&actions.on_command);
    let open_search = Rc::clone(&actions.on_open_overlay);
    let open_funstat = Rc::clone(&actions.on_open_overlay);
    let next_watch = if watched {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };
    let watch_label = match locale {
        Locale::Ru if watched => "Слежка",
        Locale::Ru => "Следить",
        _ if watched => "Watching",
        _ => "Watch",
    };
    let search_label = match locale {
        Locale::Ru => "Поиск",
        _ => "Search",
    };

    div()
        .flex()
        .items_center()
        .gap(theme.scaled_px(8.0))
        .w_full()
        .child(profile_action_tile(
            "inspector-tile-search",
            UiIconRef::new(common_icons::SEARCH, "⌕", theme.scaled(18.0)),
            search_label,
            theme.input_bg,
            theme.text_primary,
            theme,
            move |window, cx| open_search(ActiveOverlay::CommandPalette, window, cx),
        ))
        .child(profile_action_tile(
            "inspector-tile-watch",
            UiIconRef::new(common_icons::EYE, "👁", theme.scaled(18.0)),
            watch_label,
            if watched {
                with_alpha(theme.accent, 0.18)
            } else {
                theme.input_bg
            },
            if watched {
                theme.active_text
            } else {
                theme.text_primary
            },
            theme,
            move |_, _| {
                if let Some(p) = peer {
                    emit_watch(CoreCommand::SetWatchChat {
                        peer: p,
                        state: next_watch,
                    });
                }
            },
        ))
        .child(profile_action_tile(
            "inspector-tile-funstat",
            UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", theme.scaled(18.0)),
            "FunStat",
            theme.input_bg,
            theme.text_primary,
            theme,
            move |window, cx| {
                if let Some(p) = peer {
                    open_funstat(ActiveOverlay::FunStatModal(p), window, cx);
                }
            },
        ))
}

fn profile_action_tile(
    id: &'static str,
    icon: UiIconRef,
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme.scaled_px(4.0))
        .h(theme.scaled_px(52.0))
        .px(theme.scaled_px(6.0))
        .rounded(px(9.0))
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(render_ui_icon(icon, fg))
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_color(fg)
                .text_size(theme.scaled_px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .child(label.to_owned()),
        )
}

fn profile_detail_row(
    icon: UiIconRef,
    label: &str,
    value: &str,
    value_color: gpui::Rgba,
    theme: &LuxuryTheme,
) -> Div {
    div()
        .flex()
        .items_start()
        .gap(theme.scaled_px(16.0))
        .w_full()
        .px(theme.scaled_px(18.0))
        .py(theme.scaled_px(8.0))
        .child(
            div()
                .flex_none()
                .pt(px(2.0))
                .child(render_ui_icon(icon, theme.text_secondary)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(1.0))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_color(value_color)
                        .text_size(theme.scaled_px(13.5))
                        .whitespace_normal()
                        .child(value.to_owned()),
                )
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(theme.scaled_px(11.5))
                        .child(label.to_owned()),
                ),
        )
}

fn profile_nav_row(
    id: &'static str,
    icon: UiIconRef,
    label: impl Into<SharedString>,
    trailing: SharedString,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.scaled_px(12.0))
        .w_full()
        .px(theme.scaled_px(18.0))
        .py(theme.scaled_px(10.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.scaled_px(16.0))
                .flex_1()
                .min_w_0()
                .child(render_ui_icon(icon, theme.text_secondary))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(13.5))
                        .truncate()
                        .child(label.into()),
                ),
        )
        .child(
            div()
                .flex_none()
                .text_color(theme.active_text)
                .text_size(theme.scaled_px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .child(trailing),
        )
}
