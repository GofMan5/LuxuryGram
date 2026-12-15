//! Slim left folder navigation rail with multi-account avatar switcher, unread badges,
//! and quick Ghost Mode / Control Center shortcuts.

mod accounts_popover;

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{SQUIRCLE_CORNER_SMOOTHING, WINDOW_FILTERS_WIDTH};
use luxurygram_domain::features::DownloadStatus;
use luxurygram_domain::models::{AccountNetworkPower, AccountProfile, FolderIcon, FolderSpec};
use luxurygram_domain::settings::GeneralToggles;
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, format_compact_counter, lookup};

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::tooltips::build_hover_tooltip;
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, pill_badge, squircle_avatar};
use crate::icons::{
    UiIconRef, common_icons, folder_icon_asset_path, luxury_icons, render_ui_icon, themed_svg_icon,
};
use crate::state::{AccountDrawerState, ActiveOverlay, ControlCenterTab};
use crate::theme::{LuxuryTheme, with_alpha};

use accounts_popover::render_accounts_popover;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RailCounterMode {
    Shown,
    Hidden,
}

/// Interactive callbacks dispatched by [`render_rail`].
#[derive(Clone)]
pub struct RailActions {
    /// Toggles the expandable multi-account switcher popover.
    pub on_toggle_accounts: UiVoidCallback,
    /// Opens an overlay (`ControlCenter`, `TelemetryHud`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Toggles master Ghost Mode.
    pub on_toggle_ghost: UiVoidCallback,
    /// Starts an additional onboarding flow to link a new account.
    pub on_add_account: UiVoidCallback,
    /// Dispatches folder and account [`CoreCommand`]s.
    pub on_command: CommandCallback,
}

impl fmt::Debug for RailActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RailActions").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AllChatsFolderVisibility {
    Shown,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderTabDensity {
    Normal,
    CompactFit,
}

/// Renders the fixed `72px` left navigation rail plus floating account switcher drawer if open.
#[must_use]
pub fn render_rail(
    snapshot: &UiSnapshot,
    locale: Locale,
    account_drawer: AccountDrawerState,
    theme: &LuxuryTheme,
    actions: &RailActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let counter_mode = if settings
        .general
        .contains(GeneralToggles::HIDE_NOTIFICATION_COUNTERS)
    {
        RailCounterMode::Hidden
    } else {
        RailCounterMode::Shown
    };
    let all_chats_visibility = if settings
        .general
        .contains(GeneralToggles::HIDE_ALL_CHATS_FOLDER)
    {
        AllChatsFolderVisibility::Hidden
    } else {
        AllChatsFolderVisibility::Shown
    };

    let active_account = snapshot
        .accounts
        .iter()
        .find(|acct| Some(acct.id) == snapshot.active_account)
        .or_else(|| snapshot.accounts.first());

    let tab_density = if settings
        .general
        .contains(GeneralToggles::FIT_ALL_FOLDER_TABS)
        && snapshot.folders.len() > 5
    {
        FolderTabDensity::CompactFit
    } else {
        FolderTabDensity::Normal
    };

    let avatar_button = render_account_switcher_button(
        active_account,
        account_drawer,
        counter_mode,
        theme,
        &actions.on_toggle_accounts,
    );
    let folder_column = render_folder_list(
        snapshot,
        all_chats_visibility,
        counter_mode,
        tab_density,
        theme,
        &actions.on_command,
    );
    let footer = render_rail_footer(snapshot, locale, theme, actions);

    div()
        .relative()
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .justify_between()
        .w(px(WINDOW_FILTERS_WIDTH))
        .h_full()
        .pt(px(12.0))
        .bg(theme.rail_bg)
        .border_r_1()
        .border_color(theme.border_subtle)
        .child(avatar_button)
        .child(folder_column)
        .child(footer)
        .when(account_drawer == AccountDrawerState::Open, |rail| {
            rail.child(render_accounts_popover(snapshot, locale, theme, actions))
        })
}

