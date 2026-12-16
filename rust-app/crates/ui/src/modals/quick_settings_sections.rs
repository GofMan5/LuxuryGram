//! Grouped rounded-`12px` `General` and `Appearance` sections plus shared Settings cards.

use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    App, Div, FontWeight, InteractiveElement as _, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, Window, div, px,
};
use luxurygram_domain::CoreCommand;
use luxurygram_domain::settings::LuxurySettings;
use luxurygram_l10n::Locale;

use super::quick_settings::QuickSettingsActions;
use super::quick_settings_scale::render_scale_slider_section;
use super::quick_settings_theme::{
    render_accent_swatches, render_quick_toggle_rows, render_theme_cards_section,
};
use crate::state::{ActiveOverlay, ControlCenterTab};
use crate::theme::{LuxuryTheme, with_alpha};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PillSelection {
    Inactive,
    Active,
}

impl PillSelection {
    const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

pub(super) fn render_general_section(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let (lang_card_title, all_langs_label, scale_card_title, desktop_card_title) = match locale {
        Locale::Ru => (
            "Язык интерфейса",
            "Все языки…",
            "Масштаб интерфейса",
            "Окно и поведение",
        ),
        _ => (
            "Language",
            "All languages…",
            "Interface Scale",
            "Desktop & Behavior",
        ),
    };

    let lang_pills = render_language_pills(settings, locale, all_langs_label, theme, actions);
    let lang_card = settings_card(lang_card_title, theme).child(lang_pills);
    let scale_card = settings_card(scale_card_title, theme).child(render_scale_slider_section(
        settings,
        locale,
        theme,
        &actions.on_command,
    ));
    let desktop_card = settings_card(desktop_card_title, theme).child(render_quick_toggle_rows(
        settings,
        locale,
        theme,
        &actions.on_command,
    ));

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(lang_card)
        .child(scale_card)
        .child(desktop_card)
}

fn render_language_pills(
    settings: &LuxurySettings,
    locale: Locale,
    all_langs_label: &'static str,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let mut seg = div().flex().items_center().gap(px(6.0));
    for (id, code, label, target_loc) in [
        ("qs-lang-ru", "ru", "Русский", Locale::Ru),
        ("qs-lang-en", "en", "English", Locale::En),
    ] {
        let state = if locale == target_loc {
            PillSelection::Active
        } else {
            PillSelection::Inactive
        };
        let emit = Rc::clone(&actions.on_command);
        let mut next = settings.clone();
        next.locale_code = CompactString::const_new(code);
        seg = seg.child(segmented_pill(id, label, state, theme, move |_, _| {
            emit(CoreCommand::UpdateSettings(next.clone()));
        }));
    }
    let open_picker = Rc::clone(&actions.on_open_overlay);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .w_full()
        .child(seg)
        .child(segmented_pill(
            "qs-row-language",
            all_langs_label,
            PillSelection::Inactive,
            theme,
            move |window, cx| open_picker(ActiveOverlay::LanguagePicker, window, cx),
        ))
}

pub(super) fn render_appearance_section(
    settings: &LuxurySettings,
    active_accent_rgb: Option<u32>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &QuickSettingsActions,
) -> Div {
    let (theme_title, accent_title, adv_title, adv_action, open_label) = match locale {
        Locale::Ru => (
            "Цветовая тема",
            "Акцентный цвет",
            "Тонкая настройка",
            "Настройки радиусов, шрифта и .tdesktop-theme",
            "Открыть →",
        ),
        _ => (
            "Color Theme",
            "Accent Color",
            "Fine Tuning",
            "Radii, font & .tdesktop-theme overrides",
            "Open →",
        ),
    };
    let open_cc = Rc::clone(&actions.on_open_overlay);
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            settings_card(theme_title, theme).child(render_theme_cards_section(
                settings.theme_preset,
                locale,
                theme,
                &actions.on_command,
            )),
        )
        .child(
            settings_card(accent_title, theme).child(render_accent_swatches(
                active_accent_rgb,
                locale,
                theme,
                &actions.on_select_accent,
            )),
        )
        .child(settings_card(adv_title, theme).child(settings_action_row(
            "qs-open-cc-appearance",
            adv_action,
            open_label,
            theme,
            move |window, cx| {
                open_cc(
                    ActiveOverlay::ControlCenter(ControlCenterTab::Appearance),
                    window,
                    cx,
                );
            },
        )))
}

pub(super) fn settings_card(title: &'static str, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .gap(px(6.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(theme.surface_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .px(px(4.0))
                .text_color(theme.text_secondary)
                .text_size(px(theme.scaled(12.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
}

pub(super) fn settings_action_row(
    id: &'static str,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(9.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(13.5)))
                .child(label.into()),
        )
        .child(
            div()
                .text_color(theme.active_text)
                .text_size(px(theme.scaled(13.0)))
                .font_weight(FontWeight::MEDIUM)
                .child(value.into()),
        )
}

fn segmented_pill(
    id: &'static str,
    label: &'static str,
    selection: PillSelection,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let active = selection.is_active();
    let hover_bg = theme.row_hover;
    div()
        .id(id)
        .cursor_pointer()
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(if active {
            theme.accent
        } else {
            theme.border_subtle
        })
        .bg(if active {
            with_alpha(theme.accent, 0.16)
        } else {
            theme.surface_elevated
        })
        .hover(move |s| if active { s } else { s.bg(hover_bg) })
        .text_color(if active {
            theme.accent
        } else {
            theme.text_primary
        })
        .text_size(px(theme.scaled(12.5)))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
}
