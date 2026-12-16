//! `TDesktop` horizontal interface scale slider (`100% / 110% / 125% / 150%`) and default toggle.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement as _, ParentElement, StatefulInteractiveElement as _,
    Styled, div, prelude::FluentBuilder as _, px,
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
    let label = match locale {
        Locale::Ru => "Масштаб по умолчанию",
        _ => "Default interface scale",
    };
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
    let hover_bg = theme.row_hover;

    let toggle_row = div()
        .id("qs-scale-default-toggle")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .px(px(22.0))
        .py(px(6.0))
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, _, _| toggle_emit(CoreCommand::UpdateSettings(toggled.clone())))
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(theme.scaled(13.5)))
                .child(label),
        )
        .child(compact_toggle_knob(is_default_100, theme));

    let slider_row = render_scale_slider_bar(settings, theme, on_command);
    div().flex().flex_col().child(toggle_row).child(slider_row)
}

fn render_scale_slider_bar(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let fill_ratio = match settings.ui_scale_percent {
        0..=104 => 0.04,
        105..=117 => 0.35,
        118..=137 => 0.67,
        _ => 1.0,
    };
    let active_stop = match settings.ui_scale_percent {
        0..=104 => 100_u16,
        105..=117 => 110_u16,
        118..=137 => 125_u16,
        _ => 150_u16,
    };

    let mut stops_row = div().flex().items_center().w_full().h(px(20.0));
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
            .h(px(20.0))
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
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(theme.accent),
            )
        }));
    }

    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .px(px(22.0))
        .pt(px(6.0))
        .pb(px(12.0))
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .items_center()
                .h(px(20.0))
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .right(px(0.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(theme.unread_muted_bg),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .w(gpui::relative(fill_ratio))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(theme.accent),
                )
                .child(stops_row),
        )
        .child(
            div()
                .w(px(40.0))
                .flex()
                .justify_end()
                .text_color(theme.active_text)
                .text_size(px(theme.scaled(13.0)))
                .font_weight(FontWeight::MEDIUM)
                .child(format!("{}%", settings.ui_scale_percent)),
        )
}

fn compact_toggle_knob(state: ToggleState, theme: &LuxuryTheme) -> Div {
    let (track_bg, thumb_left) = match state {
        ToggleState::Enabled => (theme.accent, 16.0),
        ToggleState::Disabled => (with_alpha(theme.text_muted, 0.35), 2.0),
    };
    div()
        .relative()
        .flex_none()
        .w(px(32.0))
        .h(px(18.0))
        .rounded_full()
        .bg(track_bg)
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .left(px(thumb_left))
                .w(px(14.0))
                .h(px(14.0))
                .rounded_full()
                .bg(gpui::rgba(0xFFFF_FFFF)),
        )
}
