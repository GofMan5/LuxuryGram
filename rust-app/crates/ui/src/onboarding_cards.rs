//! Shared borderless Telegram Desktop (`intro.style`) intro primitives, 5-digit OTP
//! squares, 2FA password with Eye reveal toggle, `@BotFather` token, and local passcode unlock.

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    App, Div, Entity, FontWeight, InteractiveElement as _, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px, rgb,
};
use luxurygram_domain::settings::ToggleState;
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::components::text_input::{LuxuryTextInput, SecretStrengthLevel, assess_secret_strength};
use crate::components::widgets::pill_badge;
use crate::icons::{UiIconRef, common_icons, render_ui_icon};
use crate::state::OnboardingMode;
use crate::theme::{LuxuryTheme, with_alpha};

pub(crate) fn render_intro_primary_btn(
    id: &'static str,
    label: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.accent_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(42.0))
        .rounded(px(6.0))
        .bg(theme.accent)
        .hover(move |s| s.bg(hover_bg))
        .text_color(gpui::rgba(0xFFFF_FFFF))
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label.into())
}

pub(crate) fn render_intro_link_btn(
    id: &'static str,
    label: impl Into<SharedString>,
    fg: gpui::Rgba,
    hover_bg: gpui::Rgba,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .hover(move |s| s.bg(hover_bg))
        .text_color(fg)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label.into())
}

pub(crate) fn render_intro_error(
    inline_notice: Option<&CompactString>,
    theme: &LuxuryTheme,
) -> Option<Div> {
    inline_notice.map(|msg| {
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .text_color(theme.danger)
            .text_size(px(12.5))
            .child(msg.to_string())
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders borderless 2FA input with strength badge, eye mask toggle, and error notice"
)]
pub(crate) fn render_password_card(
    password_input: &Entity<LuxuryTextInput>,
    hint: Option<&str>,
    raw_secret_sample: &str,
    password_revealed: ToggleState,
    inline_notice: Option<&CompactString>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_toggle_mask: &UiVoidCallback,
    on_submit: &UiVoidCallback,
) -> Div {
    let toggle_eye = Rc::clone(on_toggle_mask);
    let submit = Rc::clone(on_submit);
    let eye_icon = if password_revealed.is_enabled() {
        UiIconRef::new(common_icons::EYE_OFF_SVG, "🙈", 16.0)
    } else {
        UiIconRef::new(common_icons::EYE, "👁", 16.0)
    };
    let hover_bg = theme.row_hover;
    let cta_label = match locale {
        Locale::Ru => "ОТПРАВИТЬ",
        _ => "SUBMIT",
    };

    div()
        .flex()
        .flex_col()
        .items_start()
        .w(px(300.0))
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::AuthPasswordTitle)),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .child(lookup(locale, LangKey::AuthPasswordDescription)),
        )
        .when_some(hint, |el, hint_str| {
            let prefix = match locale {
                Locale::Ru => "Подсказка",
                _ => "Hint",
            };
            el.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_color(theme.text_muted)
                    .text_size(px(12.0))
                    .child(format!("{prefix}: {hint_str}")),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .w_full()
                .child(div().flex_1().min_w_0().child(password_input.clone()))
                .child(
                    div()
                        .id("onboarding-toggle-password-eye")
                        .cursor_pointer()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_full()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, window, cx| toggle_eye(window, cx))
                        .child(render_ui_icon(eye_icon, theme.text_secondary)),
                ),
        )
        .when_some(
            render_password_strength_badges(raw_secret_sample, theme),
            ParentElement::child,
        )
        .when_some(
            render_intro_error(inline_notice, theme),
            ParentElement::child,
        )
        .child(div().h(px(4.0)))
        .child(render_intro_primary_btn(
            "onboarding-submit-2fa",
            cta_label,
            theme,
            move |window, cx| submit(window, cx),
        ))
}

