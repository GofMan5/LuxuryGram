//! Live Performance & Resource Telemetry HUD (`Ctrl+Shift+P`).

use std::rc::Rc;

use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, px};
use luxurygram_domain::UiSnapshot;
use luxurygram_l10n::{LangKey, Locale, format_cache_size, lookup};

use crate::callbacks::UiVoidCallback;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card, pill_badge};
use crate::state::LocalRenderTelemetry;
use crate::theme::{LuxuryTheme, with_alpha};

/// Renders the floating performance telemetry HUD (`Ctrl+Shift+P`).
#[must_use]
pub fn render_telemetry_hud(
    snapshot: &UiSnapshot,
    local: &LocalRenderTelemetry,
    locale: Locale,
    theme: &LuxuryTheme,
    on_close: &UiVoidCallback,
) -> Div {
    let t = &snapshot.telemetry;
    let effective_frame_us = t.last_frame_us.max(local.frame_ema_us);
    let budget_ok = effective_frame_us <= 8_333;
    let budget_color = if budget_ok {
        theme.success
    } else {
        theme.warning
    };
    let mem_label = format_cache_size(locale, t.rss_kib.saturating_mul(1024));
    let visible_rows = if local.visible_message_count > 0 {
        local.visible_message_count
    } else {
        t.rendered_feed_rows
    };

    let rows = render_metric_rows(
        snapshot,
        local,
        locale,
        effective_frame_us,
        visible_rows,
        mem_label.as_str(),
        theme,
    );
    let close_cb = Rc::clone(on_close);

    glass_card(theme)
        .absolute()
        .top(px(48.0))
        .right(px(16.0))
        .w(px(340.0))
        .p(px(14.0))
        .gap(px(10.0))
        .bg(theme.surface_glass)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .text_size(px(13.5))
                                .font_weight(FontWeight::BOLD)
                                .child(lookup(locale, LangKey::TelemetryHudTitle)),
                        )
                        .child(pill_badge(
                            if budget_ok { "120Hz" } else { "Warm" },
                            with_alpha(budget_color, 0.16),
                            budget_color,
                        )),
                )
                .child(action_pill(
                    "telemetry-close-btn",
                    "×",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_cb(window, cx),
                )),
        )
        .child(rows)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_color(theme.text_muted)
                .text_size(px(11.0))
                .child(format!("Snapshot gen #{}", snapshot.generation))
                .child(format!("Frames: {}", local.total_frames)),
        )
}

fn render_metric_rows(
    snapshot: &UiSnapshot,
    local: &LocalRenderTelemetry,
    locale: Locale,
    effective_frame_us: u64,
    visible_rows: usize,
    mem_label: &str,
    theme: &LuxuryTheme,
) -> Div {
    let t = &snapshot.telemetry;
    let metrics: [(&str, SharedString); 6] = [
        (
            lookup(locale, LangKey::TelemetryFrameTimeLabel),
            SharedString::from(format!(
                "{effective_frame_us} us (last {} us)",
                local.last_render_us
            )),
        ),
        (
            lookup(locale, LangKey::TelemetryVisibleRowsLabel),
            SharedString::from(format!("{visible_rows} / {}", snapshot.messages.len())),
        ),
        (
            lookup(locale, LangKey::TelemetryWorkerQueueLabel),
            SharedString::from(format!("{} pending", t.core_queue_depth)),
        ),
        (
            lookup(locale, LangKey::TelemetryStorageLatencyLabel),
            SharedString::from(format!("{} us", t.db_read_us)),
        ),
        (
            "Search latency",
            SharedString::from(format!("{} us", t.search_us)),
        ),
        (
            lookup(locale, LangKey::TelemetryMemoryUsageLabel),
            SharedString::from(mem_label.to_owned()),
        ),
    ];

    let mut rows = div().flex().flex_col().gap(px(6.0));
    for (label, value) in metrics {
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(theme.menu_radius - 2.0))
                .bg(theme.surface_elevated)
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .text_size(px(11.5))
                        .child(label),
                )
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                ),
        );
    }
    rows
}
