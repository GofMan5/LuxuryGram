//! Reusable luxury visual primitives: squircle avatars, glass cards, pill badges,
//! switches, QR matrices, and floating toasts.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Div, ElementId, FontWeight,
    ImageSource, InteractiveElement, IntoElement, ObjectFit, ParentElement, Rgba, SharedString,
    Stateful, StatefulInteractiveElement, Styled, StyledImage as _, Window, div, ease_out_quint,
    img, prelude::FluentBuilder as _, px,
};
use luxurygram_design_tokens::SQUIRCLE_CORNER_SMOOTHING;
use luxurygram_domain::ToggleState;
use luxurygram_domain::settings::AppIconKind;

use crate::icons::{app_icon_emblem, decode_inline_image};
use crate::state::{QrMatrixCache, ToastBanner, ToastSeverity};
use crate::theme::{LuxuryTheme, MotionSetting, peer_identity_color, with_alpha};

/// Visual tone for [`action_pill`] buttons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ButtonVariant {
    /// Solid gold/accent fill for primary CTAs.
    Primary,
    /// Subtle translucent surface for secondary actions.
    #[default]
    Secondary,
    /// Transparent pill highlighted only when hovered or active.
    Ghost,
    /// High-contrast destructive / warning fill.
    Danger,
}

/// Online indicator state for [`squircle_avatar`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant peer presence dot state"
)]
pub enum PeerStatusDot {
    /// Peer offline or status hidden.
    #[default]
    Offline,
    /// Peer currently online.
    Online,
}

/// Gold Watch Media ring indicator for [`squircle_avatar`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant avatar watch-ring state"
)]
pub enum AvatarWatchRing {
    /// Chat is not under Watch Media monitoring.
    #[default]
    Inactive,
    /// Chat has Watch Media active (renders an Obsidian Gold outline).
    Watched,
}

/// Shift-lock indicator shown beside Ghost Mode switches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant lock status indicator"
)]
pub enum SwitchLockHint {
    /// Unlocked and governed by master toggle.
    #[default]
    Unlocked,
    /// Shift-locked against master Ghost Mode toggle.
    Locked,
}

/// Extracts up to two uppercase initials from a peer display name.
#[must_use]
pub fn format_peer_initials(title: &str) -> SharedString {
    let mut initials = String::with_capacity(4);
    for word in title.split_whitespace().take(2) {
        if let Some(first) = word.chars().next() {
            for upper in first.to_uppercase() {
                initials.push(upper);
            }
        }
    }
    if initials.is_empty() {
        initials.push('L');
    }
    SharedString::from(initials)
}

/// Renders a peer squircle avatar with smooth corners, optional online dot, and Watch ring.
#[must_use]
pub fn squircle_avatar(
    peer_id: i64,
    title: &str,
    size_px: f32,
    presence: PeerStatusDot,
    watch_ring: AvatarWatchRing,
    theme: &LuxuryTheme,
) -> Div {
    peer_avatar(peer_id, title, None, size_px, presence, watch_ring, theme)
}