fn render_folder_list(
    snapshot: &UiSnapshot,
    all_chats_visibility: AllChatsFolderVisibility,
    counter_mode: RailCounterMode,
    tab_density: FolderTabDensity,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let hide_all_chats = all_chats_visibility == AllChatsFolderVisibility::Hidden;
    let gap_px = match tab_density {
        FolderTabDensity::CompactFit => 2.5,
        FolderTabDensity::Normal => 6.0,
    };
    let mut folder_column = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(gap_px))
        .flex_1();
    for folder in snapshot.folders.iter() {
        if hide_all_chats && folder.id == 0 {
            continue;
        }
        let active = ActiveFlag::from(folder.id == snapshot.active_folder_id);
        folder_column = folder_column.child(render_folder_button(
            folder,
            active,
            counter_mode,
            tab_density,
            theme,
            on_command,
        ));
    }

    if snapshot.folders.is_empty() && !hide_all_chats {
        let synthetic = FolderSpec {
            id: 0,
            title: compact_str::CompactString::const_new("All"),
            icon: FolderIcon::All,
            unread_count: 0,
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
        };
        folder_column = folder_column.child(render_folder_button(
            &synthetic,
            ActiveFlag::from(snapshot.active_folder_id == 0),
            counter_mode,
            tab_density,
            theme,
            on_command,
        ));
    }
    folder_column
}

fn render_rail_footer(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &RailActions,
) -> Div {
    let ghost_active = ActiveFlag::from(
        snapshot
            .control_center
            .effective_ghost
            .any_packet_suppressed(),
    );
    let active_downloads = snapshot
        .downloads
        .items
        .iter()
        .filter(|d| {
            matches!(
                d.status,
                DownloadStatus::Downloading | DownloadStatus::Queued
            )
        })
        .count();
    let downloads_active = ActiveFlag::from(active_downloads > 0);
    let downloads_label: SharedString = if active_downloads > 0 {
        SharedString::from(format!("DL {active_downloads}"))
    } else {
        SharedString::from("DL")
    };
    let on_ghost = Rc::clone(&actions.on_toggle_ghost);
    let on_dl = Rc::clone(&actions.on_open_overlay);
    let on_watcher = Rc::clone(&actions.on_open_overlay);
    let on_settings = Rc::clone(&actions.on_open_overlay);

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(5.0))
        .pb(px(10.0))
        .child(render_utility_icon_btn(
            "rail-ghost-btn",
            UiIconRef::new(luxury_icons::GHOST, "G", 17.0),
            lookup(locale, LangKey::TitlebarGhostBadge),
            "Toggle Ghost Mode (Shift = Lock)",
            ghost_active,
            theme,
            move |window, cx| on_ghost(window, cx),
        ))
        .child(render_utility_icon_btn(
            "rail-downloads-btn",
            UiIconRef::new(common_icons::DOWNLOAD, "↓", 16.0),
            downloads_label,
            "Downloads Manager",
            downloads_active,
            theme,
            move |window, cx| on_dl(ActiveOverlay::DownloadsModal, window, cx),
        ))
        .child(render_utility_icon_btn(
            "rail-watcher-btn",
            UiIconRef::new(luxury_icons::EDITS_HISTORY, "W", 16.0),
            "Watch",
            "Watcher & Edits Modal",
            ActiveFlag::Inactive,
            theme,
            move |window, cx| on_watcher(ActiveOverlay::WatcherModal, window, cx),
        ))
        .child(render_utility_icon_btn(
            "rail-control-center-btn",
            UiIconRef::new(common_icons::SETTINGS, "CC", 16.0),
            "Prefs",
            lookup(locale, LangKey::CategoryGeneral),
            ActiveFlag::Inactive,
            theme,
            move |window, cx| {
                on_settings(
                    ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode),
                    window,
                    cx,
                );
            },
        ))
}

