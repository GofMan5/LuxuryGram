//! Global `Ctrl+K` fuzzy command palette for instant chat navigation, theme cycling,
//! Ghost Mode / Streamer Mode toggling, and Control Center deep-links.

use core::fmt;
use std::cmp::Reverse;
use std::rc::Rc;

use gpui::{
    Div, Entity, FontWeight, InteractiveElement, MouseButton, ParentElement, SharedString,
    Stateful, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{GeneralToggles, SpyToggles, ThemePreset, ToggleState};
use luxurygram_domain::{CoreCommand, PeerId, TopicId, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::state::{ActiveOverlay, ControlCenterTab};
use crate::theme::{LuxuryTheme, with_alpha};

/// Concrete action triggered by choosing a command palette row.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PaletteAction {
    /// Emit a domain [`CoreCommand`].
    Command(Box<CoreCommand>),
    /// Open a [`ControlCenterTab`] or [`ActiveOverlay`].
    OpenOverlay(ActiveOverlay),
    /// Toggle master Ghost Mode.
    ToggleGhost,
    /// Select a peer dialog directly.
    JumpToChat {
        /// Destination peer.
        peer: PeerId,
        /// Destination topic.
        topic: TopicId,
    },
}

/// Scored command palette item rendered inside the `Ctrl+K` modal.
#[derive(Debug, Clone)]
pub struct PaletteEntry {
    /// Display title.
    pub title: SharedString,
    /// Subtitle / category tag.
    pub category: SharedString,
    /// Keyboard shortcut hint badge if any.
    pub shortcut: Option<&'static str>,
    /// Match score (higher = stronger match).
    pub score: i32,
    /// Action executed on click or Enter.
    pub action: PaletteAction,
}

/// Interactive callbacks wired from [`render_command_palette`].
#[derive(Clone)]
pub struct CommandPaletteActions {
    /// Closes the command palette overlay.
    pub on_close: UiVoidCallback,
    /// Executes the chosen [`PaletteAction`] and closes the palette.
    pub on_execute: UiValueCallback<PaletteAction>,
}

impl fmt::Debug for CommandPaletteActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandPaletteActions")
            .finish_non_exhaustive()
    }
}

/// Builds and scores matching commands and dialogs for `query`.
#[must_use]
pub fn collect_palette_entries(
    snapshot: &UiSnapshot,
    query: &str,
    locale: Locale,
) -> Vec<PaletteEntry> {
    let needle = query.trim().to_ascii_lowercase();
    let mut items = base_palette_commands(snapshot, locale);
    append_account_and_dialog_entries(snapshot, locale, &mut items);

    if needle.is_empty() {
        items.truncate(12);
        return items;
    }

    let mut filtered: Vec<PaletteEntry> = items
        .into_iter()
        .filter_map(|mut entry| {
            let hay = format!("{} {}", entry.title, entry.category).to_ascii_lowercase();
            let bonus = fuzzy_score(&hay, &needle)?;
            entry.score = entry.score.saturating_add(bonus);
            Some(entry)
        })
        .collect();
    filtered.sort_by_key(|entry| Reverse(entry.score));
    filtered.truncate(12);
    filtered
}

