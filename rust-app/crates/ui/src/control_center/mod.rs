//! `LuxuryGram` Control Center tabbed workspace modal: Ghost Mode + Shift-locks,
//! Anti-Recall & Watcher, Regex Filters & Zalgo, Curated Themes & `.tdesktop-theme`,
//! `MTProto` WebSocket/Proxy transport, and Storage/Updates.

mod appearance_tab;
mod extra_tabs;
mod privacy_tabs;
mod system_tabs;

use core::fmt;
use std::rc::Rc;

use gpui::{
    Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use luxurygram_domain::UiSnapshot;
use luxurygram_domain::settings::ToggleState;
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::glass_card;
use crate::icons::{UiIconRef, common_icons, luxury_icons};
use crate::modals::sleek_sidebar_nav_row;
use crate::state::{ActiveOverlay, ControlCenterTab};
use crate::theme::{LuxuryTheme, with_alpha};

use appearance_tab::render_appearance_tab;
use extra_tabs::{render_about_tab, render_funstat_tab, render_hotkeys_tab};
use privacy_tabs::{render_anti_recall_tab, render_filters_tab, render_ghost_tab};
use system_tabs::{render_network_tab, render_storage_updates_tab};

/// Interactive callbacks wired from [`render_control_center`].
#[derive(Clone)]
pub struct ControlCenterActions {
    /// Emits [`CoreCommand`](luxurygram_domain::CoreCommand) updates immediately to `crates/core`.
    pub on_command: CommandCallback,
    /// Switches the active [`ControlCenterTab`].
    pub on_select_tab: UiValueCallback<ControlCenterTab>,
    /// Closes the Control Center modal.
    pub on_close: UiVoidCallback,
    /// Parses & applies `.tdesktop-theme` palette overrides from the custom theme editor.
    pub on_apply_tdesktop_theme: UiVoidCallback,
    /// Applies updated custom Anti-Recall deleted/edited badges from inputs.
    pub on_apply_marks: UiVoidCallback,
    /// Parses & applies a `socks5://` / `http://` / `vmess://` / `vless://` / `t.me/proxy` URI.
    pub on_apply_proxy_uri: UiVoidCallback,
    /// Imports settings JSON backup from the inline editor field.
    pub on_import_settings: UiVoidCallback,
    /// Opens another modal overlay (`FunStatModal`, `DownloadsModal`, `HiddenVault`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
}

impl fmt::Debug for ControlCenterActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlCenterActions")
            .finish_non_exhaustive()
    }
}

/// Entity handles held by [`LuxuryGramShell`](crate::LuxuryGramShell) for Control Center editors.
#[derive(Debug, Clone)]
pub struct ControlCenterInputs<'a> {
    /// Custom `.tdesktop-theme` text input.
    pub theme_source: &'a Entity<LuxuryTextInput>,
    /// Custom Anti-Recall deleted badge text input.
    pub deleted_mark: &'a Entity<LuxuryTextInput>,
    /// Custom Anti-Recall edited badge text input.
    pub edited_mark: &'a Entity<LuxuryTextInput>,
    /// Proxy URI text input (`vmess://...`, `vless://...`, `socks5://...`).
    pub proxy_uri: &'a Entity<LuxuryTextInput>,
    /// JSON settings import payload text input.
    pub settings_import: &'a Entity<LuxuryTextInput>,
    /// Most recently exported settings JSON payload if ready.
    pub exported_backup_json: Option<&'a str>,
    /// Inline parse/validation status notice.
    pub inline_notice: Option<&'a str>,
}

