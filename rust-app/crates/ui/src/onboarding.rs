//! Full-screen 1:1 Telegram Desktop (`intro.style`) onboarding and authentication flow:
//! borderless `#17212B` canvas, `204x204` rounded-`8px` QR screen, clickable country picker,
//! underline Phone/OTP/2FA inputs, `QuickSettings` trigger, and `LuxuryGram Desktop` footer.

use core::fmt;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, Entity, FontWeight, InteractiveElement as _, ParentElement,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::ToggleState;
use luxurygram_domain::{AuthState, CoreCommand, LUXURY_PRODUCT_VERSION, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::flat_text_btn;
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::modals::country_picker::resolve_phone_country_hint;
use crate::onboarding_cards::{
    render_bot_token_card, render_code_intro, render_intro_error, render_intro_link_btn,
    render_intro_primary_btn, render_lock_card, render_password_card,
};
use crate::onboarding_qr::render_qr_intro;
use crate::state::{ActiveOverlay, OnboardingMode, QrMatrixCache};
use crate::theme::{LuxuryTheme, with_alpha};

/// Interactive callbacks dispatched by the authentication workspace.
#[derive(Clone)]
pub struct OnboardingActions {
    /// Sends [`CoreCommand`] payloads (`StartQrLogin`, `SubmitPhone`, `UpdateSettings`, etc.).
    pub on_command: CommandCallback,
    /// Switches between [`OnboardingMode`] steps cleanly.
    pub on_switch_mode: UiValueCallback<OnboardingMode>,
    /// Submits current phone/OTP/2FA input entity value.
    pub on_submit_active_field: UiVoidCallback,
    /// Opens modal overlays (`QuickSettings`, `CountryPicker`).
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Focuses the OTP `LuxuryTextInput` when clicking any 5-digit square box.
    pub on_focus_otp: UiVoidCallback,
    /// Toggles 2FA / lock password cleartext visibility.
    pub on_toggle_password_mask: UiVoidCallback,
}

impl fmt::Debug for OnboardingActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingActions").finish_non_exhaustive()
    }
}

/// Entity handles and view state passed into [`render_onboarding_workspace`].
#[derive(Debug, Clone)]
pub struct OnboardingInputs<'a> {
    /// Editable country dial-code input (`SingleLine`, `Plain`, `Underline`, e.g. `+7`).
    pub phone_code: &'a Entity<LuxuryTextInput>,
    /// Phone number input (`SingleLine`, `Plain`, `Underline`).
    pub phone: &'a Entity<LuxuryTextInput>,
    /// OTP code input (`SingleLine`, `Plain`, `Underline`).
    pub otp: &'a Entity<LuxuryTextInput>,
    /// Cloud 2FA / lock passcode input (`SingleLine`, `Password`/`Plain`, `Underline`).
    pub password: &'a Entity<LuxuryTextInput>,
    /// `@BotFather` bot token input (`SingleLine`, `Password`, `Underline`).
    pub bot_token: &'a Entity<LuxuryTextInput>,
    /// Active country code text snapshot driving live country dropdown name resolution.
    pub phone_code_preview: &'a str,
    /// Active phone string snapshot used if full `+code...` is typed or pasted.
    pub phone_preview: &'a str,
    /// Active OTP code snapshot feeding the 5-box digit preview.
    pub otp_preview: &'a str,
    /// Active password snapshot text used solely for live client-side strength feedback.
    pub password_preview: &'a str,
    /// Current cleartext reveal toggle for `password`.
    pub password_revealed: ToggleState,
    /// Precomputed QR matrix for `AuthState::QrTokenPending`.
    pub qr_cache: Option<&'a QrMatrixCache>,
    /// Inline wrapped validation/RPC notice rendered directly below the active field.
    pub inline_notice: Option<&'a CompactString>,
}

/// Renders the borderless 1:1 Telegram Desktop authentication screen on `#17212B`.
#[must_use]
pub fn render_onboarding_workspace(
    snapshot: &UiSnapshot,
    locale: Locale,
    mode: OnboardingMode,
    inputs: &OnboardingInputs<'_>,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Div {
    let top_bar = render_intro_top_bar(snapshot, locale, mode, theme, actions);
    let stage = render_onboarding_stage(snapshot, locale, mode, inputs, theme, actions);

    div()
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        .bg(theme.sidebar_bg)
        .child(top_bar)
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .w_full()
                .px(px(24.0))
                .child(stage),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w_full()
                .h(theme.scaled_px(36.0))
                .text_color(theme.text_muted)
                .text_size(theme.scaled_px(11.5))
                .child(format!("LuxuryGram Desktop v{LUXURY_PRODUCT_VERSION} x64")),
        )
}

