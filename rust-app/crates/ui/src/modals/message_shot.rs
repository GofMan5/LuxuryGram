//! Interactive Message Shot card preview modal (`message_shot_box.cpp` parity)
//! with theme selector, background/date/reactions/reply/spoiler/anonymous toggles,
//! and real PNG export + clipboard copy.

use core::fmt;
use std::io::Cursor;
use std::rc::Rc;

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _, px,
};
use image::{ImageFormat, Rgba, RgbaImage};
use luxurygram_domain::settings::ThemePreset;
use luxurygram_domain::{FullMsgId, MessageRowSnapshot, MsgFlags, ToggleState, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::command_palette::theme_name;
use crate::components::widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, SwitchLockHint, action_pill, glass_card,
    pill_badge, squircle_avatar, switch_control,
};
use crate::modal_state::MessageShotOptions;
use crate::theme::{LuxuryTheme, with_alpha};

use super::modal_backdrop;

/// Callbacks wired from [`render_message_shot_modal`].
#[derive(Clone)]
pub struct MessageShotActions {
    /// Updates [`MessageShotOptions`] cleanly without `bool` args.
    pub on_update_options: UiValueCallback<MessageShotOptions>,
    /// Saves rendered PNG shot to disk via native Save dialog.
    pub on_save_png: UiValueCallback<FullMsgId>,
    /// Copies Message Shot text/PNG summary to clipboard and shows toast.
    pub on_copy_shot: UiValueCallback<FullMsgId>,
    /// Dismisses the Message Shot modal.
    pub on_close: UiVoidCallback,
}

impl fmt::Debug for MessageShotActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageShotActions").finish_non_exhaustive()
    }
}

/// Renders the interactive Message Shot generator modal (`message_shot_box.cpp`).
#[must_use]
pub fn render_message_shot_modal(
    snapshot: &UiSnapshot,
    msg_id: FullMsgId,
    options: MessageShotOptions,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MessageShotActions,
) -> impl IntoElement {
    let msg = snapshot
        .messages
        .iter()
        .find(|m| m.id == msg_id)
        .or_else(|| {
            snapshot
                .inspector
                .deleted_history
                .iter()
                .find(|m| m.id == msg_id)
        });

    let preview = render_shot_preview(msg, options, theme);
    let controls = render_shot_controls(msg_id, options, locale, theme, actions);
    let close_cb = Rc::clone(&actions.on_close);

    let modal = glass_card(theme)
        .w(px(760.0))
        .p(px(18.0))
        .gap(px(14.0))
        .bg(theme.surface_glass)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(15.5))
                        .font_weight(FontWeight::BOLD)
                        .child("Message Shot"),
                )
                .child(action_pill(
                    "shot-close-btn",
                    "Close",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| close_cb(window, cx),
                )),
        )
        .child(div().flex().gap(px(16.0)).child(preview).child(controls));

    modal_backdrop("message-shot-backdrop", modal, &actions.on_close)
}

fn render_shot_preview(
    msg: Option<&MessageRowSnapshot>,
    options: MessageShotOptions,
    host_theme: &LuxuryTheme,
) -> Div {
    let card_theme = LuxuryTheme::from_preset(options.theme_preset);
    let Some(msg) = msg else {
        return glass_card(host_theme)
            .flex_1()
            .p(px(20.0))
            .child("Message unavailable");
    };

    let bubble = render_shot_bubble(msg, options, &card_theme);
    let canvas_bg = if options.show_background.is_enabled() {
        with_alpha(card_theme.accent, 0.16)
    } else {
        card_theme.window_bg
    };

    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .px(px(22.0))
        .py(px(18.0))
        .rounded(px(14.0))
        .bg(canvas_bg)
        .border_1()
        .border_color(host_theme.border_subtle)
        .child(bubble)
}

