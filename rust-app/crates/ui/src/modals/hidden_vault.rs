//! Hidden Chats & Hidden Accounts management vault (`Issue #2`, `Ctrl+H`).

use std::rc::Rc;

use gpui::{Div, FontWeight, IntoElement, ParentElement, Styled, div, px};
use luxurygram_domain::{CoreCommand, ToggleState, UiSnapshot};

use crate::callbacks::{CommandCallback, UiVoidCallback};
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::theme::LuxuryTheme;

use super::modal_backdrop;

/// Renders the Hidden Chats & Hidden Accounts vault modal (`Issue #2`).
#[must_use]
pub fn render_hidden_vault_modal(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
    on_close: &UiVoidCallback,
) -> impl IntoElement {
    let close_cb = Rc::clone(on_close);
    let chats_col = render_hidden_chats_section(snapshot, theme, on_command);
    let accts_col = render_hidden_accounts_section(snapshot, theme, on_command);

    let modal = glass_card(theme)
        .w(px(460.0))
        .p(px(18.0))
        .gap(px(12.0))
        .bg(theme.surface_glass)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(15.0))
                                .font_weight(FontWeight::BOLD)
                                .child("Hidden Vault"),
                        )
                        .child(pill_badge("Ctrl+H", theme.surface_elevated, theme.accent)),
                )
                .child(action_pill(
                    "vault-close-btn",
                    "Close",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_cb(window, cx),
                )),
        )
        .child(chats_col)
        .child(accts_col);

    modal_backdrop("hidden-vault-backdrop", modal, on_close)
}

fn render_hidden_chats_section(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let mut chats_col = div().flex().flex_col().gap(px(6.0)).child(
        div()
            .text_color(theme.text_secondary)
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(format!("Hidden Chats ({})", settings.hidden_chats.len())),
    );
    if settings.hidden_chats.is_empty() {
        return chats_col.child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.0))
                .child("No chats concealed. Right-click a dialog row to Hide Chat."),
        );
    }

    for (ix, peer) in settings.hidden_chats.iter().copied().enumerate() {
        let emit = Rc::clone(on_command);
        let title = snapshot
            .dialogs
            .iter()
            .find(|d| d.peer == peer)
            .map_or_else(|| format!("Peer {}", peer.get()), |d| d.title.to_string());
        chats_col = chats_col.child(render_unhide_row(
            ("unhide-chat", ix),
            title,
            "Unhide",
            theme,
            move || {
                emit(CoreCommand::SetHideChat {
                    peer,
                    hidden: ToggleState::Disabled,
                });
            },
        ));
    }
    chats_col
}

fn render_hidden_accounts_section(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let mut accts_col = div().flex().flex_col().gap(px(6.0)).child(
        div()
            .text_color(theme.text_secondary)
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(format!(
                "Hidden Accounts ({})",
                settings.hidden_accounts.len()
            )),
    );
    if settings.hidden_accounts.is_empty() {
        return accts_col.child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.0))
                .child("No accounts concealed."),
        );
    }

    for (ix, acct) in settings.hidden_accounts.iter().copied().enumerate() {
        let emit = Rc::clone(on_command);
        let title = snapshot.accounts.iter().find(|a| a.id == acct).map_or_else(
            || format!("Account {}", acct.get()),
            |a| a.display_name.to_string(),
        );
        accts_col = accts_col.child(render_unhide_row(
            ("unhide-acct", ix),
            title,
            "Unhide",
            theme,
            move || {
                emit(CoreCommand::SetHideAccount {
                    account: acct,
                    hidden: ToggleState::Disabled,
                });
            },
        ));
    }
    accts_col
}

fn render_unhide_row(
    id: (&'static str, usize),
    label: String,
    btn_label: &'static str,
    theme: &LuxuryTheme,
    on_unhide: impl Fn() + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(theme.surface_elevated)
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(12.5))
                .child(label),
        )
        .child(action_pill(
            id,
            btn_label,
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| on_unhide(),
        ))
}
