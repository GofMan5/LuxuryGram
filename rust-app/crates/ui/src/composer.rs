//! Clean `46px` Telegram Desktop / `LuxuryGram` composer bar: attach button, borderless
//! multi-line IME text input, emoji drawer toggle, and dynamic voice/send action button.

use core::fmt;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    App, Div, Entity, FontWeight, InteractiveElement as _, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{ComposerVisibility, GhostSendWithoutSound, SpyToggles};
use luxurygram_domain::{CoreCommand, MsgId, PeerId, SendSoundOverride, TopicId, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::tooltips::build_hover_tooltip;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::composer_drawers::{render_attachments_strip, render_auxiliary_drawer};
use crate::icons::{UiIconRef, common_icons, luxury_icons, render_ui_icon};
use crate::state::{ComposerDraftState, ComposerDrawer};
use crate::theme::{LuxuryTheme, with_alpha};

/// Callback dispatching outgoing message text for `(peer, topic)`.
pub type SendMessageCallback = Rc<dyn Fn(PeerId, TopicId, &mut Window, &mut App)>;

/// Interactive callbacks dispatched by [`render_composer`].
#[derive(Clone)]
pub struct ComposerActions {
    /// Dispatches outgoing send/edit commands to `crates/core`.
    pub on_send: SendMessageCallback,
    /// Clears the active reply or edit banner.
    pub on_clear_context: UiVoidCallback,
    /// Cycles [`SendSoundOverride`] (`UseDefault` -> `ForceSilent` -> `ForceWithSound`).
    pub on_cycle_sound: UiVoidCallback,
    /// Switches [`ComposerDrawer`] (`Closed`, `Formatting`, `EmojiStickers`).
    pub on_toggle_drawer: UiValueCallback<ComposerDrawer>,
    /// Opens the native file picker and stages chosen attachments onto the draft.
    pub on_attach_files: UiVoidCallback,
    /// Removes a staged attachment by `client_id`.
    pub on_remove_attachment: UiValueCallback<u64>,
    /// Inserts text (emoji or markdown wrapper) at the composer cursor.
    pub on_insert_snippet: UiValueCallback<&'static str>,
    /// Cancels multi-message selection or emits bulk forward/delete commands.
    pub on_command: CommandCallback,
}

impl fmt::Debug for ComposerActions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComposerActions").finish_non_exhaustive()
    }
}

/// Renders the `46px` Telegram-style message composer anchored below the chat timeline.
#[must_use]
pub fn render_composer(
    snapshot: &UiSnapshot,
    draft: &ComposerDraftState,
    composer_input: &Entity<LuxuryTextInput>,
    draft_preview_text: &str,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ComposerActions,
) -> Option<Div> {
    let active_peer = snapshot.active_chat?;
    let active_topic = snapshot.active_topic;
    let ghost_silent = resolve_ghost_silent(snapshot);
    let receive_only = snapshot
        .control_center
        .settings
        .spy
        .contains(SpyToggles::RECEIVE_ONLY_MODE);

    let has_content =
        ActiveFlag::from(!draft_preview_text.trim().is_empty() || !draft.attachments.is_empty());
    let mention_chip = detect_mention_by_id(draft_preview_text).map(|uid| {
        pill_badge(
            SharedString::from(format!("Mention-by-ID: @{uid}")),
            theme.accent_subtle,
            theme.accent,
        )
    });
    let banner = render_context_banner(draft, locale, theme, &actions.on_clear_context);
    let attachments_strip = render_attachments_strip(draft, theme, &actions.on_remove_attachment);
    let aux_drawer = render_auxiliary_drawer(draft.drawer, theme, &actions.on_insert_snippet);
    let input_row = render_composer_bar(
        snapshot,
        active_peer,
        active_topic,
        draft,
        composer_input,
        has_content,
        ghost_silent,
        locale,
        theme,
        actions,
    );

    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w_full()
            .bg(theme.sidebar_bg)
            .border_t_1()
            .border_color(theme.border_subtle)
            .when(receive_only, |el| {
                el.child(div().px(px(14.0)).pt(px(6.0)).child(pill_badge(
                    "Receive-Only Mode active — outgoing messages blocked",
                    with_alpha(theme.warning, 0.16),
                    theme.warning,
                )))
            })
            .when_some(mention_chip, |el, chip| {
                el.child(div().px(px(14.0)).pt(px(6.0)).child(chip))
            })
            .when_some(banner, ParentElement::child)
            .when_some(attachments_strip, |el, strip| {
                el.child(div().px(px(14.0)).pt(px(6.0)).child(strip))
            })
            .when_some(aux_drawer, |el, drawer| {
                el.child(div().px(px(14.0)).pt(px(6.0)).child(drawer))
            })
            .child(input_row),
    )
}

