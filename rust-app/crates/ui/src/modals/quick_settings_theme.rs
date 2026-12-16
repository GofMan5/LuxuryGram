//! Theme preview cards, accent swatch selector, and quick toggle rows inside [`QuickSettings`](super::quick_settings).

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px, rgba,
};
use luxurygram_domain::CoreCommand;
use luxurygram_domain::settings::{GeneralToggles, LuxurySettings, ThemePreset, ToggleState};
use luxurygram_l10n::Locale;

use crate::callbacks::{CommandCallback, UiValueCallback};
use crate::components::widgets::{SwitchLockHint, switch_control};
use crate::theme::{LuxuryTheme, preset_preview_tokens, with_alpha};

pub(super) fn render_theme_cards_section(
    active: ThemePreset,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let header = match locale {
        Locale::Ru => "Цветовая тема",
        _ => "Color theme",
    };
    let presets = [
        (
            ThemePreset::ClassicDark,
            match locale {
                Locale::Ru => "Классика",
                _ => "Classic",
            },
        ),
        (
            ThemePreset::Daylight,
            match locale {
                Locale::Ru => "Дневная",
                _ => "Day",
            },
        ),
        (
            ThemePreset::TintedBlue,
            match locale {
                Locale::Ru => "Синяя",
                _ => "Tinted",
            },
        ),
        (
            ThemePreset::ObsidianGold,
            match locale {
                Locale::Ru => "Ночная",
                _ => "Night",
            },
        ),
    ];

    let mut row = div().flex().items_center().gap(px(8.0)).w_full();
    for (ix, (preset, label)) in presets.into_iter().enumerate() {
        let active_flag = if active == preset {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        row = row.child(render_mini_theme_card(
            ix,
            preset,
            label,
            active_flag,
            theme,
            on_command,
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(6.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child(header),
        )
        .child(row)
}

fn render_mini_theme_card(
    ix: usize,
    preset: ThemePreset,
    label: &'static str,
    active_state: ToggleState,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> gpui::Stateful<Div> {
    let tokens = preset_preview_tokens(preset);
    let is_active = active_state.is_enabled();
    let emit = Rc::clone(on_command);
    let card_border = if is_active {
        theme.accent_hover
    } else {
        theme.border_subtle
    };

    let preview = div()
        .flex()
        .flex_col()
        .justify_between()
        .w_full()
        .h(px(46.0))
        .p(px(6.0))
        .rounded(px(6.0))
        .bg(rgba(tokens.window_bg))
        .child(
            div()
                .w(px(34.0))
                .h(px(10.0))
                .rounded(px(4.0))
                .bg(rgba(tokens.msg_in_bg)),
        )
        .child(
            div().flex().justify_end().w_full().child(
                div()
                    .w(px(34.0))
                    .h(px(10.0))
                    .rounded(px(4.0))
                    .bg(rgba(tokens.msg_out_bg)),
            ),
        );

    let radio = div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(14.0))
        .h(px(14.0))
        .rounded_full()
        .border_1()
        .border_color(if is_active {
            theme.accent_hover
        } else {
            theme.text_muted
        })
        .when(is_active, |el| {
            el.child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded_full()
                    .bg(theme.accent_hover),
            )
        });

    div()
        .id(("qs-theme-card", ix))
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .flex_1()
        .gap(px(5.0))
        .p(px(6.0))
        .rounded(px(8.0))
        .bg(theme.surface_card)
        .border_2()
        .border_color(card_border)
        .on_click(move |_, _, _| emit(CoreCommand::SetThemePreset(preset)))
        .child(preview)
        .child(
            div().flex().items_center().gap(px(4.0)).child(radio).child(
                div()
                    .text_color(theme.text_primary)
                    .text_size(px(11.0))
                    .child(label),
            ),
        )
}

pub(super) fn render_accent_swatches(
    active_rgb: Option<u32>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select: &UiValueCallback<Option<u32>>,
) -> Div {
    let label = match locale {
        Locale::Ru => "Акцентный цвет",
        _ => "Accent color",
    };
    let swatches = [
        (None, theme.tokens.accent),
        (Some(0x0052_88C1), 0x5288_C1FF),
        (Some(0x003D_B5C9), 0x3DB5_C9FF),
        (Some(0x004D_B868), 0x4DB8_68FF),
        (Some(0x00D6_5E96), 0xD65E_96FF),
        (Some(0x00D4_AF37), 0xD4AF_37FF),
    ];

    let mut row = div().flex().items_center().gap(px(10.0));
    for (ix, (override_rgb, display_rgba)) in swatches.into_iter().enumerate() {
        let selected = active_rgb == override_rgb;
        let pick = Rc::clone(on_select);
        row = row.child(
            div()
                .id(("qs-accent-swatch", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(px(24.0))
                .h(px(24.0))
                .rounded_full()
                .bg(rgba(display_rgba))
                .border_2()
                .border_color(if selected {
                    rgba(0xFFFF_FFFF)
                } else {
                    with_alpha(rgba(display_rgba), 0.0)
                })
                .on_click(move |_, window, cx| pick(override_rgb, window, cx))
                .when(selected, |el| {
                    el.child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded_full()
                            .bg(rgba(0xFFFF_FFFF)),
                    )
                }),
        );
    }

    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(6.0))
        .py(px(4.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(row)
}

pub(super) fn render_quick_toggle_rows(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let (tray_label, anim_label) = match locale {
        Locale::Ru => ("Показывать иконку в трее", "Анимации интерфейса"),
        _ => ("Show tray icon", "Interface animations"),
    };
    let switches = [
        (
            "qs-toggle-mica",
            SharedString::from("Mica Alt"),
            GeneralToggles::MICA_BACKDROP,
            settings.general.contains(GeneralToggles::MICA_BACKDROP),
        ),
        (
            "qs-toggle-tray",
            SharedString::from(tray_label),
            GeneralToggles::HIDE_NOTIFICATION_BADGE,
            !settings
                .general
                .contains(GeneralToggles::HIDE_NOTIFICATION_BADGE),
        ),
        (
            "qs-toggle-anim",
            SharedString::from(anim_label),
            GeneralToggles::INTERFACE_ANIMATIONS,
            settings
                .general
                .contains(GeneralToggles::INTERFACE_ANIMATIONS),
        ),
    ];

    let mut col = div().flex().flex_col().gap(px(2.0));
    for (id, label, bit, is_on) in switches {
        let state = if is_on {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        let mut next = settings.clone();
        next.general.toggle(bit);
        let emit = Rc::clone(on_command);
        col = col.child(switch_control(
            id,
            label,
            None,
            state,
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| emit(CoreCommand::UpdateSettings(next.clone())),
        ));
    }
    col
}