fn render_intro_top_bar(
    snapshot: &UiSnapshot,
    locale: Locale,
    mode: OnboardingMode,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Div {
    let back_el = render_intro_back_btn(&snapshot.auth, mode, theme, actions);
    let settings_label = match locale {
        Locale::Ru => "НАСТРОЙКИ",
        _ => "SETTINGS",
    };
    let open_settings = Rc::clone(&actions.on_open_overlay);

    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .w_full()
        .h(theme.scaled_px(52.0))
        .px(theme.scaled_px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .when_some(back_el, ParentElement::child),
        )
        .child(
            flat_text_btn(
                "onboarding-quick-settings",
                settings_label,
                theme.active_text,
                theme.row_hover,
                move |_, window, cx| {
                    open_settings(ActiveOverlay::QuickSettings, window, cx);
                },
            )
            .text_size(theme.scaled_px(13.0)),
        )
}

fn render_intro_back_btn(
    auth: &AuthState,
    mode: OnboardingMode,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Option<gpui::Stateful<Div>> {
    let is_entry_stage = matches!(
        auth,
        AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone
    );
    let can_go_back = (is_entry_stage && mode != OnboardingMode::QrCode)
        || matches!(
            auth,
            AuthState::AwaitingCode { .. } | AuthState::AwaitingPassword { .. }
        );
    if !can_go_back {
        return None;
    }
    let on_switch = Rc::clone(&actions.on_switch_mode);
    let on_cmd = Rc::clone(&actions.on_command);
    let hover_bg = theme.row_hover;
    Some(
        div()
            .id("onboarding-top-back")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .w(px(36.0))
            .h(px(36.0))
            .rounded_full()
            .hover(move |s| s.bg(hover_bg))
            .on_click(move |_, window, cx| {
                if is_entry_stage {
                    on_switch(OnboardingMode::QrCode, window, cx);
                } else {
                    on_switch(OnboardingMode::PhoneNumber, window, cx);
                    on_cmd(CoreCommand::StartQrLogin);
                }
            })
            .child(render_ui_icon(
                UiIconRef::new(common_icons::BACK, "←", 18.0),
                theme.text_secondary,
            )),
    )
}

fn render_onboarding_stage(
    snapshot: &UiSnapshot,
    locale: Locale,
    mode: OnboardingMode,
    inputs: &OnboardingInputs<'_>,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Div {
    let stage = match &snapshot.auth {
        AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone
            if mode == OnboardingMode::QrCode =>
        {
            render_qr_intro(
                &snapshot.auth,
                inputs.qr_cache,
                inputs.inline_notice,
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
                inputs.inline_notice,
                locale,
                theme,
                &actions.on_switch_mode,
                &actions.on_submit_active_field,
            )
        }
        AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone => {
            render_phone_intro(inputs, locale, theme, actions)
        }
        AuthState::AwaitingCode {
            phone_masked,
            code_length,
        } => render_code_intro(
            inputs.otp,
            inputs.otp_preview,
            phone_masked,
            *code_length,
            inputs.inline_notice,
            locale,
            theme,
            &actions.on_focus_otp,
            &actions.on_submit_active_field,
        ),
        AuthState::AwaitingPassword { hint } => render_password_card(
            inputs.password,
            hint.as_deref(),
            inputs.password_preview,
            inputs.password_revealed,
            inputs.inline_notice,
            locale,
            theme,
            &actions.on_toggle_password_mask,
            &actions.on_submit_active_field,
        ),
        AuthState::Locked => render_lock_card(
            inputs.password,
            inputs.inline_notice,
            locale,
            theme,
            &actions.on_submit_active_field,
        ),
        _ => div().child("Ready"),
    };

    let show_lang_switch = !matches!(snapshot.auth, AuthState::Locked);
    if !show_lang_switch {
        return stage;
    }

    let mut next_settings = snapshot.control_center.settings.clone();
    next_settings.locale_code = CompactString::from(match locale {
        Locale::Ru => "en",
        _ => "ru",
    });
    let switch_label = match locale {
        Locale::Ru => "Continue in English",
        _ => "Продолжить на русском",
    };
    let emit_locale = Rc::clone(&actions.on_command);

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(stage)
        .child(
            div()
                .flex()
                .justify_center()
                .w_full()
                .child(render_intro_link_btn(
                    "onboarding-lang-switch",
                    switch_label,
                    theme.active_text,
                    with_alpha(theme.active_text, 0.08),
                    move |_, _| {
                        emit_locale(CoreCommand::UpdateSettings(next_settings.clone()));
                    },
                )),
        )
}

fn render_phone_intro(
    inputs: &OnboardingInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &OnboardingActions,
) -> Div {
    let submit = Rc::clone(&actions.on_submit_active_field);
    let (title, desc, cta_label) = match locale {
        Locale::Ru => (
            "Ваш номер телефона",
            "Проверьте код страны и введите номер телефона.",
            "ПРОДОЛЖИТЬ",
        ),
        _ => (
            "Your Phone Number",
            "Please confirm your country code and enter your phone number.",
            "NEXT",
        ),
    };

    div()
        .flex()
        .flex_col()
        .items_start()
        .w(px(theme.scaled(300.0).clamp(240.0, 480.0)))
        .gap(theme.scaled_px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_secondary)
                .text_size(theme.scaled_px(13.0))
                .child(desc),
        )
        .child(render_country_selector_btn(
            inputs,
            locale,
            theme,
            &actions.on_open_overlay,
        ))
        .child(render_phone_dial_and_field(inputs, theme))
        .when_some(
            render_intro_error(inputs.inline_notice, theme),
            ParentElement::child,
        )
        .child(div().h(px(4.0)))
        .child(render_intro_primary_btn(
            "onboarding-submit-phone",
            cta_label,
            theme,
            move |window, cx| submit(window, cx),
        ))
        .child(render_phone_footer_links(
            locale,
            theme,
            &actions.on_switch_mode,
        ))
}

fn render_country_selector_btn(
    inputs: &OnboardingInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_open_overlay: &UiValueCallback<ActiveOverlay>,
) -> gpui::Stateful<Div> {
    let open_countries = Rc::clone(on_open_overlay);
    let hover_bg = theme.row_hover;
    let code_probe = if inputs.phone_preview.trim().starts_with('+') {
        inputs.phone_preview
    } else {
        inputs.phone_code_preview
    };
    let (country_name, country_tag) = if code_probe.trim().is_empty() {
        (
            match locale {
                Locale::Ru => "Выбрать страну",
                _ => "Choose country",
            },
            "+",
        )
    } else {
        resolve_phone_country_hint(code_probe, locale)
    };

    div()
        .id("onboarding-country-picker-btn")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .px(theme.scaled_px(4.0))
        .py(theme.scaled_px(8.0))
        .rounded(px(4.0))
        .border_b_1()
        .border_color(with_alpha(theme.text_muted, 0.35))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| {
            open_countries(ActiveOverlay::CountryPicker, window, cx);
        })
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(14.0))
                .child(country_name),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.scaled_px(6.0))
                .text_color(theme.text_secondary)
                .text_size(theme.scaled_px(12.5))
                .child(country_tag)
                .child(render_ui_icon(
                    UiIconRef::new(common_icons::DOWN_ARROW, "▾", theme.scaled(12.0)),
                    theme.text_secondary,
                )),
        )
}

