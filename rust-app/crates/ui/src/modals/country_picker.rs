//! Searchable Country Dial-Code Picker modal (`CountryPicker`) for onboarding phone entry.

use std::rc::Rc;

use gpui::{
    Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use luxurygram_l10n::Locale;

use super::animated_modal_backdrop;
use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card};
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
    let title = match locale {
        Locale::Ru => "Выберите страну",
        _ => "Choose a country",
    };
    let close_btn = Rc::clone(on_close);
    let mut rows = div().flex().flex_col().gap(px(2.0));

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
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| select_cb(dial_code, window, cx))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.0))
                        .child(display_name),
                )
                .child(
                    div()
                        .text_color(theme.accent_hover)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(SharedString::from(dial_code)),
                ),
        );
    }

    let card = glass_card(theme)
        .w(px(340.0))
        .h(px(440.0))
        .bg(theme.sidebar_bg)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(16.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(action_pill(
                    "country-picker-close",
                    "×",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_btn(window, cx),
                )),
        )
        .child(div().px(px(14.0)).pt(px(10.0)).child(search_input.clone()))
        .child(
            div()
                .id("country-picker-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p(px(10.0))
                .child(rows),
        );

    animated_modal_backdrop("country-picker-backdrop", card, theme, on_close)
}
