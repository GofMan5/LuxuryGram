//! Slim `68px` Telegram Desktop left folder navigation rail with top Hamburger drawer
//! button (`≡`), vertical `24px` folder tabs, and unmuted-red / muted-slate unread badges.

mod accounts_popover;

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::models::{DialogFilterFlags, FolderIcon, FolderSpec};
use luxurygram_domain::settings::{GeneralToggles, ToggleState};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{Locale, format_compact_counter};

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::tooltips::build_hover_tooltip;
use crate::icons::{
    UiIconRef, common_icons, folder_icon_asset_path, render_ui_icon, themed_svg_icon,
};
use crate::state::{AccountDrawerState, ActiveOverlay};
use crate::theme::{LuxuryTheme, with_alpha};

use accounts_popover::render_accounts_popover;

const FOLDER_RAIL_WIDTH: f32 = 68.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RailCounterMode {
    Shown,
    Hidden,
}

/// Interactive callbacks dispatched by [`render_rail`].
#[derive(Clone)]
pub struct RailActions {
    /// Toggles the animated `276px` slide-in Hamburger main menu drawer.
    pub on_toggle_main_menu: UiVoidCallback,
    /// Toggles the expandable multi-account switcher popover.
    pub on_toggle_accounts: UiVoidCallback,
    /// Opens an overlay (`ControlCenter`, `TelemetryHud`, `HiddenVault`).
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

/// Renders the clean `68px` tdesktop-style left folder rail with Hamburger button + folder tabs.
#[must_use]
pub fn render_rail(
    snapshot: &UiSnapshot,
    locale: Locale,
    main_menu_open: ToggleState,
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
    let tab_density = if settings
        .general
        .contains(GeneralToggles::FIT_ALL_FOLDER_TABS)
        && snapshot.folders.len() > 7
    {
        FolderTabDensity::CompactFit
    } else {
        FolderTabDensity::Normal
    };

    let hamburger_button =
        render_hamburger_button(main_menu_open, locale, theme, &actions.on_toggle_main_menu);
    let folder_column = render_folder_list(
        snapshot,
        all_chats_visibility,
        counter_mode,
        tab_density,
        locale,
        theme,
        &actions.on_command,
    );

    div()
        .relative()
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .w(px(theme.scaled(FOLDER_RAIL_WIDTH).clamp(52.0, 112.0)))
        .h_full()
        .pt(theme.scaled_px(8.0))
        .pb(theme.scaled_px(8.0))
        .gap(theme.scaled_px(6.0))
        .bg(theme.rail_bg)
        .border_r_1()
        .border_color(theme.border_subtle)
        .child(hamburger_button)
        .child(folder_column)
        .when(account_drawer == AccountDrawerState::Open, |rail| {
            rail.child(render_accounts_popover(snapshot, locale, theme, actions))
        })
}

fn render_hamburger_button(
    menu_open: ToggleState,
    locale: Locale,
    theme: &LuxuryTheme,
    on_toggle_menu: &UiVoidCallback,
) -> impl IntoElement {
    let toggle_cb = Rc::clone(on_toggle_menu);
    let hover_bg = theme.row_hover;
    let fg = if menu_open.is_enabled() {
        theme.accent_hover
    } else {
        theme.text_secondary
    };
    let tip = match locale {
        Locale::Ru => "Меню",
        _ => "Menu",
    };
    let tip_theme = theme.clone();

    div()
        .id("rail-hamburger-menu-btn")
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(52.0))
        .h(px(40.0))
        .rounded(px(10.0))
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(SharedString::from(tip), &tip_theme, cx))
        .on_click(move |_, window, cx| toggle_cb(window, cx))
        .child(render_ui_icon(
            UiIconRef::new(common_icons::MENU_SVG, "≡", 22.0),
            fg,
        ))
}

fn render_folder_list(
    snapshot: &UiSnapshot,
    all_chats_visibility: AllChatsFolderVisibility,
    counter_mode: RailCounterMode,
    tab_density: FolderTabDensity,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> gpui::Stateful<Div> {
    let hide_all_chats = all_chats_visibility == AllChatsFolderVisibility::Hidden;
    let gap_px = match tab_density {
        FolderTabDensity::CompactFit => 2.0,
        FolderTabDensity::Normal => 4.0,
    };
    let mut folder_column = div()
        .id("rail-folder-scroll")
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .gap(px(gap_px))
        .w_full()
        .overflow_y_scroll();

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
        let all_title = match locale {
            Locale::Ru => "Все чаты",
            _ => "All Chats",
        };
        let synthetic = FolderSpec {
            id: 0,
            title: compact_str::CompactString::from(all_title),
            icon: FolderIcon::All,
            unread_count: 0,
            has_unmuted_unread: false,
            flags: DialogFilterFlags::empty(),
            pinned_peers: Vec::new(),
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
            color_id: None,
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

fn render_folder_button(
    folder: &FolderSpec,
    active: ActiveFlag,
    counter_mode: RailCounterMode,
    tab_density: FolderTabDensity,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> impl IntoElement {
    let bg = if active.is_active() {
        with_alpha(theme.accent, 0.14)
    } else {
        with_alpha(theme.rail_bg, 0.0)
    };
    let hover_bg = theme.row_hover;
    let fg = if active.is_active() {
        theme.accent_hover
    } else {
        theme.text_secondary
    };
    let (icon_px, label_px, py_px) = match tab_density {
        FolderTabDensity::CompactFit => (20.0, 9.5, 4.0),
        FolderTabDensity::Normal => (24.0, 10.0, 6.0),
    };
    let folder_id_u64 = u64::from(u32::from_ne_bytes(folder.id.to_ne_bytes()));
    let folder_id = folder.id;
    let emit = Rc::clone(on_command);
    let tip_title = SharedString::from(folder.title.as_str());
    let tip_theme = theme.clone();
    let badge_bg = if folder.has_unmuted_unread {
        theme.unread_unmuted_bg
    } else {
        theme.unread_muted_bg
    };

    let icon_wrap = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(40.0))
        .h(px(icon_px + 4.0))
        .child(themed_svg_icon(
            folder_icon_asset_path(folder.icon),
            icon_px,
            fg,
        ))
        .when(
            counter_mode == RailCounterMode::Shown && folder.unread_count > 0,
            |el| {
                let txt = format_compact_counter(u64::from(folder.unread_count));
                el.child(
                    div()
                        .absolute()
                        .top(px(-2.0))
                        .right(px(-2.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(16.0))
                        .h(px(15.0))
                        .px(px(4.0))
                        .rounded_full()
                        .bg(badge_bg)
                        .text_color(gpui::rgba(0xFFFF_FFFF))
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(txt.as_str())),
                )
            },
        );

    div()
        .id(("rail-folder", folder_id_u64))
        .cursor_pointer()
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .w(px(62.0))
        .py(px(py_px))
        .px(px(2.0))
        .rounded(px(10.0))
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip_title.clone(), &tip_theme, cx))
        .on_click(move |_, _, _| emit(CoreCommand::SelectFolder { folder_id }))
        .child(icon_wrap)
        .child(
            div()
                .w(px(58.0))
                .text_center()
                .text_color(fg)
                .text_size(px(label_px))
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(folder.title.to_string()),
        )
}
