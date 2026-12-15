//! Issue `#6` 9-item multi-selection action bar (`Select Between`, Attribution Forward,
//! `Message Shot`, `Clear`, `Delete`) and Forward Attribution modal.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::GeneralToggles;
use luxurygram_domain::{CoreCommand, ForwardAttribution, FullMsgId, PeerId, TopicId, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, format_selected_count, lookup};

use super::{ForwardModalActions, TimelineActions};
use crate::callbacks::ActiveFlag;
use crate::components::tooltips::icon_tool_button;
use crate::components::widgets::{ButtonVariant, action_pill, glass_card};
use crate::icons::{UiIconRef, common_icons};
use crate::modal_state::can_select_between;
use crate::state::{ActiveOverlay, ComposerDraftState};
use crate::theme::{LuxuryTheme, with_alpha};

pub(super) fn render_selection_bar(
    snapshot: &UiSnapshot,
    draft: &ComposerDraftState,
    active_peer: PeerId,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Option<Div> {
    if draft.selected_messages.is_empty() {
        return None;
    }

    let ids: Vec<FullMsgId> = draft.selected_messages.iter().copied().collect();
    let count_text = format_selected_count(locale, u64::try_from(ids.len()).unwrap_or(0));
    let on_clear = Rc::clone(&actions.on_clear_selection);
    let controls =
        build_selection_controls(snapshot, draft, active_peer, &ids, locale, theme, actions);

    Some(
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(16.0))
            .py(px(8.0))
            .bg(theme.surface_elevated)
            .border_t_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon_tool_button(
                        "sel-bar-cancel",
                        UiIconRef::new(common_icons::CLOSE_SVG, "×", 14.0),
                        lookup(locale, LangKey::ActionCancel),
                        ButtonVariant::Ghost,
                        theme,
                        move |_, window, cx| on_clear(window, cx),
                    ))
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(count_text.to_string())),
                    ),
            )
            .child(controls),
    )
}

