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
    Animation, AnimationExt as _, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    ease_out_quint, px,
};
use luxurygram_domain::UiSnapshot;
use luxurygram_domain::settings::ToggleState;
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::modals::quick_settings_sections::settings_card_border;
use crate::modals::sleek_sidebar_nav_row;
use crate::state::{ActiveOverlay, ControlCenterTab};
use crate::theme::{LuxuryTheme, MotionSetting, with_alpha};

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
    /// Returns directly back to the main two-column Settings hub.
    pub on_back_to_settings: UiVoidCallback,
    /// Closes the Control Center view.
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

/// Renders the full-pane `LuxuryGram Control Center` workspace aligned with Settings Hub styling.
#[must_use]
pub fn render_control_center(
    snapshot: &UiSnapshot,
    active_tab: ControlCenterTab,
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> impl IntoElement {
    let on_close_btn = Rc::clone(&actions.on_close);
    let nav = render_sidebar_nav(
        active_tab,
        locale,
        theme,
        &actions.on_select_tab,
        &actions.on_back_to_settings,
    );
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

    let right_bg = if matches!(
        theme.tokens.tone,
        luxurygram_design_tokens::ThemeTone::Light
    ) {
        theme.window_bg
    } else {
        theme.sidebar_bg
    };

    let right_pane = render_control_center_panel(body, right_bg, locale, theme, on_close_btn);

    let sheet = div()
        .id("control-center-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .flex_row()
        .overflow_hidden()
        .bg(right_bg)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(nav)
        .child(right_pane);

    if theme.motion == MotionSetting::Normal {
        sheet
            .with_animation(
                ("control-center-sheet", 1_u64),
                Animation::new(std::time::Duration::from_millis(140)).with_easing(ease_out_quint()),
                gpui::Styled::opacity,
            )
            .into_any_element()
    } else {
        sheet.into_any_element()
    }
}

fn render_control_center_panel(
    body: Div,
    right_bg: gpui::Rgba,
    locale: Locale,
    theme: &LuxuryTheme,
    on_close_btn: UiVoidCallback,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .bg(right_bg)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(theme.scaled_px(16.0))
                .px(theme.scaled_px(28.0))
                .pt(theme.scaled_px(22.0))
                .pb(theme.scaled_px(12.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(theme.scaled_px(21.0))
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
            div()
                .id("cc-tab-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .px(theme.scaled_px(28.0))
                .pt(theme.scaled_px(6.0))
                .pb(theme.scaled_px(28.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(theme.scaled(1080.0)))
                        .gap(theme.scaled_px(14.0))
                        .child(body),
                ),
        )
}

fn render_sidebar_nav(
    active: ControlCenterTab,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select: &UiValueCallback<ControlCenterTab>,
    on_back: &UiVoidCallback,
) -> Div {
    let rail = div()
        .flex()
        .flex_none()
        .flex_col()
        .justify_between()
        .w(px(theme.scaled(236.0).clamp(210.0, 320.0)))
        .h_full()
        .px(theme.scaled_px(14.0))
        .py(theme.scaled_px(18.0))
        .bg(theme.rail_bg)
        .border_r_1()
        .border_color(settings_card_border(theme));

    let mut list = div().flex().flex_col().gap(theme.scaled_px(4.0));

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
        list = list.child(sleek_sidebar_nav_row(
            ("cc-nav", ix),
            icon,
            label,
            state,
            theme,
            move |window, cx| select(tab_val, window, cx),
        ));
    }

    let back_cb = Rc::clone(on_back);
    let back_label = match locale {
        Locale::Ru => "← Назад в настройки",
        _ => "← Back to Settings",
    };
    let hover_bg = with_alpha(theme.text_primary, 0.06);
    let back_btn = div()
        .id("cc-back-to-settings")
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(theme.scaled_px(8.0))
        .w_full()
        .px(theme.scaled_px(14.0))
        .py(theme.scaled_px(10.0))
        .rounded(theme.scaled_px(10.0))
        .bg(theme.surface_elevated)
        .border_1()
        .border_color(settings_card_border(theme))
        .hover(move |s| s.bg(hover_bg))
        .text_color(theme.text_primary)
        .text_size(theme.scaled_px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .on_click(move |_, window, cx| back_cb(window, cx))
        .child(render_ui_icon(
            UiIconRef::new(common_icons::BACK, "←", theme.scaled(16.0)),
            theme.text_secondary,
        ))
        .child(back_label);

    rail.child(list).child(back_btn)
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
