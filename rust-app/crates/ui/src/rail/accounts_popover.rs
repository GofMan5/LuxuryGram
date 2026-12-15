//! Multi-account switcher popover anchored next to the left folder rail.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::{SQUIRCLE_CORNER_SMOOTHING, WINDOW_FILTERS_WIDTH};
use luxurygram_domain::models::{AccountNetworkPower, AccountProfile};
use luxurygram_domain::settings::ToggleState;
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::RailActions;
use crate::callbacks::ActiveFlag;
use crate::components::widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, action_pill, pill_badge, squircle_avatar,
};
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_accounts_popover(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &RailActions,
) -> Div {
    let hidden_accts = &snapshot.control_center.settings.hidden_accounts;
    let mut list_col = div().flex().flex_col().gap(px(6.0));
    for (ix, acct) in snapshot.accounts.iter().enumerate() {
        if !snapshot.hidden_entries_revealed && hidden_accts.contains(&acct.id) {
            continue;
        }
        let is_active = Some(acct.id) == snapshot.active_account;
        list_col = list_col.child(render_account_row(
            ix,
            acct,
            ActiveFlag::from(is_active),
            locale,
            theme,
            actions,
        ));
    }
    let add_cb = Rc::clone(&actions.on_add_account);
    let open_vault = Rc::clone(&actions.on_open_overlay);

    div()
        .absolute()
        .top(px(10.0))
        .left(px(WINDOW_FILTERS_WIDTH + 6.0))
        .w(px(300.0))
        .p(px(12.0))
        .rounded(px(theme.menu_radius + 4.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.surface_glass)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(list_col)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(action_pill(
                    "rail-add-account-btn",
                    lookup(locale, LangKey::AccountAdd),
                    ButtonVariant::Primary,
                    theme,
                    move |_, window, cx| add_cb(window, cx),
                ))
                .when(!hidden_accts.is_empty(), |el| {
                    el.child(action_pill(
                        "rail-hidden-vault-btn",
                        "Vault",
                        ButtonVariant::Secondary,
                        theme,
                        move |_, window, cx| {
                            open_vault(crate::state::ActiveOverlay::HiddenVault, window, cx);
                        },
                    ))
                }),
        )
}

fn render_account_row(
    ix: usize,
    acct: &AccountProfile,
    active: ActiveFlag,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &RailActions,
) -> impl IntoElement {
    let is_off = acct.network_power == AccountNetworkPower::PoweredOff;
    let account_id = acct.id;
    let emit_select = Rc::clone(&actions.on_command);
    let emit_power = Rc::clone(&actions.on_command);
    let close_on_select = Rc::clone(&actions.on_toggle_accounts);
    let next_power = if is_off {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let power_label = if is_off {
        lookup(locale, LangKey::AccountTurnOn)
    } else {
        lookup(locale, LangKey::AccountTurnOff)
    };
    let row_bg = if active.is_active() {
        theme.accent_subtle
    } else {
        theme.surface_elevated
    };
    let dc_label = SharedString::from(format!("DC{}", acct.home_dc.get()));

    div()
        .id(("account-row", ix))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .p(px(8.0))
        .rounded(px(theme.menu_radius))
        .bg(row_bg)
        .on_click(move |_, window, cx| {
            emit_select(CoreCommand::SelectAccount {
                account: account_id,
            });
            close_on_select(window, cx);
        })
        .child(squircle_avatar(
            acct.id.get(),
            &acct.display_name,
            32.0,
            if is_off {
                PeerStatusDot::Offline
            } else {
                PeerStatusDot::Online
            },
            AvatarWatchRing::Inactive,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(theme.text_primary)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(acct.display_name.to_string())
                        .when(acct.is_premium, |el| {
                            el.child(pill_badge(
                                "★",
                                with_alpha(theme.gold_badge, 0.2),
                                theme.gold_badge,
                            ))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(theme.text_secondary)
                        .text_size(px(11.0))
                        .child(acct.phone_masked.to_string())
                        .child(pill_badge(dc_label, theme.surface_card, theme.text_muted)),
                ),
        )
        .child(action_pill(
            ("account-power", ix),
            power_label,
            ButtonVariant::Ghost,
            theme,
            move |_, _, _| {
                emit_power(CoreCommand::SetAccountNetworkPower {
                    account: account_id,
                    state: next_power,
                });
            },
        ))
}
