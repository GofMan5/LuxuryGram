//! Full-screen onboarding and authentication flow: QR scan matrix, phone input,
//! OTP verification, Cloud 2FA password with `zxcvbn-translit` feedback, and local lock.

use core::fmt;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{Div, Entity, FontWeight, ParentElement, Styled, div, prelude::FluentBuilder as _, px};
use luxurygram_domain::{AuthState, CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, render_qr_matrix};
use crate::onboarding_cards::{render_bot_token_card, render_lock_card, render_password_card};
use crate::state::{OnboardingMode, QrMatrixCache};
use crate::theme::{LuxuryTheme, with_alpha};

/// Interactive callbacks dispatched by the authentication workspace.
#[derive(Clone)]
pub struct OnboardingActions {
    /// Sends [`CoreCommand`] payloads (`StartQrLogin`, `SubmitPhone`, etc.).
    pub on_command: CommandCallback,
    /// Switches between [`OnboardingMode::QrCode`] and [`OnboardingMode::PhoneNumber`].
    pub on_switch_mode: UiValueCallback<OnboardingMode>,
    /// Submits current phone/OTP/2FA input entity value.
    pub on_submit_active_field: UiVoidCallback,
}

impl fmt::Debug for OnboardingActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingActions").finish_non_exhaustive()
    }
}

/// Entity handles and view state passed into [`render_onboarding_workspace`].
#[derive(Debug, Clone)]
pub struct OnboardingInputs<'a> {
    /// Phone number input (`SingleLine`, `Plain`).
    pub phone: &'a Entity<LuxuryTextInput>,
    /// OTP code input (`SingleLine`, `Plain`).
    pub otp: &'a Entity<LuxuryTextInput>,
    /// Cloud 2FA / lock passcode input (`SingleLine`, `Password`).
    pub password: &'a Entity<LuxuryTextInput>,
    /// `@BotFather` bot token input (`SingleLine`, `Password`).
    pub bot_token: &'a Entity<LuxuryTextInput>,
    /// Active password snapshot text used solely for live client-side strength feedback.
    pub password_preview: &'a str,
    /// Precomputed QR matrix for `AuthState::QrTokenPending`.
    pub qr_cache: Option<&'a QrMatrixCache>,
    /// Inline status/error message.
    pub inline_notice: Option<&'a CompactString>,
}

/// Renders the centered glassmorphic authentication card matching the active [`AuthState`].
#[must_use]
pub fn render_onboarding_workspace(
    snapshot: &UiSnapshot,
    locale: Locale,
    mode: OnboardingMode,
    inputs: &OnboardingInputs<'_>,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Div {
    let is_entry_stage = matches!(
        snapshot.auth,
        AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone
    );
    let card_body = render_onboarding_card_body(snapshot, locale, mode, inputs, theme, actions);

    let notice_banner = inputs.inline_notice.map(|msg| {
        div()
            .w_full()
            .p(px(10.0))
            .rounded(px(theme.menu_radius))
            .bg(with_alpha(theme.danger, 0.16))
            .border_1()
            .border_color(theme.danger)
            .text_color(theme.danger)
            .text_size(px(12.5))
            .child(msg.to_string())
    });

    let mode_switcher = if is_entry_stage {
        Some(render_entry_mode_tabs(mode, theme, &actions.on_switch_mode))
    } else {
        None
    };

    let card = glass_card(theme)
        .w(px(440.0))
        .p(px(28.0))
        .gap(px(16.0))
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .child(render_onboarding_header(locale, theme))
        .when_some(mode_switcher, ParentElement::child)
        .when_some(notice_banner, ParentElement::child)
        .child(card_body);

    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .w_full()
        .h_full()
        .bg(theme.window_bg)
        .child(card)
}

fn render_onboarding_card_body(
    snapshot: &UiSnapshot,
    locale: Locale,
    mode: OnboardingMode,
    inputs: &OnboardingInputs<'_>,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Div {
    match &snapshot.auth {
        AuthState::LoggedOut | AuthState::QrTokenPending { .. }
            if mode == OnboardingMode::QrCode =>
        {
            render_qr_card(
                &snapshot.auth,
                inputs.qr_cache,
                locale,
                theme,
                &actions.on_command,
                &actions.on_switch_mode,
            )
        }
        AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone
            if mode == OnboardingMode::BotToken =>
        {
            render_bot_token_card(
                inputs.bot_token,
                locale,
                theme,
                &actions.on_switch_mode,
                &actions.on_submit_active_field,
            )
        }
        AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone => {
            render_phone_card(
                inputs.phone,
                locale,
                theme,
                &actions.on_switch_mode,
                &actions.on_submit_active_field,
            )
        }
        AuthState::AwaitingCode {
            phone_masked,
            code_length,
        } => render_code_card(
            inputs.otp,
            phone_masked,
            *code_length,
            locale,
            theme,
            &actions.on_submit_active_field,
        ),
        AuthState::AwaitingPassword { hint } => render_password_card(
            inputs.password,
            hint.as_deref(),
            inputs.password_preview,
            locale,
            theme,
            &actions.on_submit_active_field,
        ),
        AuthState::Locked => render_lock_card(
            inputs.password,
            locale,
            theme,
            &actions.on_submit_active_field,
        ),
        _ => div().child("Ready"),
    }
}

