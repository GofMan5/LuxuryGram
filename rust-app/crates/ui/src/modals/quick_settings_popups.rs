//! Searchable 1:1 Telegram Desktop `LanguagePicker` popup modal and shared radio-circle widget.

use core::fmt;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    Div, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::settings::ToggleState;
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::Locale;

use super::animated_modal_backdrop;
use crate::callbacks::{CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::flat_text_btn;
use crate::state::ActiveOverlay;
use crate::theme::LuxuryTheme;

/// Callbacks wired into [`render_language_picker_modal`] and `render_proxy_settings_modal`.
#[derive(Clone)]
pub struct QuickPopupActions {
    /// Emits domain commands (`UpdateSettings`, `SetProxy`, `SetWsTransportMode`).
    pub on_command: CommandCallback,
    /// Navigates back to `QuickSettings` or closes overlay.
    pub on_open_overlay: UiValueCallback<ActiveOverlay>,
    /// Stages a temporary language radio selection before pressing OK.
    pub on_stage_locale: UiValueCallback<Locale>,
    /// Applies the custom proxy URI typed into `proxy_uri_input`.
    pub on_apply_proxy_uri: UiVoidCallback,
    /// Toggles the IPv6 preference flag inside Proxy Settings.
    pub on_toggle_ipv6: UiVoidCallback,
    /// Dismisses the popup modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for QuickPopupActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickPopupActions").finish_non_exhaustive()
    }
}

/// Renders the searchable Telegram-style Language selection popup with radio-on-LEFT and `flat_text_btn`.
#[must_use]
pub fn render_language_picker_modal(
    snapshot: &UiSnapshot,
    locale: Locale,
    staged_locale: Option<Locale>,
    search_input: &Entity<LuxuryTextInput>,
    query: &str,
    theme: &LuxuryTheme,
    actions: &QuickPopupActions,
) -> impl IntoElement {
    let selected = staged_locale.unwrap_or(locale);
    let list = render_language_rows(selected, query, theme, &actions.on_stage_locale);
    let cancel_back = Rc::clone(&actions.on_open_overlay);
    let apply_back = Rc::clone(&actions.on_open_overlay);
    let emit_locale = Rc::clone(&actions.on_command);
    let mut next_settings = snapshot.control_center.settings.clone();
    next_settings.locale_code = CompactString::from(selected.code());

    let (title, ok_label, cancel_label) = match locale {
        Locale::Ru => ("Язык", "ОК", "Отмена"),
        _ => ("Language", "OK", "Cancel"),
    };

    let card = div()
        .flex()
        .flex_col()
        .w(px(theme.scaled(360.0).clamp(290.0, 540.0)))
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(super::quick_settings_sections::settings_card_border(theme))
        .rounded(theme.scaled_px(14.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .overflow_hidden()
        .child(
            div()
                .px(theme.scaled_px(22.0))
                .pt(theme.scaled_px(18.0))
                .pb(theme.scaled_px(10.0))
                .text_color(theme.text_primary)
                .text_size(theme.scaled_px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(search_input.clone())
        .child(list)
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .px(px(16.0))
                .py(px(12.0))
                .child(flat_text_btn(
                    "lang-picker-cancel",
                    cancel_label,
                    theme.active_text,
                    theme.row_hover,
                    move |_, window, cx| cancel_back(ActiveOverlay::QuickSettings, window, cx),
                ))
                .child(flat_text_btn(
                    "lang-picker-ok",
                    ok_label,
                    theme.active_text,
                    theme.row_hover,
                    move |_, window, cx| {
                        emit_locale(CoreCommand::UpdateSettings(next_settings.clone()));
                        apply_back(ActiveOverlay::QuickSettings, window, cx);
                    },
                )),
        );

    animated_modal_backdrop("lang-picker-backdrop", card, theme, &actions.on_close)
}

fn render_language_rows(
    selected: Locale,
    query: &str,
    theme: &LuxuryTheme,
    on_stage: &UiValueCallback<Locale>,
) -> Div {
    let q = query.trim().to_lowercase();
    let languages = [
        (Locale::Ru, "Русский", "Russian"),
        (Locale::En, "English", "English"),
    ];
    let mut list = div().flex().flex_col().py(px(6.0));
    for (ix, (item_locale, native, english)) in languages.into_iter().enumerate() {
        if !q.is_empty()
            && !native.to_lowercase().contains(&q)
            && !english.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        let radio_state = if selected == item_locale {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        let pick = Rc::clone(on_stage);
        let hover_bg = theme.row_hover;
        list = list.child(
            div()
                .id(("lang-row", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(16.0))
                .w_full()
                .px(px(22.0))
                .py(px(8.0))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| pick(item_locale, window, cx))
                .child(radio_circle(radio_state, theme))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .child(native),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .text_size(px(12.0))
                                .child(english),
                        ),
                ),
        );
    }
    list
}

pub(super) fn radio_circle(state: ToggleState, theme: &LuxuryTheme) -> Div {
    let is_selected = state.is_enabled();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(18.0))
        .h(px(18.0))
        .rounded_full()
        .border_2()
        .border_color(if is_selected {
            theme.accent
        } else {
            theme.text_muted
        })
        .when(is_selected, |el| {
            el.child(div().w(px(9.0)).h(px(9.0)).rounded_full().bg(theme.accent))
        })
}