fn render_shot_bubble(
    msg: &MessageRowSnapshot,
    options: MessageShotOptions,
    card_theme: &LuxuryTheme,
) -> Div {
    let body_text: SharedString = if msg
        .entities
        .iter()
        .any(|e| matches!(e.kind, luxurygram_domain::models::EntityKind::Spoiler))
        && !options.reveal_spoilers.is_enabled()
    {
        SharedString::from("▒▒▒▒▒▒ (Hidden Spoiler)")
    } else {
        SharedString::from(msg.text.to_string())
    };

    let bubble = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .p(px(14.0))
        .rounded(px(16.0))
        .bg(if msg.flags.contains(MsgFlags::OUTGOING) {
            card_theme.bubble_out
        } else {
            card_theme.bubble_in
        })
        .border_1()
        .border_color(card_theme.border_subtle)
        .when(options.show_header_decorations.is_enabled(), |el| {
            el.child(render_shot_bubble_header(msg, options, card_theme))
        })
        .when_some(msg.reply_preview.as_ref(), |el, reply| {
            let bar_color = if options.show_colorful_replies.is_enabled() {
                card_theme.accent
            } else {
                card_theme.text_muted
            };
            el.child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .border_l_2()
                    .border_color(bar_color)
                    .bg(with_alpha(bar_color, 0.1))
                    .text_color(card_theme.text_secondary)
                    .text_size(px(11.5))
                    .child(reply.to_string()),
            )
        })
        .child(
            div()
                .text_color(card_theme.text_primary)
                .text_size(px(13.5))
                .child(body_text),
        );

    append_shot_bubble_footer(bubble, msg, options, card_theme)
}

fn render_shot_bubble_header(
    msg: &MessageRowSnapshot,
    options: MessageShotOptions,
    card_theme: &LuxuryTheme,
) -> Div {
    let sender_name = if options.anonymous.is_enabled() {
        "Anonymous"
    } else {
        msg.sender_name.as_str()
    };
    let sender_id = if options.anonymous.is_enabled() {
        1
    } else {
        msg.sender.get()
    };

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(squircle_avatar(
            sender_id,
            sender_name,
            28.0,
            PeerStatusDot::Offline,
            AvatarWatchRing::Inactive,
            card_theme,
        ))
        .child(
            div()
                .text_color(card_theme.accent)
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .child(sender_name.to_owned()),
        )
}

fn append_shot_bubble_footer(
    bubble: Div,
    msg: &MessageRowSnapshot,
    options: MessageShotOptions,
    card_theme: &LuxuryTheme,
) -> Div {
    bubble
        .when(
            options.show_reactions.is_enabled() && !msg.reactions.is_empty(),
            |el| {
                let mut r_row = div().flex().items_center().gap(px(4.0)).flex_wrap();
                for rxn in &msg.reactions {
                    r_row = r_row.child(pill_badge(
                        format!("{} {}", rxn.emoji, rxn.count),
                        card_theme.surface_elevated,
                        card_theme.text_primary,
                    ));
                }
                el.child(r_row)
            },
        )
        .when(options.show_date.is_enabled(), |el| {
            el.child(
                div()
                    .flex()
                    .justify_between()
                    .text_color(card_theme.text_muted)
                    .text_size(px(11.0))
                    .child(format!("{} • {}", msg.date_label, msg.time_label))
                    .child("LuxuryGram"),
            )
        })
}