fn render_phone_footer_links(
    locale: Locale,
    theme: &LuxuryTheme,
    on_switch_mode: &UiValueCallback<OnboardingMode>,
) -> Div {
    let switch_qr = Rc::clone(on_switch_mode);
    let switch_bot = Rc::clone(on_switch_mode);
    let (qr_label, bot_label) = match locale {
        Locale::Ru => ("Быстрый вход по QR-коду", "Вход по токену бота"),
        _ => ("Quick login using QR code", "Bot Token"),
    };
    let hover_bg = with_alpha(theme.active_text, 0.08);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .w_full()
        .child(render_intro_link_btn(
            "onboarding-back-to-qr",
            qr_label,
            theme.active_text,
            hover_bg,
            move |window, cx| switch_qr(OnboardingMode::QrCode, window, cx),
        ))
        .child(render_intro_link_btn(
            "onboarding-use-bot-token",
            bot_label,
            theme.active_text,
            hover_bg,
            move |window, cx| switch_bot(OnboardingMode::BotToken, window, cx),
        ))
}

fn render_phone_dial_and_field(inputs: &OnboardingInputs<'_>, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .items_end()
        .gap(theme.scaled_px(10.0))
        .w_full()
        .child(
            div()
                .flex_none()
                .w(theme.scaled_px(64.0))
                .child(inputs.phone_code.clone()),
        )
        .child(div().flex_1().min_w_0().child(inputs.phone.clone()))
}

/// Combines editable country code (`+7`) and local phone input into normalized E.164 `+<digits>`.
#[must_use]
pub(crate) fn combine_full_phone(code_raw: &str, local_raw: &str) -> String {
    let trimmed_local = local_raw.trim();
    if trimmed_local.starts_with('+') {
        let digits: String = trimmed_local.chars().filter(char::is_ascii_digit).collect();
        return if digits.is_empty() {
            String::new()
        } else {
            format!("+{digits}")
        };
    }
    let code_digits: String = code_raw.chars().filter(char::is_ascii_digit).collect();
    let local_digits: String = trimmed_local.chars().filter(char::is_ascii_digit).collect();
    if code_digits.is_empty() && local_digits.is_empty() {
        String::new()
    } else {
        format!("+{code_digits}{local_digits}")
    }
}