fn render_onboarding_header(locale: Locale, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(crate::icons::app_icon_emblem(
            luxurygram_domain::settings::AppIconKind::Default,
            40.0,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(20.0))
                        .font_weight(FontWeight::BOLD)
                        .child(lookup(locale, LangKey::AuthWelcomeTitle)),
                )
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(12.5))
                        .child(lookup(locale, LangKey::AuthWelcomeSubtitle)),
                ),
        )
}

fn render_qr_card(
    auth: &AuthState,
    qr_cache: Option<&QrMatrixCache>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
    on_switch_phone: &UiValueCallback<OnboardingMode>,
) -> Div {
    let emit = Rc::clone(on_command);
    let switch_phone = Rc::clone(on_switch_phone);
    let loading_label = match locale {
        Locale::Ru => "Загрузка QR-кода…",
        _ => "Loading QR code…",
    };
    let qr_widget = match (auth, qr_cache) {
        (AuthState::QrTokenPending { .. }, Some(matrix)) => render_qr_matrix(matrix, 200.0, theme),
        _ => div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .w(px(224.0))
            .h(px(224.0))
            .rounded(px(16.0))
            .bg(theme.input_bg)
            .border_1()
            .border_color(theme.border_subtle)
            .text_color(theme.text_secondary)
            .text_size(px(12.5))
            .child(crate::icons::app_icon_emblem(
                luxurygram_domain::settings::AppIconKind::Default,
                36.0,
                theme,
            ))
            .child(loading_label),
    };

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.0))
        .child(qr_widget)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .w_full()
                .text_color(theme.text_secondary)
                .text_size(px(12.5))
                .child(lookup(locale, LangKey::AuthQrTitle))
                .child(lookup(locale, LangKey::AuthQrStep1))
                .child(lookup(locale, LangKey::AuthQrStep2))
                .child(lookup(locale, LangKey::AuthQrStep3)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .gap(px(8.0))
                .child(action_pill(
                    "onboarding-refresh-qr",
                    lookup(locale, LangKey::ActionRefresh),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| emit(CoreCommand::StartQrLogin),
                ))
                .child(action_pill(
                    "onboarding-use-phone",
                    lookup(locale, LangKey::AuthQrUsePhone),
                    ButtonVariant::Primary,
                    theme,
                    move |_, window, cx| switch_phone(OnboardingMode::PhoneNumber, window, cx),
                )),
        )
}

fn render_phone_card(
    phone_input: &Entity<LuxuryTextInput>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_switch_qr: &UiValueCallback<OnboardingMode>,
    on_submit: &UiVoidCallback,
) -> Div {
    let switch_qr = Rc::clone(on_switch_qr);
    let submit = Rc::clone(on_submit);
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.5))
                .child("+1 555 010 2030"),
        )
        .child(phone_input.clone())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(action_pill(
                    "onboarding-back-to-qr",
                    lookup(locale, LangKey::AuthQrTitle),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, window, cx| switch_qr(OnboardingMode::QrCode, window, cx),
                ))
                .child(action_pill(
                    "onboarding-submit-phone",
                    lookup(locale, LangKey::AuthNext),
                    ButtonVariant::Primary,
                    theme,
                    move |_, window, cx| submit(window, cx),
                )),
        )
}

fn render_code_card(
    otp_input: &Entity<LuxuryTextInput>,
    phone_masked: &CompactString,
    code_length: u8,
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
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{phone_masked} · {code_length} digits")),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::AuthCodeDescription)),
        )
        .child(otp_input.clone())
        .child(action_pill(
            "onboarding-submit-otp",
            lookup(locale, LangKey::AuthSubmit),
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| submit(window, cx),
        ))
}

fn render_entry_mode_tabs(
    active: OnboardingMode,
    theme: &LuxuryTheme,
    on_switch: &UiValueCallback<OnboardingMode>,
) -> Div {
    let tabs = [
        ("mode-qr", OnboardingMode::QrCode, "QR Code"),
        ("mode-phone", OnboardingMode::PhoneNumber, "Phone"),
        ("mode-bot", OnboardingMode::BotToken, "Bot Token"),
    ];
    let mut row = div().flex().items_center().gap(px(6.0));
    for (id, mode_val, label) in tabs {
        let cb = Rc::clone(on_switch);
        let variant = if active == mode_val {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };
        row = row.child(action_pill(
            id,
            label,
            variant,
            theme,
            move |_, window, cx| {
                cb(mode_val, window, cx);
            },
        ));
    }
    row
}
