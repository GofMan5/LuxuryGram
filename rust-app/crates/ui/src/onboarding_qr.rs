//! Borderless Telegram Desktop QR onboarding stage (`216x216` rounded-`14px` white frame,
//! centered `LuxuryGram` emblem, bold title, numbered `1-2-3` step circles, and phone fallback).

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, StatefulInteractiveElement as _,
    Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::AppIconKind;
use luxurygram_domain::{AuthState, CoreCommand};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback};
use crate::components::widgets::render_qr_matrix;
use crate::icons::app_icon_emblem;
use crate::onboarding_cards::{render_intro_error, render_intro_link_btn};
use crate::state::{OnboardingMode, QrMatrixCache};
use crate::theme::{LuxuryTheme, with_alpha};

pub(crate) fn render_qr_intro(
    auth: &AuthState,
    qr_cache: Option<&QrMatrixCache>,
    inline_notice: Option<&CompactString>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
    on_switch_mode: &UiValueCallback<OnboardingMode>,
) -> Div {
    let switch_phone = Rc::clone(on_switch_mode);
    let switch_bot = Rc::clone(on_switch_mode);
    let heading = lookup(locale, LangKey::AuthQrTitle);
    let bot_label = match locale {
        Locale::Ru => "Вход по токену бота",
        _ => "Bot Token",
    };
    let (qr_box, wait_row) = build_qr_box(auth, qr_cache, locale, theme, on_command);

    div()
        .flex()
        .flex_col()
        .items_center()
        .w(px(320.0))
        .gap(px(14.0))
        .child(qr_box)
        .when_some(wait_row, ParentElement::child)
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .justify_center()
                .text_color(theme.text_primary)
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(heading),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .w(px(300.0))
                .child(render_qr_step(
                    "1",
                    lookup(locale, LangKey::AuthQrStep1),
                    theme,
                ))
                .child(render_qr_step(
                    "2",
                    lookup(locale, LangKey::AuthQrStep2),
                    theme,
                ))
                .child(render_qr_step(
                    "3",
                    lookup(locale, LangKey::AuthQrStep3),
                    theme,
                )),
        )
        .when_some(
            render_intro_error(inline_notice, theme),
            ParentElement::child,
        )
        .child(render_intro_link_btn(
            "onboarding-use-phone",
            lookup(locale, LangKey::AuthQrUsePhone),
            theme.active_text,
            with_alpha(theme.active_text, 0.08),
            move |window, cx| switch_phone(OnboardingMode::PhoneNumber, window, cx),
        ))
        .child(render_intro_link_btn(
            "onboarding-use-bot-token",
            bot_label,
            theme.text_muted,
            theme.row_hover,
            move |window, cx| switch_bot(OnboardingMode::BotToken, window, cx),
        ))
}

fn build_qr_box(
    auth: &AuthState,
    qr_cache: Option<&QrMatrixCache>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> (Div, Option<Div>) {
    if let (AuthState::QrTokenPending { .. }, Some(matrix)) = (auth, qr_cache) {
        (render_qr_matrix(matrix, 188.0, theme), None)
    } else {
        let emit_qr = Rc::clone(on_command);
        let (wait_label, refresh_label) = match locale {
            Locale::Ru => ("Загрузка QR-кода…", "Обновить"),
            _ => ("Connecting to Telegram…", "Refresh"),
        };
        let waiting = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .text_color(theme.text_muted)
            .text_size(px(12.0))
            .child(wait_label)
            .child(
                div()
                    .id("onboarding-refresh-qr")
                    .cursor_pointer()
                    .text_color(theme.accent_hover)
                    .on_click(move |_, _, _| emit_qr(CoreCommand::StartQrLogin))
                    .child(refresh_label),
            );
        let card = div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(216.0))
            .h(px(216.0))
            .rounded(px(14.0))
            .bg(theme.qr_light)
            .child(
                div()
                    .rounded_full()
                    .overflow_hidden()
                    .child(app_icon_emblem(AppIconKind::Default, 58.0, theme)),
            );
        (card, Some(waiting))
    }
}

fn render_qr_step(step_num: &'static str, label: &str, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(10.0))
        .w_full()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .mt(px(1.0))
                .w(px(20.0))
                .h(px(20.0))
                .rounded_full()
                .bg(theme.accent)
                .text_color(gpui::rgba(0xFFFF_FFFF))
                .text_size(px(11.5))
                .font_weight(FontWeight::BOLD)
                .child(step_num),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(13.0))
                .child(label.to_owned()),
        )
}