/// Renders a circular/squircle peer avatar preferring decoded [`gpui::Image`] bytes when loaded,
/// cleanly falling back to peer-colored initials in headless tests or before avatar sync.
#[must_use]
pub fn peer_avatar(
    peer_id: i64,
    title: &str,
    avatar_bytes: Option<&[u8]>,
    size_px: f32,
    presence: PeerStatusDot,
    watch_ring: AvatarWatchRing,
    theme: &LuxuryTheme,
) -> Div {
    let base_color = peer_identity_color(peer_id);
    let corner_scale = (theme.avatar_corners / 23.0).clamp(0.0, 1.0);
    let radius = (size_px * 0.5) * corner_scale;
    let font_px = (size_px * 0.36).max(11.0);
    let initials = format_peer_initials(title);

    let fallback_badge = {
        let txt = initials;
        move || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(size_px))
                .h(px(size_px))
                .rounded(px(radius))
                .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
                .bg(base_color)
                .text_color(gpui::rgb(0xFF_FFFF))
                .text_size(px(font_px))
                .font_weight(FontWeight::SEMIBOLD)
                .child(txt.clone())
                .into_any_element()
        }
    };

    let avatar_el = if let Some(decoded) = avatar_bytes.and_then(decode_inline_image) {
        img(ImageSource::Image(decoded))
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(radius))
            .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
            .object_fit(ObjectFit::Cover)
            .with_fallback(fallback_badge)
            .into_any_element()
    } else {
        fallback_badge()
    };

    let mut frame = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px(radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .overflow_hidden()
        .child(avatar_el);

    if watch_ring == AvatarWatchRing::Watched {
        frame = frame.border_2().border_color(theme.accent);
    }

    if presence == PeerStatusDot::Online {
        let dot_size = (size_px * 0.26).clamp(8.0, 12.0);
        frame = frame.child(
            div()
                .absolute()
                .bottom(px(0.0))
                .right(px(0.0))
                .w(px(dot_size))
                .h(px(dot_size))
                .rounded_full()
                .bg(theme.success)
                .border_2()
                .border_color(theme.sidebar_bg),
        );
    }

    frame
}

/// Builds an elevated translucent card surface with a 1px hairline border.
#[must_use]
pub fn glass_card(theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .bg(theme.surface_card)
        .border_1()
        .border_color(theme.border_subtle)
        .rounded(px(theme.menu_radius + 4.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
}

/// Compact pill badge used for unread counters, `@` mentions, and Anti-Recall tags.
#[must_use]
pub fn pill_badge(label: impl Into<SharedString>, bg_color: Rgba, fg_color: Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .px(px(7.0))
        .py(px(2.0))
        .rounded_full()
        .bg(bg_color)
        .text_color(fg_color)
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label.into())
}

/// Interactive pill button with hover states and no raw boolean parameters.
pub fn action_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, hover_bg, fg, border) = match variant {
        ButtonVariant::Primary => (
            theme.accent,
            theme.accent_hover,
            gpui::rgba(theme.tokens.fg_on_accent),
            theme.accent,
        ),
        ButtonVariant::Secondary => (
            theme.surface_elevated,
            with_alpha(theme.surface_elevated, 0.95),
            theme.text_primary,
            theme.border_subtle,
        ),
        ButtonVariant::Ghost => (
            with_alpha(theme.surface_card, 0.0),
            theme.surface_card,
            theme.text_secondary,
            with_alpha(theme.border_subtle, 0.0),
        ),
        ButtonVariant::Danger => (
            theme.danger,
            with_alpha(theme.danger, 0.85),
            gpui::rgba(0xFFFF_FFFF),
            theme.danger,
        ),
    };

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(theme.menu_radius))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(label.into())
}

/// Interactive labeled switch row supporting optional Shift-lock badges for Ghost Mode.
pub fn switch_control(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    state: ToggleState,
    lock: SwitchLockHint,
    theme: &LuxuryTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let track_bg = match state {
        ToggleState::Enabled => theme.accent,
        ToggleState::Disabled => with_alpha(theme.text_muted, 0.35),
    };
    let thumb_offset = match state {
        ToggleState::Enabled => 18.0,
        ToggleState::Disabled => 2.0,
    };
    let hover_bg = with_alpha(theme.surface_elevated, 0.72);

    let mut label_col = div().flex().flex_col().gap(px(2.0)).flex_1().child(
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_color(theme.text_primary)
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .child(title.into())
            .when(lock == SwitchLockHint::Locked, |el| {
                el.child(pill_badge(
                    "LOCKED",
                    with_alpha(theme.gold_badge, 0.22),
                    theme.gold_badge,
                ))
            }),
    );

    if let Some(desc) = subtitle {
        label_col = label_col.child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(11.5))
                .child(desc),
        );
    }

    let knob = div()
        .relative()
        .flex_none()
        .w(px(36.0))
        .h(px(20.0))
        .rounded_full()
        .bg(track_bg)
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .left(px(thumb_offset))
                .w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .bg(gpui::rgba(0xFFFF_FFFF)),
        );

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(theme.menu_radius))
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(label_col)
        .child(knob)
}