fn base_palette_commands(snapshot: &UiSnapshot, locale: Locale) -> Vec<PaletteEntry> {
    let settings = &snapshot.control_center.settings;
    let streamer_on = settings.spy.contains(SpyToggles::STREAMER_MODE);
    let ghost_on = snapshot
        .control_center
        .effective_ghost
        .any_packet_suppressed();
    let next_theme = next_theme_preset(settings.theme_preset);

    let mut items = vec![
        entry(
            lookup(locale, LangKey::CommandPaletteToggleGhost),
            if ghost_on { "Active" } else { "Off" },
            Some("Ctrl+G"),
            100,
            PaletteAction::ToggleGhost,
        ),
        entry(
            lookup(locale, LangKey::CommandPaletteToggleStreamer),
            if streamer_on { "Active" } else { "Off" },
            None,
            95,
            PaletteAction::Command(Box::new(CoreCommand::SetStreamerMode(if streamer_on {
                ToggleState::Disabled
            } else {
                ToggleState::Enabled
            }))),
        ),
        entry(
            lookup(locale, LangKey::CommandPaletteOpenControlCenter),
            "Settings",
            Some("Ctrl+,"),
            90,
            PaletteAction::OpenOverlay(ActiveOverlay::ControlCenter(ControlCenterTab::GhostMode)),
        ),
        entry(
            lookup(locale, LangKey::CommandPaletteOpenTelemetryHud),
            "Telemetry",
            Some("Ctrl+Shift+P"),
            88,
            PaletteAction::OpenOverlay(ActiveOverlay::TelemetryHud),
        ),
        entry(
            format!(
                "{} -> {}",
                lookup(locale, LangKey::CommandPaletteSwitchTheme),
                theme_name(next_theme)
            ),
            "Appearance",
            None,
            84,
            PaletteAction::Command(Box::new(CoreCommand::SetThemePreset(next_theme))),
        ),
        entry(
            lookup(locale, LangKey::CategoryAppearance),
            "Control Center",
            None,
            80,
            PaletteAction::OpenOverlay(ActiveOverlay::ControlCenter(ControlCenterTab::Appearance)),
        ),
        entry(
            lookup(locale, LangKey::NetworkHeader),
            "Control Center",
            None,
            76,
            PaletteAction::OpenOverlay(ActiveOverlay::ControlCenter(ControlCenterTab::Network)),
        ),
    ];

    append_workspace_palette_entries(snapshot, locale, &mut items);
    items
}

fn append_workspace_palette_entries(
    snapshot: &UiSnapshot,
    locale: Locale,
    items: &mut Vec<PaletteEntry>,
) {
    items.extend([
        entry(
            "Downloads Manager",
            "Workspace",
            None,
            75,
            PaletteAction::OpenOverlay(ActiveOverlay::DownloadsModal),
        ),
        entry(
            "Watcher Sessions & Edits",
            "Workspace",
            None,
            74,
            PaletteAction::OpenOverlay(ActiveOverlay::WatcherModal),
        ),
        entry(
            "Hidden Chats & Accounts Vault",
            "Privacy",
            Some("Ctrl+H"),
            73,
            PaletteAction::OpenOverlay(ActiveOverlay::HiddenVault),
        ),
    ]);

    if snapshot.player.track_id.is_some() {
        items.push(entry(
            "Expanded Audio Player",
            "Media",
            Some("Space"),
            74,
            PaletteAction::OpenOverlay(ActiveOverlay::ExpandedPlayer),
        ));
    }

    if snapshot
        .control_center
        .settings
        .general
        .contains(GeneralToggles::ADAPTIVE_COVER_COLOR)
    {
        items.push(entry(
            lookup(locale, LangKey::FiltersTitle),
            "Control Center",
            None,
            74,
            PaletteAction::OpenOverlay(ActiveOverlay::ControlCenter(ControlCenterTab::Filters)),
        ));
    }
}

fn append_account_and_dialog_entries(
    snapshot: &UiSnapshot,
    locale: Locale,
    items: &mut Vec<PaletteEntry>,
) {
    let hidden_accts = &snapshot.control_center.settings.hidden_accounts;
    let hidden_chats = &snapshot.control_center.settings.hidden_chats;
    for acct in snapshot.accounts.iter() {
        if !snapshot.hidden_entries_revealed && hidden_accts.contains(&acct.id) {
            continue;
        }
        items.push(entry(
            format!(
                "{}: {}",
                lookup(locale, LangKey::CommandPaletteSwitchAccount),
                acct.display_name
            ),
            format!("DC{}", acct.home_dc.get()),
            None,
            72,
            PaletteAction::Command(Box::new(CoreCommand::SelectAccount { account: acct.id })),
        ));
    }

    for dialog in snapshot.dialogs.iter().take(40) {
        if !snapshot.hidden_entries_revealed && hidden_chats.contains(&dialog.peer) {
            continue;
        }
        items.push(entry(
            dialog.title.to_string(),
            "Chat",
            None,
            65,
            PaletteAction::JumpToChat {
                peer: dialog.peer,
                topic: dialog.topic,
            },
        ));
    }
}