fn render_account_switcher_button(
    active: Option<&AccountProfile>,
    drawer: AccountDrawerState,
    counter_mode: RailCounterMode,
    theme: &LuxuryTheme,
    on_toggle: &UiVoidCallback,
) -> impl IntoElement {
    let (peer_id, title, unread, powered_off) = match active {
        Some(acct) => (
            acct.id.get(),
            acct.display_name.as_str(),
            acct.unread_count,
            acct.network_power == AccountNetworkPower::PoweredOff,
        ),
        None => (0, "Luxury", 0, false),
    };
    let presence = if powered_off {
        PeerStatusDot::Offline
    } else {
        PeerStatusDot::Online
    };
    let ring = if drawer == AccountDrawerState::Open {
        AvatarWatchRing::Watched
    } else {
        AvatarWatchRing::Inactive
    };
    let toggle_cb = Rc::clone(on_toggle);

    div()
        .id("rail-account-switcher")
        .cursor_pointer()
        .relative()
        .pb(px(12.0))
        .on_click(move |_, window, cx| toggle_cb(window, cx))
        .child(squircle_avatar(peer_id, title, 40.0, presence, ring, theme))
        .when(counter_mode == RailCounterMode::Shown && unread > 0, |el| {
            let count_txt = format_compact_counter(u64::from(unread));
            el.child(
                div()
                    .absolute()
                    .top(px(-4.0))
                    .right(px(-6.0))
                    .child(pill_badge(
                        SharedString::from(count_txt.as_str()),
                        theme.accent,
                        gpui::rgba(0x1111_16FF),
                    )),
            )
        })
}

fn render_folder_button(
    folder: &FolderSpec,
    active: ActiveFlag,
    counter_mode: RailCounterMode,
    tab_density: FolderTabDensity,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> impl IntoElement {
    let bg = if active.is_active() {
        theme.accent_subtle
    } else {
        with_alpha(theme.surface_card, 0.0)
    };
    let hover_bg = theme.surface_elevated;
    let fg = if active.is_active() {
        theme.accent
    } else {
        theme.text_secondary
    };
    let (icon_px, label_px, py_px) = match tab_density {
        FolderTabDensity::CompactFit => (16.0, 9.0, 3.5),
        FolderTabDensity::Normal => (20.0, 10.5, 7.0),
    };
    let folder_id_u64 = u64::from(u32::from_ne_bytes(folder.id.to_ne_bytes()));
    let folder_id = folder.id;
    let emit = Rc::clone(on_command);
    let tip_title = SharedString::from(folder.title.as_str());
    let tip_theme = theme.clone();

    div()
        .id(("rail-folder", folder_id_u64))
        .cursor_pointer()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .w(px(58.0))
        .py(px(py_px))
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip_title.clone(), &tip_theme, cx))
        .on_click(move |_, _, _| emit(CoreCommand::SelectFolder { folder_id }))
        .child(themed_svg_icon(
            folder_icon_asset_path(folder.icon),
            icon_px,
            fg,
        ))
        .child(
            div()
                .text_color(fg)
                .text_size(px(label_px))
                .font_weight(FontWeight::MEDIUM)
                .child(folder.title.to_string()),
        )
        .when(
            counter_mode == RailCounterMode::Shown && folder.unread_count > 0,
            |el| {
                let txt = format_compact_counter(u64::from(folder.unread_count));
                el.child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .right(px(4.0))
                        .child(pill_badge(
                            SharedString::from(txt.as_str()),
                            theme.accent,
                            gpui::rgba(0x1111_16FF),
                        )),
                )
            },
        )
}

fn render_utility_icon_btn(
    id: impl Into<ElementId>,
    icon: UiIconRef,
    label: impl Into<SharedString>,
    tooltip_text: impl Into<SharedString>,
    highlighted: ActiveFlag,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let bg = if highlighted.is_active() {
        theme.accent_subtle
    } else {
        theme.surface_card
    };
    let fg = if highlighted.is_active() {
        theme.accent
    } else {
        theme.text_secondary
    };
    let hover_bg = theme.surface_elevated;
    let tip: SharedString = tooltip_text.into();
    let tip_theme = theme.clone();

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .w(px(56.0))
        .py(px(5.0))
        .rounded(px(theme.menu_radius))
        .bg(bg)
        .border_1()
        .border_color(theme.border_subtle)
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(render_ui_icon(icon, fg))
        .child(div().text_color(fg).text_size(px(9.5)).child(label.into()))
}