fn detect_mention_by_id(text: &str) -> Option<&str> {
    let token = text.split_whitespace().last()?;
    let digits = token.strip_prefix('@')?;
    if digits.len() >= 3 && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(digits)
    } else {
        None
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "composer 46px row coordinates attach, borderless input, emoji, and dynamic send/voice button"
)]
fn render_composer_bar(
    snapshot: &UiSnapshot,
    active_peer: PeerId,
    active_topic: TopicId,
    draft: &ComposerDraftState,
    composer_input: &Entity<LuxuryTextInput>,
    has_content: ActiveFlag,
    ghost_silent: ActiveFlag,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ComposerActions,
) -> Div {
    let visibility = snapshot.control_center.settings.composer_visibility;
    let on_attach = Rc::clone(&actions.on_attach_files);
    let on_emoji = Rc::clone(&actions.on_toggle_drawer);
    let on_sound = Rc::clone(&actions.on_cycle_sound);

    let show_send = ActiveFlag::from(has_content.is_active() || draft.editing.is_some());
    let is_editing = ActiveFlag::from(draft.editing.is_some());
    let sound_badge = sound_hint_label(draft.sound_override, ghost_silent, locale);
    let hover_bg = theme.row_hover;

    div()
        .flex()
        .items_center()
        .gap(theme.scaled_px(4.0))
        .w_full()
        .h(theme.scaled_px(46.0))
        .px(theme.scaled_px(8.0))
        .when(visibility.contains(ComposerVisibility::ATTACH), |el| {
            el.child(clean_composer_icon_btn(
                "composer-attach-btn",
                UiIconRef::new(luxury_icons::MSG_ATTACH, "📎", 20.0),
                theme.text_secondary,
                hover_bg,
                "Attach Files",
                theme,
                move |window, cx| on_attach(window, cx),
            ))
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .child(composer_input.clone()),
        )
        .when_some(sound_badge, |el, tip| {
            let click_sound = Rc::clone(&on_sound);
            el.child(clean_composer_icon_btn(
                "composer-ttl-sound-btn",
                UiIconRef::new(luxury_icons::MSG_TTL, "🔕", 16.0),
                theme.accent,
                hover_bg,
                tip,
                theme,
                move |window, cx| click_sound(window, cx),
            ))
        })
        .when(visibility.contains(ComposerVisibility::EMOJI), |el| {
            let emoji_color = if draft.drawer == ComposerDrawer::EmojiStickers {
                theme.accent
            } else {
                theme.text_secondary
            };
            el.child(clean_composer_icon_btn(
                "composer-emoji-btn",
                UiIconRef::new(luxury_icons::MSG_EMOJI, "☺", 20.0),
                emoji_color,
                hover_bg,
                "Emoji & Quick Reactions",
                theme,
                move |window, cx| on_emoji(ComposerDrawer::EmojiStickers, window, cx),
            ))
        })
        .child(render_composer_send_or_voice(
            active_peer,
            active_topic,
            show_send,
            is_editing,
            visibility,
            locale,
            theme,
            actions,
        ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "switches composer trailing trigger cleanly between voice note and send/save button"
)]
fn render_composer_send_or_voice(
    active_peer: PeerId,
    active_topic: TopicId,
    show_send: ActiveFlag,
    is_editing: ActiveFlag,
    visibility: ComposerVisibility,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ComposerActions,
) -> gpui::Stateful<Div> {
    let hover_bg = theme.row_hover;
    let on_voice = Rc::clone(&actions.on_attach_files);
    let on_send = Rc::clone(&actions.on_send);
    let on_sound = Rc::clone(&actions.on_cycle_sound);

    if show_send.is_active() || is_editing.is_active() {
        let send_tip = if is_editing.is_active() {
            lookup(locale, LangKey::ActionSave)
        } else {
            lookup(locale, LangKey::ComposerSend)
        };
        clean_composer_icon_btn(
            "composer-send-btn",
            UiIconRef::new(common_icons::SEND, "➤", 20.0),
            theme.accent_hover,
            hover_bg,
            send_tip,
            theme,
            move |window, cx| on_send(active_peer, active_topic, window, cx),
        )
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            cx.stop_propagation();
            on_sound(window, cx);
        })
    } else if visibility.contains(ComposerVisibility::VOICE_OR_ROUND) {
        clean_composer_icon_btn(
            "composer-voice-btn",
            UiIconRef::new(luxury_icons::MSG_VOICE, "🎙", 20.0),
            theme.text_secondary,
            hover_bg,
            "Attach Audio / Voice Note",
            theme,
            move |window, cx| on_voice(window, cx),
        )
    } else {
        clean_composer_icon_btn(
            "composer-send-btn",
            UiIconRef::new(common_icons::SEND, "➤", 20.0),
            theme.text_muted,
            hover_bg,
            lookup(locale, LangKey::ComposerSend),
            theme,
            move |window, cx| on_send(active_peer, active_topic, window, cx),
        )
    }
}

