//! Expanded Audio Player modal (`expanded_player_box.cpp`, `luxury_styles.style:244-275`):
//! `296px` width, `8px` radius album artwork (`nocover.svg` fallback), adaptive palette tint,
//! interactive seekbar, `Space` play/pause shortcut, and `Save Cover` / system viewer actions.

use core::fmt;
use std::rc::Rc;

use gpui::{
    FontWeight, InteractiveElement, IntoElement, ParentElement, Rgba, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use luxurygram_design_tokens::{
    LUXURY_PLAYER_BOX_WIDTH, LUXURY_PLAYER_CONTROLS_SKIP, LUXURY_PLAYER_COVER_RADIUS,
    SQUIRCLE_CORNER_SMOOTHING,
};
use luxurygram_domain::settings::GeneralToggles;
use luxurygram_domain::{CoreCommand, PlayerSnapshot, UiSnapshot};
use luxurygram_l10n::Locale;

use crate::callbacks::{CommandCallback, UiVoidCallback};
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card};
use crate::icons::{UiIconRef, common_icons, inline_bytes_preview, luxury_icons, themed_svg_icon};
use crate::theme::{LuxuryTheme, with_alpha};

use super::modal_backdrop;

/// Interactive callbacks wired from [`render_expanded_player`].
#[derive(Clone)]
pub struct ExpandedPlayerActions {
    /// Emits `PlayerTogglePlay`, `PlayerSeek`, or `PlayVoiceOrAudio`.
    pub on_command: CommandCallback,
    /// Writes active cover art to disk and opens it in the OS image viewer.
    pub on_open_cover: UiVoidCallback,
    /// Prompts or saves album cover art to disk.
    pub on_save_cover: UiVoidCallback,
    /// Dismisses the Expanded Audio Player modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for ExpandedPlayerActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExpandedPlayerActions")
            .finish_non_exhaustive()
    }
}

/// Renders the `296px` Expanded Audio Player modal (`expanded_player_box.cpp`).
#[must_use]
pub fn render_expanded_player(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ExpandedPlayerActions,
) -> impl IntoElement {
    let player = &snapshot.player;
    let adaptive = resolve_player_accent(snapshot, player, theme);
    let cover_el = render_cover_art(player, adaptive, theme, &actions.on_open_cover);
    let seek_el = render_seekbar(player, adaptive, theme, &actions.on_command);
    let controls_el = render_transport_row(player, locale, theme, actions);

    let title = if player.track_title.is_empty() {
        "No track playing"
    } else {
        player.track_title.as_str()
    };
    let artist = if player.artist.is_empty() {
        "LuxuryGram Audio"
    } else {
        player.artist.as_str()
    };

    let close_cb = Rc::clone(&actions.on_close);
    let save_cb = Rc::clone(&actions.on_save_cover);

    let modal = glass_card(theme)
        .w(px(LUXURY_PLAYER_BOX_WIDTH))
        .p(px(24.0))
        .gap(px(12.0))
        .bg(theme.surface_glass)
        .border_color(with_alpha(adaptive, 0.45))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("NOW PLAYING"),
                )
                .child(icon_tool_button(
                    "player-close-btn",
                    UiIconRef::new(common_icons::CLOSE_SVG, "✕", 14.0),
                    "Close",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_cb(window, cx),
                )),
        )
        .child(cover_el)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(14.0))
                        .child(artist.to_owned()),
                ),
        )
        .child(seek_el)
        .child(controls_el)
        .child(action_pill(
            "player-save-cover-btn",
            "Save Cover",
            ButtonVariant::Secondary,
            theme,
            move |_, window, cx| save_cb(window, cx),
        ));

    modal_backdrop("expanded-player-backdrop", modal, &actions.on_close)
}

fn resolve_player_accent(
    snapshot: &UiSnapshot,
    player: &PlayerSnapshot,
    theme: &LuxuryTheme,
) -> Rgba {
    if snapshot
        .control_center
        .settings
        .general
        .contains(GeneralToggles::ADAPTIVE_COVER_COLOR)
        && let Some(rgb24) = player.adaptive_accent_rgb
    {
        return gpui::rgba((rgb24 << 8) | 0xFF);
    }
    theme.accent
}

