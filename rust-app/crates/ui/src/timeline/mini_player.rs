//! Inline mini-player strip docked under the chat header when music is loaded.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use luxurygram_domain::settings::GeneralToggles;
use luxurygram_domain::{CoreCommand, UiSnapshot};

use super::TimelineActions;
use crate::icons::{
    UiIconRef, common_icons, inline_bytes_preview, luxury_icons, render_ui_icon, themed_svg_icon,
};
use crate::state::ActiveOverlay;
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_mini_player_strip(
    snapshot: &UiSnapshot,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<gpui::Stateful<Div>> {
    snapshot.player.track_id?;
    let player = &snapshot.player;
    let adaptive = snapshot
        .control_center
        .settings
        .general
        .contains(GeneralToggles::ADAPTIVE_COVER_COLOR);
    let accent = if adaptive {
        player.adaptive_accent_rgb.map_or(theme.accent, gpui::rgb)
    } else {
        theme.accent
    };
    let toggle_play = Rc::clone(&actions.on_command);
    let open_expanded = Rc::clone(&actions.on_open_overlay);
    let play_icon = if player.is_playing {
        UiIconRef::new(common_icons::PAUSE, "⏸", 14.0)
    } else {
        UiIconRef::new(common_icons::PLAY, "▶", 14.0)
    };
    let cover = inline_bytes_preview(player.cover_bytes.as_deref(), 24.0, 24.0, 5.0, move || {
        themed_svg_icon(luxury_icons::NO_COVER_SVG, 20.0, accent)
    });

    Some(
        div()
            .id("timeline-mini-player")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .w_full()
            .h(px(36.0))
            .px(px(16.0))
            .bg(with_alpha(accent, 0.14))
            .border_b_1()
            .border_color(with_alpha(accent, 0.35))
            .on_click(move |_, window, cx| {
                open_expanded(ActiveOverlay::ExpandedPlayer, window, cx);
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(cover)
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(player.track_title.to_string()),
                    )
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .text_size(px(11.5))
                            .truncate()
                            .child(format!("· {}", player.artist)),
                    ),
            )
            .child(render_mini_player_right(
                player,
                play_icon,
                theme,
                toggle_play,
            )),
    )
}

fn render_mini_player_right(
    player: &luxurygram_domain::PlayerSnapshot,
    play_icon: UiIconRef,
    theme: &LuxuryTheme,
    toggle_play: crate::callbacks::CommandCallback,
) -> Div {
    let hover_bg = theme.row_hover;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(11.0))
                .child(format!(
                    "{:02}:{:02} / {:02}:{:02}",
                    player.position_secs / 60,
                    player.position_secs % 60,
                    player.duration_secs / 60,
                    player.duration_secs % 60,
                )),
        )
        .child(
            div()
                .id("mini-player-toggle-play")
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(px(26.0))
                .h(px(26.0))
                .rounded_full()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    toggle_play(CoreCommand::PlayerTogglePlay);
                })
                .child(render_ui_icon(play_icon, theme.accent_hover)),
        )
}
