//! Searchable 1:1 Telegram Desktop Country Dial-Code Picker modal (`CountryPicker`).

use std::rc::Rc;

use gpui::{
    Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_l10n::Locale;

use super::animated_modal_backdrop;
use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::flat_text_btn;
use crate::theme::LuxuryTheme;

const COUNTRIES: &[(&str, &str, &str)] = &[
    ("Russia", "Россия", "+7"),
    ("Kazakhstan", "Казахстан", "+7"),
    ("United States", "США", "+1"),
    ("Canada", "Канада", "+1"),
    ("Ukraine", "Украина", "+380"),
    ("Belarus", "Беларусь", "+375"),
    ("United Kingdom", "Великобритания", "+44"),
    ("Germany", "Германия", "+49"),
    ("France", "Франция", "+33"),
    ("Spain", "Испания", "+34"),
    ("Italy", "Италия", "+39"),
    ("Poland", "Польша", "+48"),
    ("Turkey", "Турция", "+90"),
    ("Georgia", "Грузия", "+995"),
    ("Armenia", "Армения", "+374"),
    ("Azerbaijan", "Азербайджан", "+994"),
    ("Uzbekistan", "Узбекистан", "+998"),
    ("Kyrgyzstan", "Кыргызстан", "+996"),
    ("Moldova", "Молдова", "+373"),
    ("Serbia", "Сербия", "+381"),
    ("UAE", "ОАЭ", "+971"),
    ("Israel", "Израиль", "+972"),
    ("India", "Индия", "+91"),
    ("China", "Китай", "+86"),
    ("Japan", "Япония", "+81"),
    ("South Korea", "Южная Корея", "+82"),
    ("Brazil", "Бразилия", "+55"),
    ("Netherlands", "Нидерланды", "+31"),
    ("Switzerland", "Швейцария", "+41"),
    ("Austria", "Австрия", "+43"),
    ("Sweden", "Швеция", "+46"),
    ("Norway", "Норвегия", "+47"),
    ("Finland", "Финляндия", "+358"),
    ("Czech Republic", "Чехия", "+420"),
    ("Estonia", "Эстония", "+372"),
    ("Latvia", "Латвия", "+371"),
    ("Lithuania", "Литва", "+370"),
];

/// Renders the searchable Country Dial-Code selector modal feeding selected `+code` to `phone_input`.
#[must_use]
pub fn render_country_picker_modal(
    search_input: &Entity<LuxuryTextInput>,
    query: &str,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select_code: &UiValueCallback<&'static str>,
    on_close: &UiVoidCallback,
) -> impl IntoElement {
    let q = query.trim().to_lowercase();
    let (title, close_label) = match locale {
        Locale::Ru => ("Выберите страну", "Закрыть"),
        _ => ("Select Country", "Close"),
    };
    let close_btn = Rc::clone(on_close);
    let mut rows = div().flex().flex_col();

    for (ix, &(en_name, ru_name, dial_code)) in COUNTRIES.iter().enumerate() {
        let display_name = match locale {
            Locale::Ru => ru_name,
            _ => en_name,
        };
        let matches = q.is_empty()
            || en_name.to_lowercase().contains(&q)
            || ru_name.to_lowercase().contains(&q)
            || dial_code.contains(&q);
        if !matches {
            continue;
        }
        let select_cb = Rc::clone(on_select_code);
        let hover_bg = theme.row_hover;
        rows = rows.child(
            div()
                .id(("country-row", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .px(px(22.0))
                .py(px(9.0))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| select_cb(dial_code, window, cx))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.5))
                        .child(display_name),
                )
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(13.5))
                        .child(SharedString::from(dial_code)),
                ),
        );
    }

    let card = div()
        .flex()
        .flex_col()
        .w(px(340.0))
        .h(px(460.0))
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .rounded(px(10.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .overflow_hidden()
        .child(
            div()
                .px(px(22.0))
                .pt(px(18.0))
                .pb(px(10.0))
                .text_color(theme.text_primary)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(search_input.clone())
        .child(
            div()
                .id("country-picker-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .py(px(4.0))
                .child(rows),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .px(px(16.0))
                .py(px(10.0))
                .child(flat_text_btn(
                    "country-picker-close",
                    close_label,
                    theme.active_text,
                    theme.row_hover,
                    move |_, window, cx| close_btn(window, cx),
                )),
        );

    animated_modal_backdrop("country-picker-backdrop", card, theme, on_close)
}

pub(crate) fn resolve_phone_country_hint(
    raw: &str,
    locale: Locale,
) -> (&'static str, &'static str) {
    let digits = raw.trim().trim_start_matches('+');
    if digits.is_empty() {
        return match locale {
            Locale::Ru => ("Российская Федерация", "+7"),
            _ => ("Russian Federation", "+7"),
        };
    }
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