fn render_cover_art(
    player: &PlayerSnapshot,
    accent: Rgba,
    theme: &LuxuryTheme,
    on_open_cover: &UiVoidCallback,
) -> gpui::Stateful<gpui::Div> {
    let cover_size = LUXURY_PLAYER_BOX_WIDTH - 48.0;
    let fallback_bg = with_alpha(accent, 0.16);
    let fallback_border = with_alpha(accent, 0.38);
    let tint = accent;

    let art = inline_bytes_preview(
        player.cover_bytes.as_deref(),
        cover_size,
        cover_size,
        LUXURY_PLAYER_COVER_RADIUS,
        move || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(cover_size))
                .rounded(px(LUXURY_PLAYER_COVER_RADIUS))
                .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
                .bg(fallback_bg)
                .border_1()
                .border_color(fallback_border)
                .child(themed_svg_icon(luxury_icons::NO_COVER_SVG, 84.0, tint))
                .into_any_element()
        },
    );

    let open_cb = Rc::clone(on_open_cover);
    div()
        .id("player-cover-preview")
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(cover_size))
        .h(px(cover_size))
        .rounded(px(LUXURY_PLAYER_COVER_RADIUS))
        .border_1()
        .border_color(theme.border_subtle)
        .overflow_hidden()
        .on_click(move |_, window, cx| open_cb(window, cx))
        .child(art)
}

fn render_seekbar(
    player: &PlayerSnapshot,
    accent: Rgba,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> gpui::Div {
    let duration = player.duration_secs.max(1);
    let ratio = (f32::from(u16::try_from(player.position_secs.min(duration)).unwrap_or(u16::MAX))
        / f32::from(u16::try_from(duration).unwrap_or(u16::MAX)))
    .clamp(0.0, 1.0);
    let bar_w = LUXURY_PLAYER_BOX_WIDTH - 48.0;
    let fill_w = (bar_w * ratio).max(4.0);

    let mut segments = div()
        .flex()
        .w(px(bar_w))
        .h(px(6.0))
        .rounded_full()
        .bg(theme.surface_elevated)
        .overflow_hidden();
    for step in 0_u32..10 {
        let emit = Rc::clone(on_command);
        let seek_secs = duration.saturating_mul(step + 1) / 10;
        let seg_w = bar_w / 10.0;
        let filled = f32::from(u16::try_from((step + 1) * 10).unwrap_or(100)) <= ratio * 100.0;
        segments = segments.child(
            div()
                .id(("player-seek-step", usize::try_from(step).unwrap_or(0)))
                .cursor_pointer()
                .w(px(seg_w))
                .h_full()
                .bg(if filled {
                    accent
                } else {
                    with_alpha(accent, 0.0)
                })
                .on_click(move |_, _, _| {
                    emit(CoreCommand::PlayerSeek {
                        position_secs: seek_secs,
                    });
                }),
        );
    }

    let _ = fill_w;
    div().flex().flex_col().gap(px(4.0)).child(segments).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .text_color(theme.text_muted)
            .text_size(px(11.0))
            .child(format_mm_ss(player.position_secs))
            .child(format_mm_ss(player.duration_secs)),
    )
}

fn render_transport_row(
    player: &PlayerSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ExpandedPlayerActions,
) -> gpui::Div {
    let emit_prev = Rc::clone(&actions.on_command);
    let emit_toggle = Rc::clone(&actions.on_command);
    let emit_next = Rc::clone(&actions.on_command);
    let toggle_icon = if player.is_playing {
        UiIconRef::new(common_icons::PAUSE, "⏸", 18.0)
    } else {
        UiIconRef::new(common_icons::PLAY, "▶", 18.0)
    };
    let toggle_tip = if player.is_playing {
        "Pause (Space)"
    } else {
        "Play (Space)"
    };
    let back_secs = player.position_secs.saturating_sub(15);
    let fwd_secs = player
        .position_secs
        .saturating_add(15)
        .min(player.duration_secs);
    let _ = locale;

    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(LUXURY_PLAYER_CONTROLS_SKIP))
        .child(icon_tool_button(
            "player-prev-btn",
            UiIconRef::new(common_icons::BACK, "⏮", 16.0),
            "Back 15s",
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| {
                emit_prev(CoreCommand::PlayerSeek {
                    position_secs: back_secs,
                });
            },
        ))
        .child(icon_tool_button(
            "player-play-pause-btn",
            toggle_icon,
            SharedString::from(toggle_tip),
            ButtonVariant::Primary,
            theme,
            move |_, _, _| emit_toggle(CoreCommand::PlayerTogglePlay),
        ))
        .child(icon_tool_button(
            "player-next-btn",
            UiIconRef::new(common_icons::FORWARD, "⏭", 16.0),
            "Forward 15s",
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| {
                emit_next(CoreCommand::PlayerSeek {
                    position_secs: fwd_secs,
                });
            },
        ))
}

fn format_mm_ss(total_secs: u32) -> String {
    format!("{:02}:{:02}", total_secs / 60, total_secs % 60)
}