/// Renders the full tabbed `LuxuryGram Control Center` workspace modal.
#[must_use]
pub fn render_control_center(
    snapshot: &UiSnapshot,
    active_tab: ControlCenterTab,
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> impl IntoElement {
    let on_close_bg = Rc::clone(&actions.on_close);
    let on_close_btn = Rc::clone(&actions.on_close);

    let nav = render_sidebar_nav(active_tab, locale, theme, &actions.on_select_tab);
    let body = match active_tab {
        ControlCenterTab::GhostMode => render_ghost_tab(snapshot, locale, theme, actions),
        ControlCenterTab::AntiRecall => {
            render_anti_recall_tab(snapshot, inputs, locale, theme, actions)
        }
        ControlCenterTab::Filters => render_filters_tab(snapshot, locale, theme, actions),
        ControlCenterTab::Appearance => {
            render_appearance_tab(snapshot, inputs, locale, theme, actions)
        }
        ControlCenterTab::Network => render_network_tab(snapshot, inputs, locale, theme, actions),
        ControlCenterTab::StorageAndUpdates => {
            render_storage_updates_tab(snapshot, inputs, locale, theme, actions)
        }
        ControlCenterTab::FunStat => render_funstat_tab(snapshot, theme, actions),
        ControlCenterTab::Hotkeys => render_hotkeys_tab(snapshot, theme, actions),
        ControlCenterTab::About => render_about_tab(snapshot, theme),
    };

    let modal = glass_card(theme)
        .w(px(860.0))
        .h(px(620.0))
        .rounded(px(14.0))
        .bg(theme.surface_glass)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(20.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(lookup(locale, LangKey::ControlCenterTitle)),
                )
                .child(crate::modals::modal_close_icon_button(
                    "cc-close-btn",
                    theme,
                    on_close_btn,
                )),
        )
        .child(
            div().flex().flex_1().overflow_hidden().child(nav).child(
                div()
                    .id("cc-tab-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .overflow_y_scroll()
                    .p(px(18.0))
                    .gap(px(14.0))
                    .child(body),
            ),
        );

    div()
        .id("control-center-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.58))
        .on_click(move |_, window, cx| on_close_bg(window, cx))
        .child(
            div()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(modal),
        )
}

fn render_sidebar_nav(
    active: ControlCenterTab,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select: &UiValueCallback<ControlCenterTab>,
) -> Div {
    let mut rail = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(4.0))
        .w(px(210.0))
        .h_full()
        .p(px(12.0))
        .bg(theme.rail_bg)
        .border_r_1()
        .border_color(theme.border_subtle);

    for (ix, tab) in ControlCenterTab::ALL.iter().enumerate() {
        let tab_val = *tab;
        let (label, icon): (SharedString, UiIconRef) = match tab_val {
            ControlCenterTab::GhostMode => (
                lookup(locale, LangKey::GhostEssentialsHeader).into(),
                UiIconRef::new(luxury_icons::GHOST, "👻", 17.0),
            ),
            ControlCenterTab::AntiRecall => (
                lookup(locale, LangKey::SpyEssentialsHeader).into(),
                UiIconRef::new(luxury_icons::TRASH_BIN, "🗑", 17.0),
            ),
            ControlCenterTab::Filters => (
                lookup(locale, LangKey::CategoryFilters).into(),
                UiIconRef::new(common_icons::SEARCH, "🔍", 17.0),
            ),
            ControlCenterTab::Appearance => (
                lookup(locale, LangKey::CategoryAppearance).into(),
                UiIconRef::new(common_icons::FOLDERS_PALETTE_SVG, "🎨", 17.0),
            ),
            ControlCenterTab::Network => (
                lookup(locale, LangKey::NetworkHeader).into(),
                UiIconRef::new(common_icons::STEALTH, "🌐", 17.0),
            ),
            ControlCenterTab::StorageAndUpdates => (
                lookup(locale, LangKey::LocalStorageTitle).into(),
                UiIconRef::new(common_icons::ARCHIVE, "💾", 17.0),
            ),
            ControlCenterTab::FunStat => (
                "FunStat".into(),
                UiIconRef::new(common_icons::SECTION_NOTIFICATIONS, "📊", 17.0),
            ),
            ControlCenterTab::Hotkeys => (
                "Hotkeys & Vault".into(),
                UiIconRef::new(common_icons::LOCK, "⌨", 17.0),
            ),
            ControlCenterTab::About => (
                "About".into(),
                UiIconRef::new(common_icons::SECTION_INFO, "ℹ", 17.0),
            ),
        };
        let state = if tab_val == active {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        let select = Rc::clone(on_select);
        rail = rail.child(sleek_sidebar_nav_row(
            ("cc-nav", ix),
            icon,
            label,
            state,
            theme,
            move |window, cx| select(tab_val, window, cx),
        ));
    }

    rail
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SwitchValue {
    Off,
    On,
}

impl From<bool> for SwitchValue {
    fn from(enabled: bool) -> Self {
        if enabled { Self::On } else { Self::Off }
    }
}

impl From<SwitchValue> for ToggleState {
    fn from(value: SwitchValue) -> Self {
        match value {
            SwitchValue::Off => Self::Disabled,
            SwitchValue::On => Self::Enabled,
        }
    }
}