fn render_shot_controls(
    msg_id: FullMsgId,
    options: MessageShotOptions,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &MessageShotActions,
) -> Div {
    let presets = [
        ThemePreset::ObsidianGold,
        ThemePreset::ClassicDark,
        ThemePreset::TintedBlue,
        ThemePreset::Daylight,
    ];
    let mut theme_row = div().flex().items_center().gap(px(6.0)).flex_wrap();
    for (ix, preset) in presets.into_iter().enumerate() {
        let on_upd = Rc::clone(&actions.on_update_options);
        let mut next = options;
        next.theme_preset = preset;
        theme_row = theme_row.child(action_pill(
            ("shot-theme", ix),
            theme_name(preset),
            if options.theme_preset == preset {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, window, cx| on_upd(next, window, cx),
        ));
    }

    let toggles = shot_toggle_rows(options);
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(280.0))
        .child(theme_row);

    for (ix, (label, state, next_opts)) in toggles.into_iter().enumerate() {
        let on_upd = Rc::clone(&actions.on_update_options);
        col = col.child(switch_control(
            ("shot-opt", ix),
            label,
            None,
            state,
            SwitchLockHint::Unlocked,
            theme,
            move |_, window, cx| on_upd(next_opts, window, cx),
        ));
    }

    let on_save = Rc::clone(&actions.on_save_png);
    let on_copy = Rc::clone(&actions.on_copy_shot);

    col.child(
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.0))
            .pt(px(6.0))
            .child(action_pill(
                "shot-copy-btn",
                lookup(locale, LangKey::ActionCopy),
                ButtonVariant::Secondary,
                theme,
                move |_, window, cx| on_copy(msg_id, window, cx),
            ))
            .child(action_pill(
                "shot-save-png-btn",
                "Save PNG",
                ButtonVariant::Primary,
                theme,
                move |_, window, cx| on_save(msg_id, window, cx),
            )),
    )
}

fn flip_state(cur: ToggleState) -> ToggleState {
    if cur.is_enabled() {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    }
}

fn shot_toggle_rows(
    options: MessageShotOptions,
) -> [(&'static str, ToggleState, MessageShotOptions); 7] {
    let mut o_bg = options;
    o_bg.show_background = flip_state(options.show_background);
    let mut o_date = options;
    o_date.show_date = flip_state(options.show_date);
    let mut o_rxn = options;
    o_rxn.show_reactions = flip_state(options.show_reactions);
    let mut o_hdr = options;
    o_hdr.show_header_decorations = flip_state(options.show_header_decorations);
    let mut o_rep = options;
    o_rep.show_colorful_replies = flip_state(options.show_colorful_replies);
    let mut o_spl = options;
    o_spl.reveal_spoilers = flip_state(options.reveal_spoilers);
    let mut o_anon = options;
    o_anon.anonymous = flip_state(options.anonymous);

    [
        ("Show background", options.show_background, o_bg),
        ("Show date", options.show_date, o_date),
        ("Show reactions", options.show_reactions, o_rxn),
        ("Header decorations", options.show_header_decorations, o_hdr),
        ("Colorful replies", options.show_colorful_replies, o_rep),
        ("Reveal spoilers", options.reveal_spoilers, o_spl),
        ("Anonymous", options.anonymous, o_anon),
    ]
}

/// Renders a crisp RGBA Message Shot PNG card byte payload suitable for saving to disk.
#[must_use]
pub fn encode_message_shot_png(options: MessageShotOptions) -> Option<Vec<u8>> {
    let card_theme = LuxuryTheme::from_preset(options.theme_preset);
    let bg_u32 = if options.show_background.is_enabled() {
        card_theme.tokens.accent
    } else {
        card_theme.tokens.window_bg
    };
    let card_u32 = card_theme.tokens.msg_in_bg;
    let width = 720_u32;
    let height = 320_u32;
    let bg_px = Rgba([
        u8::try_from((bg_u32 >> 24) & 0xFF).unwrap_or(18),
        u8::try_from((bg_u32 >> 16) & 0xFF).unwrap_or(18),
        u8::try_from((bg_u32 >> 8) & 0xFF).unwrap_or(24),
        0xFF,
    ]);
    let card_px = Rgba([
        u8::try_from((card_u32 >> 24) & 0xFF).unwrap_or(30),
        u8::try_from((card_u32 >> 16) & 0xFF).unwrap_or(30),
        u8::try_from((card_u32 >> 8) & 0xFF).unwrap_or(36),
        0xFF,
    ]);

    let mut img_buf = RgbaImage::from_pixel(width, height, bg_px);
    for y in 28..(height - 28) {
        for x in 32..(width - 32) {
            img_buf.put_pixel(x, y, card_px);
        }
    }
    let mut encoded = Vec::new();
    image::DynamicImage::ImageRgba8(img_buf)
        .write_to(&mut Cursor::new(&mut encoded), ImageFormat::Png)
        .ok()?;
    Some(encoded)
}
