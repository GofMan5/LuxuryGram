//! 1:1 Telegram Desktop mini chat theme preview cards (`Day` / `Dark` / `Tinted` / `Obsidian`),
//! 9 circular accent color dots + `Default theme accent` checkbox, and flat checkbox toggles.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px, rgba,
};
use luxurygram_domain::CoreCommand;
use luxurygram_domain::settings::{GeneralToggles, LuxurySettings, ThemePreset, ToggleState};
use luxurygram_l10n::Locale;

use super::quick_settings_scale::modern_switch_row;
use crate::callbacks::{CommandCallback, UiValueCallback};
use crate::theme::{LuxuryTheme, with_alpha};

struct MiniThemeCardSpec {
    preset: ThemePreset,
    label: &'static str,
    bg_rgba: u32,
    bubble_in_rgba: u32,
    bubble_out_rgba: u32,
    idle_ring_rgba: u32,
}

pub(super) fn render_theme_cards_section(
    active: ThemePreset,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let cards = [
        MiniThemeCardSpec {
            preset: ThemePreset::Daylight,
            label: match locale {
                Locale::Ru => "Дневная",
                _ => "Day",
            },
            bg_rgba: 0x7AC0_EAFF,
            bubble_in_rgba: 0xFFFF_FFFF,
            bubble_out_rgba: 0xEFFD_DEFF,
            idle_ring_rgba: 0xFFFF_FFCC,
        },
        MiniThemeCardSpec {
            preset: ThemePreset::ClassicDark,
            label: match locale {
                Locale::Ru => "Тёмная",
                _ => "Dark",
            },
            bg_rgba: 0x1A26_34FF,
            bubble_in_rgba: 0x293A_4CFF,
            bubble_out_rgba: 0x2B52_78FF,
            idle_ring_rgba: 0x8FA2_B5FF,
        },
        MiniThemeCardSpec {
            preset: ThemePreset::TintedBlue,
            label: match locale {
                Locale::Ru => "Синяя",
                _ => "Tinted",
            },
            bg_rgba: 0x2435_48FF,
            bubble_in_rgba: 0x3549_5EFF,
            bubble_out_rgba: 0x428A_C9FF,
            idle_ring_rgba: 0x8FA2_B5FF,
        },
        MiniThemeCardSpec {
            preset: ThemePreset::ObsidianGold,
            label: match locale {
                Locale::Ru => "Обсидиан",
                _ => "Obsidian",
            },
            bg_rgba: 0x1515_1BFF,
            bubble_in_rgba: 0x2424_2DFF,
            bubble_out_rgba: 0x8A6F_26FF,
            idle_ring_rgba: 0x8FA2_B5FF,
        },
    ];

    let mut row = div().flex().items_start().gap(px(10.0)).w_full();
    for (ix, spec) in cards.into_iter().enumerate() {
        let active_flag = if active == spec.preset {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        row = row.child(render_mini_theme_card(
            ix,
            &spec,
            active_flag,
            theme,
            on_command,
        ));
    }
    row
}

fn render_mini_theme_card(
    ix: usize,
    spec: &MiniThemeCardSpec,
    active_state: ToggleState,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> gpui::Stateful<Div> {
    let is_active = active_state.is_enabled();
    let emit = Rc::clone(on_command);
    let preset = spec.preset;
    let selected_blue = rgba(0x5288_C1FF);

    let radio = div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(18.0))
        .h(px(18.0))
        .rounded_full()
        .border_2()
        .border_color(if is_active {
            selected_blue
        } else {
            rgba(spec.idle_ring_rgba)
        })
        .when(is_active, |el| {
            el.child(div().w(px(9.0)).h(px(9.0)).rounded_full().bg(selected_blue))
        });

    let preview = div()
        .flex()
        .flex_col()
        .justify_between()
        .w_full()
        .h(px(88.0))
        .p(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(if is_active {
            theme.accent
        } else {
            with_alpha(theme.text_primary, 0.08)
        })
        .bg(rgba(spec.bg_rgba))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .w_full()
                .child(
                    div()
                        .w(gpui::relative(0.58))
                        .h(px(12.0))
                        .rounded(px(3.5))
                        .bg(rgba(spec.bubble_in_rgba)),
                )
                .child(
                    div().flex().justify_end().w_full().child(
                        div()
                            .w(gpui::relative(0.62))
                            .h(px(12.0))
                            .rounded(px(3.5))
                            .bg(rgba(spec.bubble_out_rgba)),
                    ),
                ),
        )
        .child(div().flex().justify_center().w_full().child(radio));

    div()
        .id(("qs-theme-card", ix))
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .flex_1()
        .gap(px(6.0))
        .on_click(move |_, _, _| emit(CoreCommand::SetThemePreset(preset)))
        .child(preview)
        .child(
            div()
                .text_color(if is_active {
                    theme.active_text
                } else {
                    theme.text_muted
                })
                .text_size(px(theme.scaled(12.0)))
                .when(is_active, |el| el.font_weight(FontWeight::MEDIUM))
                .child(spec.label),
        )
}

pub(super) fn render_accent_swatches(
    active_rgb: Option<u32>,
    locale: Locale,
    theme: &LuxuryTheme,
    on_select: &UiValueCallback<Option<u32>>,
) -> Div {
    let swatches = [
        (0x0040_A7E3_u32, 0x40A7_E3FF_u32),
        (0x004D_B868_u32, 0x4DB8_68FF_u32),
        (0x00B8_5C7E_u32, 0xB85C_7EFF_u32),
        (0x00C4_7B38_u32, 0xC47B_38FF_u32),
        (0x0091_76C9_u32, 0x9176_C9FF_u32),
        (0x00C7_584A_u32, 0xC758_4AFF_u32),
        (0x007D_8FA3_u32, 0x7D8F_A3FF_u32),
        (0x00D4_AF37_u32, 0xD4AF_37FF_u32),
    ];

    let mut dots_row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .w_full();

    for (ix, (override_rgb, display_rgba)) in swatches.into_iter().enumerate() {
        let selected = active_rgb == Some(override_rgb);
        let pick = Rc::clone(on_select);
        let color = rgba(display_rgba);
        dots_row = dots_row.child(
            div()
                .id(("qs-accent-swatch", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(px(28.0))
                .h(px(28.0))
                .rounded_full()
                .when(selected, |el| el.border_2().border_color(color))
                .on_click(move |_, window, cx| pick(Some(override_rgb), window, cx))
                .child(
                    div()
                        .w(px(if selected { 18.0 } else { 24.0 }))
                        .h(px(if selected { 18.0 } else { 24.0 }))
                        .rounded_full()
                        .bg(color),
                ),
        );
    }

    let default_label = match locale {
        Locale::Ru => "По умолчанию",
        _ => "Default",
    };
    let is_default = active_rgb.is_none();
    let reset_pick = Rc::clone(on_select);
    let hover_bg = theme.row_hover;

    dots_row.child(
        div()
            .id("qs-default-accent-checkbox")
            .cursor_pointer()
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(if is_default {
                theme.accent
            } else {
                theme.border_subtle
            })
            .bg(if is_default {
                with_alpha(theme.accent, 0.16)
            } else {
                theme.surface_elevated
            })
            .hover(move |s| if is_default { s } else { s.bg(hover_bg) })
            .text_color(if is_default {
                theme.accent
            } else {
                theme.text_primary
            })
            .text_size(px(theme.scaled(12.5)))
            .font_weight(if is_default {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .on_click(move |_, window, cx| reset_pick(None, window, cx))
            .child(default_label),
    )
}

pub(super) fn render_quick_toggle_rows(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let (badge_label, mica_label, anim_label, folders_label) = match locale {
        Locale::Ru => (
            "Счётчик непрочитанных",
            "Эффект Mica Alt",
            "Анимации интерфейса",
            "Компактные вкладки папок",
        ),
        _ => (
            "Show unread badge",
            "Mica Alt backdrop",
            "Interface animations",
            "Compact folder tabs",
        ),
    };
    let switches = [
        (
            "qs-toggle-tray",
            SharedString::from(badge_label),
            GeneralToggles::HIDE_NOTIFICATION_BADGE,
            !settings
                .general
                .contains(GeneralToggles::HIDE_NOTIFICATION_BADGE),
        ),
        (
            "qs-toggle-mica",
            SharedString::from(mica_label),
            GeneralToggles::MICA_BACKDROP,
            settings.general.contains(GeneralToggles::MICA_BACKDROP),
        ),
        (
            "qs-toggle-anim",
            SharedString::from(anim_label),
            GeneralToggles::INTERFACE_ANIMATIONS,
            settings
                .general
                .contains(GeneralToggles::INTERFACE_ANIMATIONS),
        ),
        (
            "qs-toggle-folders",
            SharedString::from(folders_label),
            GeneralToggles::FIT_ALL_FOLDER_TABS,
            settings
                .general
                .contains(GeneralToggles::FIT_ALL_FOLDER_TABS),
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
        col = col.child(modern_switch_row(
            id,
            label,
            None,
            state,
            theme,
            move |_, _, _| {
                emit(CoreCommand::UpdateSettings(next.clone()));
            },
        ));
    }
    col
}
