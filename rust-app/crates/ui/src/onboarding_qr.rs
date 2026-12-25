//! Borderless Telegram Desktop QR onboarding stage (`204x204` rounded-`8px` white frame,
//! centered `#40A7E3` paper-plane badge, semibold title, `1.`/`2.`/`3.` steps, and phone switch).

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, StatefulInteractiveElement as _,
    Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::{AuthState, CoreCommand};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback};
use crate::components::widgets::{loading_spinner_ring, render_qr_center_badge, render_qr_matrix};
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
    let heading = lookup(locale, LangKey::AuthQrTitle);
    let (qr_box, wait_row) = build_qr_box(auth, qr_cache, locale, theme, on_command);

    div()
        .flex()
        .flex_col()
        .items_center()
        .w(px(theme.scaled(440.0).clamp(300.0, 680.0)))
        .gap(theme.scaled_px(12.0))
        .child(qr_box)
        .when_some(wait_row, ParentElement::child)
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .justify_center()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(heading),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.scaled_px(8.0))
                .max_w(px(theme.scaled(440.0).clamp(300.0, 680.0)))
                .child(render_qr_step(
                    "1.",
                    lookup(locale, LangKey::AuthQrStep1),
                    theme,
                ))
                .child(render_qr_step(
                    "2.",
                    lookup(locale, LangKey::AuthQrStep2),
                    theme,
                ))
                .child(render_qr_step(
                    "3.",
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
}

fn build_qr_box(
    auth: &AuthState,
    qr_cache: Option<&QrMatrixCache>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> (Div, Option<Div>) {
    let qr_inner = theme.scaled(180.0).clamp(110.0, 320.0);
    let qr_outer = qr_inner + theme.scaled(24.0);
    if let (AuthState::QrTokenPending { .. }, Some(matrix)) = (auth, qr_cache) {
        (render_qr_matrix(matrix, qr_inner, theme), None)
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
            .gap(theme.scaled_px(8.0))
            .text_color(theme.text_muted)
            .text_size(theme.scaled_px(12.0))
            .child(loading_spinner_ring(
                "onboarding-qr-spinner",
                theme.scaled(16.0),
                theme.accent_hover,
                theme,
            ))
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
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(qr_outer))
            .h(px(qr_outer))
            .rounded(px(8.0))
            .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
            .bg(theme.qr_light)
            .child(render_qr_center_badge(theme))
            .child(
                div()
                    .absolute()
                    .bottom(px(14.0))
                    .child(loading_spinner_ring(
                        "onboarding-qr-box-spinner",
                        theme.scaled(22.0),
                        theme.accent,
                        theme,
                    )),
            );
        (card, Some(waiting))
    }
}

fn render_qr_step(step_num: &'static str, label: &str, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(theme.scaled_px(8.0))
        .w_full()
        .min_w_0()
        .child(
            div()
                .flex_none()
                .min_w(theme.scaled_px(16.0))
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(step_num),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(13.0))
                .child(label.to_owned()),
        )
}
