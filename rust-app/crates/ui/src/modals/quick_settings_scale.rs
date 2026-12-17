//! `TDesktop` horizontal interface scale slider (`100% / 110% / 125% / 150%`) and default toggle.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement as _, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::LuxurySettings;
use luxurygram_domain::{CoreCommand, ToggleState};
use luxurygram_l10n::Locale;

use crate::callbacks::CommandCallback;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_scale_slider_section(
    settings: &LuxurySettings,
    locale: Locale,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let (scale_label, default_label) = match locale {
        Locale::Ru => ("Масштаб интерфейса", "Масштаб по умолчанию (100%)"),
        _ => ("Interface scale", "Default interface scale (100%)"),
    };
    let pills = render_scale_pills_row(settings, theme, on_command);
    let slider_with_pills = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(16.0))
        .w_full()
        .child(render_scale_slider_bar(settings, theme, on_command))
        .child(pills);

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(14.5)))
                .font_weight(FontWeight::MEDIUM)
                .child(scale_label),
        )
        .child(slider_with_pills)
        .child(
            div()
                .w_full()
                .h(px(1.0))
                .bg(with_alpha(theme.text_primary, 0.06)),
        )
        .child(render_default_scale_row(
            settings,
            default_label,
            theme,
            on_command,
        ))
}

fn render_scale_pills_row(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let mut pills = div().flex().flex_none().items_center().gap(px(6.0));
    for scale in [100_u16, 110, 125, 150] {
        let active = settings.ui_scale_percent == scale;
        let emit = Rc::clone(on_command);
        let mut next = settings.clone();
        next.ui_scale_percent = scale;
        let hover_bg = with_alpha(theme.text_primary, 0.08);
        pills = pills.child(
            div()
                .id(("qs-scale-pill", usize::from(scale)))
                .cursor_pointer()
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(if active {
                    with_alpha(theme.accent, 0.45)
                } else {
                    with_alpha(theme.text_primary, 0.08)
                })
                .bg(if active {
                    with_alpha(theme.accent, 0.22)
                } else {
                    theme.surface_elevated
                })
                .hover(move |s| if active { s } else { s.bg(hover_bg) })
                .text_color(if active {
                    theme.active_text
                } else {
                    theme.text_secondary
                })
                .text_size(px(theme.scaled(12.5)))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .on_click(move |_, _, _| emit(CoreCommand::UpdateSettings(next.clone())))
                .child(format!("{scale}%")),
        );
    }
    pills
}

fn render_default_scale_row(
    settings: &LuxurySettings,
    default_label: &'static str,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Stateful<Div> {
    let is_default_100 = if settings.ui_scale_percent == 100 {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let toggle_emit = Rc::clone(on_command);
    let mut toggled = settings.clone();
    toggled.ui_scale_percent = if settings.ui_scale_percent == 100 {
        125
    } else {
        100
    };
    let hover_bg = with_alpha(theme.text_primary, 0.04);

    div()
        .id("qs-scale-default-toggle")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .px(px(6.0))
        .py(px(6.0))
        .rounded(px(9.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, _, _| toggle_emit(CoreCommand::UpdateSettings(toggled.clone())))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(13.5)))
                .child(default_label),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(4.0))
                .child(
                    div()
                        .text_color(theme.active_text)
                        .text_size(px(theme.scaled(12.0)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}%", settings.ui_scale_percent)),
                )
                .child(compact_toggle_knob(is_default_100, theme)),
        )
}

fn render_scale_slider_bar(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let fill_ratio = match settings.ui_scale_percent {
        0..=104 => 0.14,
        105..=117 => 0.42,
        118..=137 => 0.70,
        _ => 1.0,
    };
    let active_stop = match settings.ui_scale_percent {
        0..=104 => 100_u16,
        105..=117 => 110_u16,
        118..=137 => 125_u16,
        _ => 150_u16,
    };

    let mut stops_row = div().flex().items_center().w_full().h(px(24.0));
    for (ix, scale) in [100_u16, 110, 125, 150].into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        let mut next = settings.clone();
        next.ui_scale_percent = scale;
        let is_active = active_stop == scale;
        let mut stop = div()
            .id(("qs-scale", usize::from(scale)))
            .cursor_pointer()
            .flex()
            .flex_1()
            .h(px(24.0))
            .items_center()
            .on_click(move |_, _, _| emit(CoreCommand::UpdateSettings(next.clone())));
        stop = match ix {
            0 => stop.justify_start(),
            3 => stop.justify_end(),
            _ => stop.justify_center(),
        };
        stops_row = stops_row.child(stop.when(is_active, |el| {
            el.child(
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .rounded_full()
                    .bg(theme.active_text)
                    .border_2()
                    .border_color(with_alpha(theme.accent, 0.45)),
            )
        }));
    }

    div()
        .relative()
        .flex()
        .flex_1()
        .min_w(px(180.0))
        .items_center()
        .h(px(24.0))
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .h(px(4.0))
                .rounded_full()
                .bg(with_alpha(theme.text_primary, 0.10)),
        )
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .w(gpui::relative(fill_ratio))
                .h(px(4.0))
                .rounded_full()
                .bg(theme.accent),
        )
        .child(stops_row)
}

/// Sleek rounded-`9px` Settings switch row pairing a title (and optional subtitle) with a pill toggle.
pub(super) fn modern_switch_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    state: ToggleState,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = theme.row_hover;
    let label_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(13.5)))
                .child(label.into()),
        )
        .when_some(subtitle, |el, sub| {
            el.child(
                div()
                    .text_color(theme.text_muted)
                    .text_size(px(theme.scaled(11.5)))
                    .child(sub),
            )
        });

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .px(px(6.0))
        .py(px(9.0))
        .rounded(px(9.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(label_col)
        .child(compact_toggle_knob(state, theme))
}

pub(super) fn compact_toggle_knob(state: ToggleState, theme: &LuxuryTheme) -> Div {
    let (track_bg, thumb_left) = match state {
        ToggleState::Enabled => (theme.accent, 23.0),
        ToggleState::Disabled => (with_alpha(theme.text_muted, 0.38), 3.0),
    };
    div()
        .relative()
        .flex_none()
        .w(px(42.0))
        .h(px(22.0))
        .rounded_full()
        .bg(track_bg)
        .child(
            div()
                .absolute()
                .top(px(3.0))
                .left(px(thumb_left))
                .w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .bg(gpui::rgba(0xFFFF_FFFF)),
        )
}