fn build_selection_controls(
    snapshot: &UiSnapshot,
    draft: &ComposerDraftState,
    active_peer: PeerId,
    ids: &[FullMsgId],
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let compact = settings
        .general
        .contains(GeneralToggles::COMPACT_SELECTION_TOOLBAR);
    let selection_limit = if settings
        .general
        .contains(GeneralToggles::DISABLE_CHAT_SELECTION_LIMIT)
    {
        usize::MAX
    } else {
        100
    };
    let show_select_between = can_select_between(
        &draft.selected_messages,
        &snapshot.messages,
        selection_limit,
    );
    let saved_peer = snapshot
        .active_account
        .and_then(|acct| PeerId::try_new(acct.get()).ok())
        .unwrap_or(active_peer);
    let first_id = ids[0];

    let on_forward = Rc::clone(&actions.on_open_forward);
    let on_hide_author = Rc::clone(&actions.on_command);
    let on_hide_cap = Rc::clone(&actions.on_command);
    let on_shot = Rc::clone(&actions.on_open_overlay);

    let row = div()
        .flex()
        .items_center()
        .gap(px(if compact { 4.0 } else { 6.0 }))
        .child(icon_tool_button(
            "sel-bar-forward",
            UiIconRef::new(common_icons::FORWARD, "⤴", 16.0),
            lookup(locale, LangKey::ForwardVariants),
            ButtonVariant::Primary,
            theme,
            {
                let fwd_ids = ids.to_vec();
                move |_, window, cx| on_forward(fwd_ids.clone(), window, cx)
            },
        ))
        .child(icon_tool_button(
            "sel-bar-hide-author",
            UiIconRef::new(common_icons::STEALTH, "🕵", 16.0),
            lookup(locale, LangKey::ForwardWithoutAuthor),
            ButtonVariant::Secondary,
            theme,
            {
                let fwd_ids = ids.to_vec();
                move |_, _, _| {
                    on_hide_author(CoreCommand::ForwardMessages {
                        ids: fwd_ids.clone(),
                        to_peer: saved_peer,
                        to_topic: TopicId::NONE,
                        attribution: ForwardAttribution::HideAuthor,
                    });
                }
            },
        ))
        .child(icon_tool_button(
            "sel-bar-hide-caption",
            UiIconRef::new(common_icons::EYE_OFF_SVG, "∅", 16.0),
            lookup(locale, LangKey::ForwardWithoutCaption),
            ButtonVariant::Secondary,
            theme,
            {
                let fwd_ids = ids.to_vec();
                move |_, _, _| {
                    on_hide_cap(CoreCommand::ForwardMessages {
                        ids: fwd_ids.clone(),
                        to_peer: saved_peer,
                        to_topic: TopicId::NONE,
                        attribution: ForwardAttribution::HideCaptions,
                    });
                }
            },
        ))
        .child(icon_tool_button(
            "sel-bar-shot",
            UiIconRef::new(common_icons::MEDIA, "🖼", 16.0),
            "Message Shot",
            ButtonVariant::Secondary,
            theme,
            move |_, window, cx| on_shot(ActiveOverlay::MessageShot(first_id), window, cx),
        ));

    append_selection_tail_controls(
        row,
        active_peer,
        saved_peer,
        ids,
        draft.selection_range_active,
        ActiveFlag::from(show_select_between),
        locale,
        theme,
        actions,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "selection toolbar tail binds range-select, save-to-saved, and delete icons cleanly"
)]
fn append_selection_tail_controls(
    row: Div,
    active_peer: PeerId,
    saved_peer: PeerId,
    ids: &[FullMsgId],
    range_active: luxurygram_domain::ToggleState,
    show_select_between: ActiveFlag,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &TimelineActions,
) -> Div {
    let on_between = Rc::clone(&actions.on_select_between);
    let on_send_saved = Rc::clone(&actions.on_command);
    let on_delete = Rc::clone(&actions.on_command);

    row.when(show_select_between.is_active(), |el| {
        el.child(icon_tool_button(
            "sel-bar-between",
            UiIconRef::new(common_icons::SELECT, "☑", 16.0),
            "Select Between (Issue #6)",
            if range_active.is_enabled() {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, window, cx| on_between(window, cx),
        ))
    })
    .child(icon_tool_button(
        "sel-bar-send-saved",
        UiIconRef::new(common_icons::SEND, "➤", 16.0),
        lookup(locale, LangKey::ForwardToSaved),
        ButtonVariant::Secondary,
        theme,
        {
            let fwd_ids = ids.to_vec();
            move |_, _, _| {
                on_send_saved(CoreCommand::ForwardMessages {
                    ids: fwd_ids.clone(),
                    to_peer: saved_peer,
                    to_topic: TopicId::NONE,
                    attribution: ForwardAttribution::PreserveAuthor,
                });
            }
        },
    ))
    .child(icon_tool_button(
        "sel-bar-delete",
        UiIconRef::new(common_icons::DELETE, "🗑", 16.0),
        "Delete",
        ButtonVariant::Danger,
        theme,
        {
            let del_ids = ids.to_vec();
            move |_, _, _| {
                on_delete(CoreCommand::DeleteMessages {
                    ids: del_ids.clone(),
                    peer: active_peer,
                });
            }
        },
    ))
}

/// Renders the dedicated Forward Attribution modal (`Hide Author` / `Hide Captions`) over the shell.
#[must_use]
pub fn render_forward_modal(
    snapshot: &UiSnapshot,
    ids: &[FullMsgId],
    current: ForwardAttribution,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ForwardModalActions,
) -> impl IntoElement {
    let target_peer = snapshot
        .active_chat
        .or_else(|| snapshot.dialogs.first().map(|d| d.peer))
        .or_else(|| PeerId::try_new(1).ok());

    let choices = [
        (ForwardAttribution::PreserveAuthor, "Preserve Author"),
        (
            ForwardAttribution::HideAuthor,
            lookup(locale, LangKey::ForwardWithoutAuthor),
        ),
        (
            ForwardAttribution::HideCaptions,
            lookup(locale, LangKey::ForwardWithoutCaption),
        ),
        (ForwardAttribution::HideAuthorAndCaptions, "Strip Both"),
    ];

    let mut btns = div().flex().flex_col().gap(px(6.0));
    for (ix, (attr, label)) in choices.into_iter().enumerate() {
        let select_cb = Rc::clone(&actions.on_select_attribution);
        btns = btns.child(action_pill(
            ("fwd-attr", ix),
            label,
            if attr == current {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, window, cx| select_cb(attr, window, cx),
        ));
    }

    let cancel_close = Rc::clone(&actions.on_close);
    let backdrop_close = Rc::clone(&actions.on_close);
    let confirm_cb = Rc::clone(&actions.on_confirm);

    let modal = glass_card(theme)
        .w(px(360.0))
        .p(px(18.0))
        .gap(px(12.0))
        .bg(theme.surface_glass)
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(px(15.0))
                .font_weight(FontWeight::BOLD)
                .child(format!(
                    "{} ({})",
                    lookup(locale, LangKey::ForwardOptions),
                    ids.len()
                )),
        )
        .child(btns)
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(action_pill(
                    "fwd-modal-cancel",
                    lookup(locale, LangKey::ActionCancel),
                    ButtonVariant::Ghost,
                    theme,
                    move |_, window, cx| cancel_close(window, cx),
                ))
                .when_some(target_peer, |el, peer| {
                    el.child(action_pill(
                        "fwd-modal-send",
                        lookup(locale, LangKey::ForwardToSaved),
                        ButtonVariant::Primary,
                        theme,
                        move |_, window, cx| confirm_cb(peer, current, window, cx),
                    ))
                }),
        );

    div()
        .id("forward-modal-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(with_alpha(gpui::rgba(0x0000_00FF), 0.55))
        .on_click(move |_, window, cx| backdrop_close(window, cx))
        .child(
            div()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(modal),
        )
}