fn clean_composer_icon_btn(
    id: &'static str,
    icon: UiIconRef,
    fg: gpui::Rgba,
    hover_bg: gpui::Rgba,
    tooltip_text: impl Into<SharedString>,
    theme: &LuxuryTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    let tip: SharedString = tooltip_text.into();
    let tip_theme = theme.clone();
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(theme.scaled_px(36.0))
        .h(theme.scaled_px(36.0))
        .rounded_full()
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_, cx| build_hover_tooltip(tip.clone(), &tip_theme, cx))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(render_ui_icon(
            UiIconRef::new(icon.path, icon.fallback_glyph, theme.scaled(icon.size_px)),
            fg,
        ))
}

fn resolve_ghost_silent(snapshot: &UiSnapshot) -> ActiveFlag {
    let ghost_profile = snapshot
        .active_account
        .map_or(snapshot.control_center.settings.ghost.global, |acct| {
            snapshot.control_center.settings.ghost.effective_for(acct)
        });
    let active = match ghost_profile.send_without_sound {
        GhostSendWithoutSound::Always => true,
        GhostSendWithoutSound::InGhostMode => snapshot
            .control_center
            .effective_ghost
            .any_packet_suppressed(),
        _ => false,
    };
    ActiveFlag::from(active)
}

fn render_context_banner(
    draft: &ComposerDraftState,
    locale: Locale,
    theme: &LuxuryTheme,
    on_clear: &UiVoidCallback,
) -> Option<Div> {
    let (title, snippet): (String, SharedString) = if let Some(edit_id) = draft.editing {
        (
            lookup(locale, LangKey::ActionSave).to_owned(),
            SharedString::from(format!("Message #{}", edit_id.msg.get())),
        )
    } else if let Some((reply_id, preview)) = &draft.reply_to {
        let one_line: String = preview
            .chars()
            .map(|c| {
                if matches!(c, '\r' | '\n' | '\t') {
                    ' '
                } else {
                    c
                }
            })
            .take(80)
            .collect();
        (format!("Reply #{reply_id}"), SharedString::from(one_line))
    } else {
        return None;
    };
    let clear_cb = Rc::clone(on_clear);

    Some(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .px(px(14.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .flex_1()
                    .min_w_0()
                    .child(div().w(px(2.0)).h(px(26.0)).rounded_full().bg(theme.accent))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_color(theme.accent)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_color(theme.text_secondary)
                                    .text_size(px(12.0))
                                    .truncate()
                                    .child(snippet),
                            ),
                    ),
            )
            .child(action_pill(
                "composer-cancel-context",
                "×",
                ButtonVariant::Ghost,
                theme,
                move |_, window, cx| clear_cb(window, cx),
            )),
    )
}

fn sound_hint_label(
    override_mode: SendSoundOverride,
    ghost_silent: ActiveFlag,
    locale: Locale,
) -> Option<SharedString> {
    match override_mode {
        SendSoundOverride::ForceSilent => Some(SharedString::from("Silent send (click to cycle)")),
        SendSoundOverride::ForceWithSound => Some(SharedString::from(lookup(
            locale,
            LangKey::ComposerSendWithSound,
        ))),
        _ if ghost_silent.is_active() => Some(SharedString::from("Ghost silent send")),
        _ => None,
    }
}

/// Pure helper advancing [`SendSoundOverride`] through `Default -> ForceSilent -> ForceWithSound`.
#[must_use]
pub const fn next_sound_override(current: SendSoundOverride) -> SendSoundOverride {
    match current {
        SendSoundOverride::ForceSilent => SendSoundOverride::ForceWithSound,
        SendSoundOverride::ForceWithSound => SendSoundOverride::UseDefault,
        _ => SendSoundOverride::ForceSilent,
    }
}

/// Builds a [`CoreCommand::SendTextMessage`] or [`CoreCommand::EditMessage`] payload from draft state.
#[must_use]
pub fn build_composer_submit_command(
    peer: PeerId,
    topic: TopicId,
    text: String,
    draft: &ComposerDraftState,
) -> Option<CoreCommand> {
    if text.trim().is_empty() {
        return None;
    }
    if let Some(id) = draft.editing {
        return Some(CoreCommand::EditMessage { id, new_text: text });
    }
    let reply_to: Option<MsgId> = draft.reply_to.as_ref().map(|(id, _)| *id);
    Some(CoreCommand::SendTextMessage {
        peer,
        topic,
        text,
        reply_to,
        sound: draft.sound_override,
    })
}

/// Formats a staged attachment badge label cleanly for tests and previews.
#[must_use]
pub fn format_attachment_summary(file_name: &str, size_bytes: u64) -> CompactString {
    let kb = size_bytes.div_ceil(1024).max(1);
    CompactString::from(format!("{file_name} · {kb} KB"))
}
