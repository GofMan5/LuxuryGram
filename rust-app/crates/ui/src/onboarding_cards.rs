//! Secondary authentication cards for Cloud 2FA, `@BotFather` Bot Token, and local passcode lock.

use std::rc::Rc;

use gpui::{
    Div, Entity, FontWeight, ParentElement, SharedString, Styled, div, prelude::FluentBuilder as _,
    px,
};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::components::text_input::{LuxuryTextInput, SecretStrengthLevel, assess_secret_strength};
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::state::OnboardingMode;
use crate::theme::{LuxuryTheme, with_alpha};

pub(crate) fn render_password_card(
    password_input: &Entity<LuxuryTextInput>,
    hint: Option<&str>,
    raw_secret_sample: &str,
    locale: Locale,
    theme: &LuxuryTheme,
    on_submit: &UiVoidCallback,
) -> Div {
    let report = assess_secret_strength(raw_secret_sample);
    let (strength_label, strength_color) = match report.level {
        SecretStrengthLevel::Weak => ("Weak", theme.danger),
        SecretStrengthLevel::Fair => ("Fair", theme.warning),
        SecretStrengthLevel::Strong => ("Strong", theme.success),
    };
    let submit = Rc::clone(on_submit);

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::AuthPasswordTitle)),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::AuthPasswordDescription)),
        )
        .when_some(hint, |el, hint_str| {
            el.child(pill_badge(
                SharedString::from(format!("Hint: {hint_str}")),
                theme.surface_elevated,
                theme.text_secondary,
            ))
        })
        .child(password_input.clone())
        .when(!raw_secret_sample.is_empty(), |el| {
            let mut row = div().flex().items_center().gap(px(8.0)).child(pill_badge(
                strength_label,
                with_alpha(strength_color, 0.16),
                strength_color,
            ));
            if report.keyboard_translit_hit.is_some() {
                row = row.child(pill_badge(
                    "Keyboard layout translit pattern",
                    with_alpha(theme.warning, 0.16),
                    theme.warning,
                ));
            }
            el.child(row)
        })
        .child(action_pill(
            "onboarding-submit-2fa",
            lookup(locale, LangKey::AuthSubmit),
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| submit(window, cx),
        ))
}

pub(crate) fn render_bot_token_card(
    bot_token_input: &Entity<LuxuryTextInput>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_switch: &UiValueCallback<OnboardingMode>,
    on_submit: &UiVoidCallback,
) -> Div {
    let switch_qr = Rc::clone(on_switch);
    let submit = Rc::clone(on_submit);
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Sign in via @BotFather Token"),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child("Enter `<bot_id>:<secret>` for `auth.importBotAuthorization`."),
        )
        .child(bot_token_input.clone())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(action_pill(
                    "onboarding-bot-back-qr",
                    lookup(locale, LangKey::AuthQrTitle),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| switch_qr(OnboardingMode::QrCode, window, cx),
                ))
                .child(action_pill(
                    "onboarding-submit-bot",
                    lookup(locale, LangKey::AuthSubmit),
                    ButtonVariant::Primary,
                    theme,
                    move |_, window, cx| submit(window, cx),
                )),
        )
}

pub(crate) fn render_lock_card(
    password_input: &Entity<LuxuryTextInput>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_submit: &UiVoidCallback,
) -> Div {
    let submit = Rc::clone(on_submit);
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::PasscodeEnterPrompt)),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::PasscodeUnlockAbout)),
        )
        .child(password_input.clone())
        .child(action_pill(
            "onboarding-unlock-passcode",
            lookup(locale, LangKey::AuthSubmit),
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| submit(window, cx),
        ))
}