fn entry(
    title: impl Into<SharedString>,
    category: impl Into<SharedString>,
    shortcut: Option<&'static str>,
    score: i32,
    action: PaletteAction,
) -> PaletteEntry {
    PaletteEntry {
        title: title.into(),
        category: category.into(),
        shortcut,
        score,
        action,
    }
}

/// Renders the centered `Ctrl+K` command palette modal when open.
#[must_use]
pub fn render_command_palette(
    snapshot: &UiSnapshot,
    palette_input: &Entity<LuxuryTextInput>,
    query_text: &str,
    cursor_ix: usize,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &CommandPaletteActions,
) -> Stateful<Div> {
    let entries = collect_palette_entries(snapshot, query_text, locale);
    let selected_ix = cursor_ix.min(entries.len().saturating_sub(1));
    let on_close_backdrop = Rc::clone(&actions.on_close);
    let on_close_btn = Rc::clone(&actions.on_close);
    let rows = render_palette_rows(entries, selected_ix, locale, theme, &actions.on_execute);

    let modal = glass_card(theme)
        .w(px(560.0))
        .p(px(14.0))
        .gap(px(10.0))
        .bg(theme.surface_glass)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().child(palette_input.clone()))
                .child(action_pill(
                    "palette-close-btn",
                    "Esc",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| on_close_btn(window, cx),
                )),
        )
        .child(rows);

    div()
        .id("command-palette-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_start()
        .justify_center()
        .pt(px(72.0))
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.55))
        .on_click(move |_, window, cx| on_close_backdrop(window, cx))
        .child(
            div()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(modal),
        )
}

fn render_palette_rows(
    entries: Vec<PaletteEntry>,
    selected_ix: usize,
    locale: Locale,
    theme: &LuxuryTheme,
    on_execute: &UiValueCallback<PaletteAction>,
) -> Div {
    let mut rows = div().flex().flex_col().gap(px(4.0)).max_h(px(360.0));
    if entries.is_empty() {
        return rows.child(
            div()
                .p(px(20.0))
                .items_center()
                .text_color(theme.text_muted)
                .text_size(px(13.0))
                .child(lookup(locale, LangKey::CommandPaletteNoMatches)),
        );
    }

    for (ix, item) in entries.into_iter().enumerate() {
        let row_bg = if ix == selected_ix {
            theme.accent_subtle
        } else {
            with_alpha(theme.surface_card, 0.0)
        };
        let hover_bg = theme.surface_elevated;
        let execute = Rc::clone(on_execute);
        let action = item.action;

        rows = rows.child(
            div()
                .id(("palette-row", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(theme.menu_radius))
                .bg(row_bg)
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| execute(action.clone(), window, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .child(item.title),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .text_size(px(11.0))
                                .child(item.category),
                        ),
                )
                .when_some(item.shortcut, |el, shortcut| {
                    el.child(pill_badge(shortcut, theme.surface_elevated, theme.accent))
                }),
        );
    }
    rows
}

fn fuzzy_score(haystack: &str, needle: &str) -> Option<i32> {
    if haystack.starts_with(needle) {
        return Some(120);
    }
    if haystack.contains(needle) {
        return Some(75);
    }
    let mut chars = needle.chars();
    let mut target = chars.next()?;
    for ch in haystack.chars() {
        if ch == target {
            if let Some(next) = chars.next() {
                target = next;
            } else {
                return Some(35);
            }
        }
    }
    None
}

/// Cycles cleanly through the four curated [`ThemePreset`] variants.
#[must_use]
pub const fn next_theme_preset(current: ThemePreset) -> ThemePreset {
    match current {
        ThemePreset::ClassicDark => ThemePreset::TintedBlue,
        ThemePreset::TintedBlue => ThemePreset::Daylight,
        ThemePreset::Daylight => ThemePreset::ObsidianGold,
        _ => ThemePreset::ClassicDark,
    }
}

/// Human-readable display title for a [`ThemePreset`].
#[must_use]
pub const fn theme_name(preset: ThemePreset) -> &'static str {
    match preset {
        ThemePreset::ClassicDark => "Classic Dark",
        ThemePreset::TintedBlue => "Tinted Blue",
        ThemePreset::Daylight => "Daylight",
        _ => "Obsidian Gold",
    }
}