/// Renders a precomputed QR matrix as a crisp module grid inside a quiet-zone frame.
#[must_use]
pub fn render_qr_matrix(matrix: &QrMatrixCache, pixel_size: f32, theme: &LuxuryTheme) -> Div {
    let width_u16 = u16::try_from(matrix.width).unwrap_or(29).max(1);
    let cell_px = (pixel_size / f32::from(width_u16)).floor().max(2.0);
    let board_px = cell_px * f32::from(width_u16);

    let mut rows_col = div()
        .flex()
        .flex_col()
        .w(px(board_px))
        .h(px(board_px))
        .bg(theme.qr_light);

    for row_idx in 0..matrix.width {
        let start = row_idx.saturating_mul(matrix.width);
        let end = start.saturating_add(matrix.width).min(matrix.modules.len());
        let mut row_div = div().flex().flex_row().h(px(cell_px));
        for &is_dark in &matrix.modules[start..end] {
            let color = if is_dark {
                theme.qr_dark
            } else {
                theme.qr_light
            };
            row_div = row_div.child(div().w(px(cell_px)).h(px(cell_px)).bg(color));
        }
        rows_col = rows_col.child(row_div);
    }

    let margin_box = if (pixel_size - 188.0).abs() <= 12.0 {
        216.0
    } else {
        board_px + 28.0
    };

    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(margin_box))
        .h(px(margin_box))
        .rounded(px(14.0))
        .rounded_smoothing(SQUIRCLE_CORNER_SMOOTHING)
        .bg(theme.qr_light)
        .child(rows_col)
        .child(
            div()
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .p(px(4.0))
                .rounded_full()
                .bg(theme.qr_light)
                .child(
                    div()
                        .rounded_full()
                        .overflow_hidden()
                        .child(app_icon_emblem(AppIconKind::Default, 36.0, theme)),
                ),
        )
}

/// Renders the bottom-right floating toast notification stack.
#[must_use]
pub fn render_toast_host(
    toasts: &[ToastBanner],
    theme: &LuxuryTheme,
    on_dismiss: impl Fn(u64, &mut Window, &mut App) + Clone + 'static,
) -> Option<AnyElement> {
    if toasts.is_empty() {
        return None;
    }

    let mut stack = div()
        .absolute()
        .bottom(px(64.0))
        .right(px(20.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(360.0));

    for toast in toasts {
        let toast_id = toast.id;
        let dismiss = on_dismiss.clone();
        let stripe_color = match toast.severity {
            ToastSeverity::Info => theme.accent,
            ToastSeverity::Error => theme.danger,
        };
        let row = div()
            .id(("toast", toast_id))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(10.0))
            .w_full()
            .overflow_hidden()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(theme.menu_radius + 2.0))
            .bg(theme.surface_glass)
            .border_1()
            .border_color(stripe_color)
            .text_color(theme.text_primary)
            .text_size(px(12.5))
            .on_click(move |_, window, cx| dismiss(toast_id, window, cx))
            .child(
                div()
                    .flex_none()
                    .w(px(4.0))
                    .h(px(20.0))
                    .rounded_full()
                    .bg(stripe_color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(toast.message.to_string()),
            );
        let row_el = if theme.motion == MotionSetting::Normal {
            row.with_animation(
                ("toast-enter", toast_id),
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |el, delta| el.opacity(delta).mt(px(6.0 * (1.0 - delta))),
            )
            .into_any_element()
        } else {
            row.into_any_element()
        };
        stack = stack.child(row_el);
    }

    Some(stack.into_any_element())
}
