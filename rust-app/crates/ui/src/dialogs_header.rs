//! Clean single-row `52px` dialog list header: rounded search pill (`#242F3D`),
//! compact circular account stack, and monochrome icon toggles for Admins/Sort/Hidden Vault.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::features::{DialogFilterBar, DialogSortMode};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::components::text_input::LuxuryTextInput;
use crate::components::tooltips::build_hover_tooltip;
use crate::components::widgets::{AvatarWatchRing, PeerStatusDot, peer_avatar};
use crate::dialogs::DialogsActions;
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::state::ActiveOverlay;
use crate::theme::LuxuryTheme;

pub(crate) fn render_dialogs_header(
    snapshot: &UiSnapshot,
    locale: Locale,
    search_input: &Entity<LuxuryTextInput>,
    theme: &LuxuryTheme,
    actions: &DialogsActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let hidden_count = settings.hidden_chats.len();
    let admins_active = snapshot.dialog_filter_bar == DialogFilterBar::AdminsOnly;
    let next_filter = if admins_active {
        DialogFilterBar::All
    } else {
        DialogFilterBar::AdminsOnly
    };
    let (sort_tip, next_sort) = match snapshot.dialog_sort_mode {
        DialogSortMode::Default => ("Sort: Default -> Newest", DialogSortMode::DateNewestFirst),
        DialogSortMode::DateNewestFirst => {
            ("Sort: Newest -> Oldest", DialogSortMode::DateOldestFirst)
        }
        DialogSortMode::DateOldestFirst => ("Sort: Oldest -> Default", DialogSortMode::Default),
        _ => ("Sort: Default", DialogSortMode::Default),
    };

    let emit_admins = Rc::clone(&actions.on_command);
    let emit_sort = Rc::clone(&actions.on_command);
    let open_vault = Rc::clone(&actions.on_open_overlay);
    let open_palette = Rc::clone(&actions.on_open_overlay);

    let search_bar = div()
        .relative()
        .flex()
        .flex_1()
        .min_w(px(150.0))
        .items_center()
        .child(search_input.clone());

    let compact_avatars = render_compact_account_avatars(snapshot, theme, open_palette);

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.scaled_px(4.0))
        .w_full()
        .h(theme.scaled_px(52.0))
        .px(theme.scaled_px(10.0))
        .bg(theme.sidebar_bg)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(search_bar)
        .when_some(compact_avatars, ParentElement::child)
        .child(header_mini_icon_btn(
            "dlg-filter-admins",
            render_ui_icon(
                UiIconRef::new(luxury_icons::TOP_BAR_ADMINS, "★", 15.0),
                if admins_active {
                    theme.accent_hover
                } else {
                    theme.text_secondary
                },
            ),
            if admins_active {
                "Admins Filter (On)"
            } else {
                "Admins Filter"
            },
            theme,
            move |_, _| emit_admins(CoreCommand::SetDialogFilterBar(next_filter)),
        ))
        .child(header_mini_icon_btn(
            "dlg-sort-toggle",
            div()
                .flex()
                .items_center()
                .justify_center()
                .text_color(if snapshot.dialog_sort_mode == DialogSortMode::Default {
                    theme.text_secondary
                } else {
                    theme.accent_hover
                })
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(match snapshot.dialog_sort_mode {
                    DialogSortMode::DateNewestFirst => "↓",
                    DialogSortMode::DateOldestFirst => "↑",
                    _ => "⇅",
                })
                .into_any_element(),
            sort_tip,
            theme,
            move |_, _| emit_sort(CoreCommand::SetDialogSortMode(next_sort)),
        ))
        .when(hidden_count > 0 || snapshot.hidden_entries_revealed, |el| {
            let vault_tip = match locale {
                Locale::Ru => "Скрытые чаты (Ctrl+H)",
                _ => "Hidden Vault (Ctrl+H)",
            };
            el.child(header_mini_icon_btn(
                "dlg-vault-btn",
                render_ui_icon(
                    UiIconRef::new(common_icons::LOCK, "🔒", 14.0),
                    theme.accent_hover,
                ),
                vault_tip,
                theme,
                move |window, cx| open_vault(ActiveOverlay::HiddenVault, window, cx),
            ))
        })
}

fn render_compact_account_avatars(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    on_open_overlay: crate::callbacks::UiValueCallback<ActiveOverlay>,
) -> Option<gpui::Stateful<Div>> {
    if snapshot.accounts.len() <= 1 {
        return None;
    }
    let mut stack = div()
        .id("dlg-header-avatars")
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .on_click(move |_, window, cx| on_open_overlay(ActiveOverlay::CommandPalette, window, cx));

    for (ix, acct) in snapshot.accounts.iter().take(3).enumerate() {
        let avatar = peer_avatar(
            acct.id.get(),
            &acct.display_name,
            None,
            24.0,
            PeerStatusDot::Offline,
            AvatarWatchRing::Inactive,
            theme,
        );
        stack = stack.child(
            div()
                .when(ix > 0, |el| el.ml(px(-8.0)))
                .rounded_full()
                .border_2()
                .border_color(theme.sidebar_bg)
                .child(avatar),
        );
    }
    Some(stack)
}

fn header_mini_icon_btn(
    id: &'static str,
    icon_el: AnyElement,
    tooltip: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let tip: SharedString = tooltip.into();
    let tip_theme = theme.clone();
    let hover_bg = theme.row_hover;

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(24.0))
        .h(px(24.0))
        .rounded_full()
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(icon_el)
}
