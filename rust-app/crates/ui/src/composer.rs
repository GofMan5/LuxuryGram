//! Intelligent message composer: reply/edit banner, staged attachments, formatting
//! toolbar, emoji quick-drawer, Ghost silent indicator, and multi-line IME text input.

use core::fmt;
use std::rc::Rc;

use compact_str::CompactString;
use gpui::{
    App, Div, Entity, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{ComposerVisibility, GhostSendWithoutSound, SpyToggles};
use luxurygram_domain::{CoreCommand, MsgId, PeerId, SendSoundOverride, TopicId, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::callbacks::{ActiveFlag, CommandCallback, UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{ButtonVariant, action_pill, pill_badge};
use crate::composer_drawers::{render_attachments_strip, render_auxiliary_drawer};
use crate::icons::{UiIconRef, common_icons, luxury_icons};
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

/// Renders the intelligent composer anchored below the active chat timeline.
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

    let mention_chip = detect_mention_by_id(draft_preview_text).map(|uid| {
        pill_badge(
            SharedString::from(format!("Mention-by-ID: @{uid} -> MentionName")),
            theme.accent_subtle,
            theme.accent,
        )
    });
    let banner = render_context_banner(draft, theme, &actions.on_clear_context);
    let attachments_strip = render_attachments_strip(draft, theme, &actions.on_remove_attachment);
    let aux_drawer = render_auxiliary_drawer(draft.drawer, theme, &actions.on_insert_snippet);
    let input_row = render_composer_input_row(
        snapshot,
        active_peer,
        active_topic,
        draft,
        composer_input,
        ghost_silent,
        locale,
        theme,
        actions,
    );

    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .w_full()
            .px(px(16.0))
            .py(px(10.0))
            .bg(theme.sidebar_bg)
            .border_t_1()
            .border_color(theme.border_subtle)
            .when(receive_only, |el| {
                el.child(pill_badge(
                    "Receive-Only Mode active — outgoing messages blocked",
                    with_alpha(theme.warning, 0.18),
                    theme.warning,
                ))
            })
            .when_some(mention_chip, ParentElement::child)
            .when_some(banner, ParentElement::child)
            .when_some(attachments_strip, ParentElement::child)
            .when_some(aux_drawer, ParentElement::child)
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
    reason = "renders unified composer toolbar from active chat & draft callbacks"
)]
fn render_composer_input_row(
    snapshot: &UiSnapshot,
    active_peer: PeerId,
    active_topic: TopicId,
    draft: &ComposerDraftState,
    composer_input: &Entity<LuxuryTextInput>,
    ghost_silent: ActiveFlag,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ComposerActions,
) -> Div {
    let visibility = snapshot.control_center.settings.composer_visibility;
    let on_voice_attach = Rc::clone(&actions.on_attach_files);
    let on_sound = Rc::clone(&actions.on_cycle_sound);
    let on_send = Rc::clone(&actions.on_send);

    let sound_label = sound_pill_label(draft.sound_override, ghost_silent, locale);
    let sound_variant = match draft.sound_override {
        SendSoundOverride::ForceSilent => ButtonVariant::Secondary,
        SendSoundOverride::ForceWithSound => ButtonVariant::Primary,
        _ if ghost_silent.is_active() => ButtonVariant::Secondary,
        _ => ButtonVariant::Ghost,
    };

    render_composer_left_tools(visibility, draft.drawer, theme, actions)
        .child(div().flex_1().child(composer_input.clone()))
        .when(
            visibility.contains(ComposerVisibility::VOICE_OR_ROUND),
            |el| {
                el.child(icon_tool_button(
                    "composer-voice-btn",
                    UiIconRef::new(luxury_icons::MSG_VOICE, "🎙", 18.0),
                    "Attach Audio / Voice Note",
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| on_voice_attach(window, cx),
                ))
            },
        )
        .child(icon_tool_button(
            "composer-ttl-sound-btn",
            UiIconRef::new(luxury_icons::MSG_TTL, "🔔", 16.0),
            sound_label,
            sound_variant,
            theme,
            move |_, window, cx| on_sound(window, cx),
        ))
        .child(icon_tool_button(
            "composer-send-btn",
            UiIconRef::new(common_icons::SEND, "➤", 18.0),
            if draft.editing.is_some() {
                lookup(locale, LangKey::ActionSave)
            } else {
                lookup(locale, LangKey::ComposerSend)
            },
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| on_send(active_peer, active_topic, window, cx),
        ))
}

fn render_composer_left_tools(
    visibility: ComposerVisibility,
    drawer: ComposerDrawer,
    theme: &LuxuryTheme,
    actions: &ComposerActions,
) -> Div {
    let on_attach = Rc::clone(&actions.on_attach_files);
    let on_cmd_insert = Rc::clone(&actions.on_insert_snippet);
    let on_fmt = Rc::clone(&actions.on_toggle_drawer);
    let on_emoji = Rc::clone(&actions.on_toggle_drawer);

    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .w_full()
        .when(visibility.contains(ComposerVisibility::ATTACH), |el| {
            el.child(icon_tool_button(
                "composer-attach-btn",
                UiIconRef::new(luxury_icons::MSG_ATTACH, "📎", 18.0),
                "Attach Files",
                ButtonVariant::Ghost,
                theme,
                move |_, window, cx| on_attach(window, cx),
            ))
        })
        .child(icon_tool_button(
            "composer-commands-btn",
            UiIconRef::new(luxury_icons::MSG_COMMANDS, "/", 18.0),
            "Insert Bot Command (/)",
            ButtonVariant::Ghost,
            theme,
            move |_, window, cx| on_cmd_insert("/", window, cx),
        ))
        .child(action_pill(
            "composer-formatting-btn",
            "Aa",
            if drawer == ComposerDrawer::Formatting {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            },
            theme,
            move |_, window, cx| on_fmt(ComposerDrawer::Formatting, window, cx),
        ))
        .when(visibility.contains(ComposerVisibility::EMOJI), |el| {
            el.child(icon_tool_button(
                "composer-emoji-btn",
                UiIconRef::new(luxury_icons::MSG_EMOJI, "☺", 18.0),
                "Emoji & Quick Reactions",
                if drawer == ComposerDrawer::EmojiStickers {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                },
                theme,
                move |_, window, cx| on_emoji(ComposerDrawer::EmojiStickers, window, cx),
            ))
        })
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
    theme: &LuxuryTheme,
    on_clear: &UiVoidCallback,
) -> Option<Div> {
    let (badge, snippet): (&str, SharedString) = if let Some(edit_id) = draft.editing {
        (
            "Editing",
            SharedString::from(format!("Message #{}", edit_id.msg.get())),
        )
    } else if let Some((reply_id, preview)) = &draft.reply_to {
        (
            "Reply",
            SharedString::from(format!("#{} · {preview}", reply_id.get())),
        )
    } else {
        return None;
    };
    let clear_cb = Rc::clone(on_clear);

    Some(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(theme.menu_radius))
            .bg(theme.surface_card)
            .border_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_1()
                    .overflow_hidden()
                    .child(pill_badge(
                        badge,
                        with_alpha(theme.accent, 0.2),
                        theme.accent,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_color(theme.text_secondary)
                            .text_size(px(12.0))
                            .child(snippet),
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

fn sound_pill_label(
    override_mode: SendSoundOverride,
    ghost_silent: ActiveFlag,
    locale: Locale,
) -> SharedString {
    match override_mode {
        SendSoundOverride::ForceSilent => SharedString::from("🔕 Silent"),
        SendSoundOverride::ForceWithSound => SharedString::from(format!(
            "🔊 {}",
            lookup(locale, LangKey::ComposerSendWithSound)
        )),
        _ if ghost_silent.is_active() => SharedString::from("🔕 Ghost"),
        _ => SharedString::from("🔔"),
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
