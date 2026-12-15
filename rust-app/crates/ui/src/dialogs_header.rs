//! Dialog list search bar, Issue `#2` quick filter pills (`All`, `Unread`, `Admins`),
//! `Sort by Date` cycling button, and Hidden Vault access pill.

use std::rc::Rc;

use gpui::{
    Div, Entity, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::features::{DialogFilterBar, DialogSortMode};
use luxurygram_domain::settings::{GeneralToggles, SpyToggles};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::UiValueCallback;
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::dialogs::DialogsActions;
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AdStripMode {
    AdFree,
    Standard,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamerBadgeMode {
    Redacted,
    Normal,
}

pub(crate) fn render_dialogs_header(
    snapshot: &UiSnapshot,
    locale: Locale,
    search_input: &Entity<LuxuryTextInput>,
    theme: &LuxuryTheme,
    actions: &DialogsActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let ad_mode = if settings
        .general
        .contains(GeneralToggles::DISABLE_ADS_AND_PROXY_SPONSORS)
    {
        AdStripMode::AdFree
    } else {
        AdStripMode::Standard
    };
    let streamer_mode = if settings.spy.contains(SpyToggles::STREAMER_MODE) {
        StreamerBadgeMode::Redacted
    } else {
        StreamerBadgeMode::Normal
    };
    let hidden_count = settings.hidden_chats.len();
    let on_clear = Rc::clone(&actions.on_clear_search);

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(10.0))
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(div().flex_1().child(search_input.clone()))
                .child(
                    div()
                        .id("dialogs-search-clear")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .hover(|s| s.bg(theme.surface_elevated))
                        .on_click(move |_, window, cx| on_clear(window, cx))
                        .child(render_ui_icon(
                            UiIconRef::new(common_icons::CLOSE_SVG, "×", 11.0),
                            theme.text_muted,
                        )),
                ),
        )
        .child(render_filter_bar_row(snapshot, theme, actions))
        .child(render_sort_and_status_row(
            snapshot,
            locale,
            ad_mode,
            streamer_mode,
            hidden_count,
            theme,
            &actions.on_open_overlay,
            &actions.on_command,
        ))
}

fn render_filter_bar_row(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    actions: &DialogsActions,
) -> Div {
    let active = snapshot.dialog_filter_bar;
    let filters = [
        ("dlg-filter-all", DialogFilterBar::All, "All", None),
        ("dlg-filter-unread", DialogFilterBar::Unread, "Unread", None),
        (
            "dlg-filter-admins",
            DialogFilterBar::AdminsOnly,
            "Admins",
            Some(UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", 12.0)),
        ),
    ];

    let mut row = div().flex().items_center().gap(px(4.0));
    for (id, mode, label, maybe_icon) in filters {
        let is_active = active == mode;
        let bg = if is_active {
            theme.accent_subtle
        } else {
            theme.surface_card
        };
        let fg = if is_active {
            theme.accent
        } else {
            theme.text_secondary
        };
        let hover_bg = theme.surface_elevated;
        let emit = Rc::clone(&actions.on_command);

        row = row.child(
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(999.0))
                .bg(bg)
                .border_1()
                .border_color(if is_active {
                    with_alpha(theme.accent, 0.45)
                } else {
                    theme.border_subtle
                })
                .text_color(fg)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, _| emit(CoreCommand::SetDialogFilterBar(mode)))
                .when_some(maybe_icon, |el, icon| el.child(render_ui_icon(icon, fg)))
                .child(label),
        );
    }
    row
}

#[expect(
    clippy::too_many_arguments,
    reason = "status strip summarizes dialog count, sort toggle, streamer badge, and vault trigger"
)]
fn render_sort_and_status_row(
    snapshot: &UiSnapshot,
    locale: Locale,
    ad_mode: AdStripMode,
    streamer_mode: StreamerBadgeMode,
    hidden_count: usize,
    theme: &LuxuryTheme,
    on_open_overlay: &UiValueCallback<ActiveOverlay>,
    on_command: &crate::callbacks::CommandCallback,
) -> Div {
    let (sort_label, next_sort) = match snapshot.dialog_sort_mode {
        DialogSortMode::Default => ("Sort: Default", DialogSortMode::DateNewestFirst),
        DialogSortMode::DateNewestFirst => ("Sort: Newest", DialogSortMode::DateOldestFirst),
        DialogSortMode::DateOldestFirst => ("Sort: Oldest", DialogSortMode::Default),
        _ => ("Sort: Default", DialogSortMode::Default),
    };
    let emit_sort = Rc::clone(on_command);
    let open_vault = Rc::clone(on_open_overlay);

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .text_size(px(10.5))
        .text_color(theme.text_muted)
        .child(format!(
            "{} chats{}",
            snapshot.dialogs.len(),
            if ad_mode == AdStripMode::AdFree {
                " · Ad-free"
            } else {
                ""
            }
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(action_pill(
                    "dlg-sort-toggle",
                    sort_label,
                    ButtonVariant::Ghost,
                    theme,
                    move |_, _, _| emit_sort(CoreCommand::SetDialogSortMode(next_sort)),
                ))
                .when(hidden_count > 0 || snapshot.hidden_entries_revealed, |el| {
                    let vault_text = if snapshot.hidden_entries_revealed {
                        SharedString::from("Vault: Open")
                    } else {
                        SharedString::from(format!("Hidden: {hidden_count}"))
                    };
                    el.child(action_pill(
                        "dlg-vault-btn",
                        vault_text,
                        ButtonVariant::Secondary,
                        theme,
                        move |_, window, cx| open_vault(ActiveOverlay::HiddenVault, window, cx),
                    ))
                })
                .when(streamer_mode == StreamerBadgeMode::Redacted, |el| {
                    el.child(pill_badge(
                        lookup(locale, LangKey::TitlebarStreamerBadge),
                        with_alpha(theme.danger, 0.16),
                        theme.danger,
                    ))
                }),
        )
}