fn render_password_strength_badges(raw_secret_sample: &str, theme: &LuxuryTheme) -> Option<Div> {
    if raw_secret_sample.is_empty() {
        return None;
    }
    let report = assess_secret_strength(raw_secret_sample);
    let (strength_label, strength_color) = match report.level {
        SecretStrengthLevel::Weak => ("Weak", theme.danger),
        SecretStrengthLevel::Fair => ("Fair", theme.warning),
        SecretStrengthLevel::Strong => ("Strong", theme.success),
    };
    let mut row = div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .child(pill_badge(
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
    Some(row)
}

pub(crate) fn render_bot_token_card(
    bot_token_input: &Entity<LuxuryTextInput>,
    inline_notice: Option<&CompactString>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_switch: &UiValueCallback<OnboardingMode>,
    on_submit: &UiVoidCallback,
) -> Div {
    let switch_qr = Rc::clone(on_switch);
    let submit = Rc::clone(on_submit);
    let (title, desc, cta_label, qr_link) = match locale {
        Locale::Ru => (
            "Вход по Bot Token",
            "Введите токен бота вида `<bot_id>:<secret>` для `auth.importBotAuthorization`.",
            "ВОЙТИ",
            "Быстрый вход по QR-коду",
        ),
        _ => (
            "Sign in via @BotFather Token",
            "Enter `<bot_id>:<secret>` for `auth.importBotAuthorization`.",
            "SUBMIT",
            "Quick login using QR code",
        ),
    };

    div()
        .flex()
        .flex_col()
        .items_start()
        .w(px(300.0))
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .child(desc),
        )
        .child(div().w_full().child(bot_token_input.clone()))
        .when_some(
            render_intro_error(inline_notice, theme),
            ParentElement::child,
        )
        .child(div().h(px(4.0)))
        .child(render_intro_primary_btn(
            "onboarding-submit-bot",
            cta_label,
            theme,
            move |window, cx| submit(window, cx),
        ))
        .child(
            div()
                .flex()
                .justify_center()
                .w_full()
                .child(render_intro_link_btn(
                    "onboarding-bot-back-qr",
                    qr_link,
                    theme.accent_hover,
                    theme.row_hover,
                    move |window, cx| switch_qr(OnboardingMode::QrCode, window, cx),
                )),
        )
}

pub(crate) fn render_lock_card(
    password_input: &Entity<LuxuryTextInput>,
    inline_notice: Option<&CompactString>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_submit: &UiVoidCallback,
) -> Div {
    let submit = Rc::clone(on_submit);
    let cta_label = match locale {
        Locale::Ru => "РАЗБЛОКИРОВАТЬ",
        _ => "UNLOCK",
    };

    div()
        .flex()
        .flex_col()
        .items_start()
        .w(px(300.0))
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lookup(locale, LangKey::PasscodeEnterPrompt)),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .child(lookup(locale, LangKey::PasscodeUnlockAbout)),
        )
        .child(div().w_full().child(password_input.clone()))
        .when_some(
            render_intro_error(inline_notice, theme),
            ParentElement::child,
        )
        .child(div().h(px(4.0)))
        .child(render_intro_primary_btn(
            "onboarding-unlock-passcode",
            cta_label,
            theme,
            move |window, cx| submit(window, cx),
        ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders 5 rounded OTP digit boxes synced to the live underline code input"
)]
pub(crate) fn render_code_intro(
    otp_input: &Entity<LuxuryTextInput>,
    otp_preview: &str,
    phone_masked: &CompactString,
    code_length: u8,
    inline_notice: Option<&CompactString>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_focus_otp: &UiVoidCallback,
    on_submit: &UiVoidCallback,
) -> Div {
    let submit = Rc::clone(on_submit);
    let focus_otp = Rc::clone(on_focus_otp);
    let box_count = usize::from(code_length.clamp(4, 6));
    let digits: Vec<char> = otp_preview
        .chars()
        .filter(char::is_ascii_digit)
        .take(box_count)
        .collect();
    let active_ix = digits.len().min(box_count.saturating_sub(1));
    let (digits_word, cta_label) = match locale {
        Locale::Ru => ("цифр", "ПРОДОЛЖИТЬ"),
        _ => ("digits", "NEXT"),
    };

    let mut boxes_row = div()
        .id("onboarding-otp-digit-boxes")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .on_click(move |_, window, cx| focus_otp(window, cx));
    for ix in 0..box_count {
        let ch = digits.get(ix).copied();
        let is_active = ix == active_ix;
        let box_el = div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.0))
            .h(px(54.0))
            .rounded(px(10.0))
            .bg(theme.input_bg)
            .text_color(theme.text_primary)
            .text_size(px(22.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(ch.map_or_else(String::new, |c| c.to_string()));
        boxes_row = boxes_row.child(if is_active {
            box_el.border_2().border_color(rgb(0x0052_88C1))
        } else {
            box_el.border_1().border_color(theme.border_subtle)
        });
    }

    div()
        .flex()
        .flex_col()
        .items_start()
        .w(px(300.0))
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_primary)
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(phone_masked.to_string()),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_color(theme.text_secondary)
                .text_size(px(13.0))
                .child(format!(
                    "{} ({code_length} {digits_word})",
                    lookup(locale, LangKey::AuthCodeDescription)
                )),
        )
        .child(boxes_row)
        .child(div().w_full().child(otp_input.clone()))
        .when_some(
            render_intro_error(inline_notice, theme),
            ParentElement::child,
        )
        .child(div().h(px(4.0)))
        .child(render_intro_primary_btn(
            "onboarding-submit-otp",
            cta_label,
            theme,
            move |window, cx| submit(window, cx),
        ))
}

pub(crate) fn resolve_phone_country_hint(
    raw: &str,
    locale: Locale,
) -> (&'static str, &'static str) {
    let digits = raw.trim().trim_start_matches('+');
    if digits.starts_with('7') {
        return match locale {
            Locale::Ru => ("Россия / Казахстан", "+7"),
            _ => ("Russia / Kazakhstan", "+7"),
        };
    }
    if digits.starts_with("380") {
        return match locale {
            Locale::Ru => ("Украина", "+380"),
            _ => ("Ukraine", "+380"),
        };
    }
    if digits.starts_with("375") {
        return match locale {
            Locale::Ru => ("Беларусь", "+375"),
            _ => ("Belarus", "+375"),
        };
    }
    if digits.starts_with('1') {
        return match locale {
            Locale::Ru => ("США / Канада", "+1"),
            _ => ("USA / Canada", "+1"),
        };
    }
    if digits.starts_with("44") {
        return match locale {
            Locale::Ru => ("Великобритания", "+44"),
            _ => ("United Kingdom", "+44"),
        };
    }
    if digits.starts_with("49") {
        return match locale {
            Locale::Ru => ("Германия", "+49"),
            _ => ("Germany", "+49"),
        };
    }
    match locale {
        Locale::Ru => ("Выбрать страну", "+"),
        _ => ("Choose country", "+"),
    }
}
