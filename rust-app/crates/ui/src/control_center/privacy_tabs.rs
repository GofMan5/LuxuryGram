//! Privacy & filtering tabs inside Control Center (`GhostMode`, `AntiRecall`, `Filters`).

use std::rc::Rc;

use gpui::{Div, ParentElement, SharedString, Styled, div, px};
use luxurygram_domain::settings::{
    GeneralToggles, GhostFlags, GhostProfile, GhostReadBehavior, GhostSendWithoutSound,
    LuxurySettings, SpyToggles, ToggleState,
};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::{ControlCenterActions, ControlCenterInputs, SwitchValue};
use crate::components::widgets::{
    ButtonVariant, SwitchLockHint, action_pill, glass_card, pill_badge, switch_control,
};
use crate::theme::LuxuryTheme;

pub(super) fn render_ghost_tab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let acct = snapshot.active_account;
    let profile = acct.map_or(settings.ghost.global, |id| settings.ghost.effective_for(id));
    let flags = profile.flags;
    let master_on = flags.any_packet_suppressed();

    let rows: [(GhostFlags, GhostFlags, LangKey); 5] = [
        (
            GhostFlags::SUPPRESS_READ_MESSAGES,
            GhostFlags::LOCK_READ_MESSAGES,
            LangKey::GhostDontReadMessages,
        ),
        (
            GhostFlags::SUPPRESS_READ_STORIES,
            GhostFlags::LOCK_READ_STORIES,
            LangKey::GhostDontReadStories,
        ),
        (
            GhostFlags::SUPPRESS_ONLINE_PACKETS,
            GhostFlags::LOCK_ONLINE_PACKETS,
            LangKey::GhostDontSendOnline,
        ),
        (
            GhostFlags::SUPPRESS_UPLOAD_PROGRESS,
            GhostFlags::LOCK_UPLOAD_PROGRESS,
            LangKey::GhostDontSendTyping,
        ),
        (
            GhostFlags::SEND_OFFLINE_AFTER_ONLINE,
            GhostFlags::LOCK_OFFLINE_AFTER_ONLINE,
            LangKey::GhostGoOfflineAutomatically,
        ),
    ];

    let emit_master = Rc::clone(&actions.on_command);
    let mut card = glass_card(theme)
        .p(px(14.0))
        .gap(px(8.0))
        .child(switch_control(
            "cc-ghost-master",
            lookup(locale, LangKey::GhostModeToggle),
            Some(SharedString::from(
                "Shift-click any switch below to lock against master toggle",
            )),
            ToggleState::from(SwitchValue::from(master_on)),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let target = if master_on {
                    ToggleState::Disabled
                } else {
                    ToggleState::Enabled
                };
                emit_master(CoreCommand::SetGhostMode {
                    account: acct,
                    flags: flags.apply_master_toggle(target),
                });
            },
        ));

    for (ix, (flag, lock_bit, key)) in rows.into_iter().enumerate() {
        let emit = Rc::clone(&actions.on_command);
        let locked = if flags.contains(lock_bit) {
            SwitchLockHint::Locked
        } else {
            SwitchLockHint::Unlocked
        };
        card = card.child(switch_control(
            ("cc-ghost-row", ix),
            lookup(locale, key),
            None,
            ToggleState::from(SwitchValue::from(flags.contains(flag))),
            locked,
            theme,
            move |ev, _, _| {
                let mut next = flags;
                if ev.modifiers().shift {
                    next.toggle(lock_bit);
                } else {
                    next.toggle(flag);
                }
                emit(CoreCommand::SetGhostMode {
                    account: acct,
                    flags: next,
                });
            },
        ));
    }

    let policy_card = render_ghost_policy_card(settings, profile, locale, theme, actions);
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(card)
        .child(policy_card)
}

fn render_ghost_policy_card(
    settings: &LuxurySettings,
    profile: GhostProfile,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let emit_sound = Rc::clone(&actions.on_command);
    let next_settings_sound = settings.clone();
    let emit_read = Rc::clone(&actions.on_command);
    let next_settings_read = settings.clone();

    glass_card(theme)
        .p(px(14.0))
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.0))
                        .child(lookup(locale, LangKey::GhostSendWithoutSound)),
                )
                .child(action_pill(
                    "cc-ghost-sound-cycle",
                    match profile.send_without_sound {
                        GhostSendWithoutSound::Never => {
                            lookup(locale, LangKey::GhostSendWithoutSoundNever)
                        }
                        GhostSendWithoutSound::InGhostMode => {
                            lookup(locale, LangKey::GhostSendWithoutSoundInGhost)
                        }
                        _ => lookup(locale, LangKey::GhostSendWithoutSoundAlways),
                    },
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| {
                        let mut updated = next_settings_sound.clone();
                        let next_mode = match profile.send_without_sound {
                            GhostSendWithoutSound::Never => GhostSendWithoutSound::InGhostMode,
                            GhostSendWithoutSound::InGhostMode => GhostSendWithoutSound::Always,
                            _ => GhostSendWithoutSound::Never,
                        };
                        updated.ghost.global.send_without_sound = next_mode;
                        emit_sound(CoreCommand::UpdateSettings(updated));
                    },
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(px(13.0))
                        .child(lookup(locale, LangKey::GhostReadOnInteract)),
                )
                .child(action_pill(
                    "cc-ghost-read-cycle",
                    match profile.read_behavior {
                        GhostReadBehavior::KeepUnread => "Keep Unread",
                        GhostReadBehavior::MarkReadAfterAction => "Read On Action",
                        _ => "Schedule +12s",
                    },
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| {
                        let mut updated = next_settings_read.clone();
                        let next_mode = match profile.read_behavior {
                            GhostReadBehavior::KeepUnread => GhostReadBehavior::MarkReadAfterAction,
                            GhostReadBehavior::MarkReadAfterAction => {
                                GhostReadBehavior::UseScheduledMessages
                            }
                            _ => GhostReadBehavior::KeepUnread,
                        };
                        updated.ghost.global.read_behavior = next_mode;
                        emit_read(CoreCommand::UpdateSettings(updated));
                    },
                )),
        )
}

pub(super) fn render_anti_recall_tab(
    snapshot: &UiSnapshot,
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let toggles: [(SpyToggles, SharedString); 9] = [
        (
            SpyToggles::SAVE_DELETED_MESSAGES,
            lookup(locale, LangKey::SaveDeletedMessages).into(),
        ),
        (
            SpyToggles::SAVE_EDIT_HISTORY,
            lookup(locale, LangKey::SaveEditsHistory).into(),
        ),
        (
            SpyToggles::SEMI_TRANSPARENT_DELETED,
            lookup(locale, LangKey::TranslucentDeletedMessages).into(),
        ),
        (
            SpyToggles::TRACK_ONLINE_HISTORY,
            lookup(locale, LangKey::WatcherTrackOnline).into(),
        ),
        (
            SpyToggles::WATCH_MEDIA_ENABLED,
            lookup(locale, LangKey::WatcherWatchMedia).into(),
        ),
        (
            SpyToggles::STREAMER_MODE,
            lookup(locale, LangKey::StreamerModeToggle).into(),
        ),
        (
            SpyToggles::RECEIVE_ONLY_MODE,
            "Receive-Only Mode (Zero Outgoing)".into(),
        ),
        (
            SpyToggles::DISABLE_SECRET_CHATS,
            "Disable Secret Chats".into(),
        ),
        (
            SpyToggles::BYPASS_COPY_PROTECTION,
            "Bypass Copy Protection".into(),
        ),
    ];

    let mut card = glass_card(theme).p(px(14.0)).gap(px(8.0));
    for (ix, (flag, label)) in toggles.into_iter().enumerate() {
        let emit = Rc::clone(&actions.on_command);
        let next_settings = settings.clone();
        card = card.child(switch_control(
            ("cc-spy", ix),
            label,
            None,
            ToggleState::from(SwitchValue::from(settings.spy.contains(flag))),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                if flag == SpyToggles::STREAMER_MODE {
                    let target = if next_settings.spy.contains(flag) {
                        ToggleState::Disabled
                    } else {
                        ToggleState::Enabled
                    };
                    emit(CoreCommand::SetStreamerMode(target));
                } else {
                    let mut updated = next_settings.clone();
                    updated.spy.toggle(flag);
                    emit(CoreCommand::UpdateSettings(updated));
                }
            },
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(card)
        .child(render_anti_recall_marks_card(
            inputs, locale, theme, actions,
        ))
}

fn render_anti_recall_marks_card(
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let on_apply = Rc::clone(&actions.on_apply_marks);
    glass_card(theme)
        .p(px(14.0))
        .gap(px(10.0))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::DeletedMarkText)),
        )
        .child(inputs.deleted_mark.clone())
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(lookup(locale, LangKey::EditedMarkText)),
        )
        .child(inputs.edited_mark.clone())
        .child(action_pill(
            "cc-apply-marks-btn",
            lookup(locale, LangKey::ActionApply),
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| on_apply(window, cx),
        ))
}

pub(super) fn render_filters_tab(
    snapshot: &UiSnapshot,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let filters = &snapshot.control_center.filters;

    let toggles = [
        (GeneralToggles::FILTER_ZALGO, LangKey::FilterZalgo),
        (
            GeneralToggles::HIDE_FROM_BLOCKED,
            LangKey::FiltersHideFromBlocked,
        ),
        (
            GeneralToggles::DISABLE_ADS_AND_PROXY_SPONSORS,
            LangKey::DisableAds,
        ),
    ];

    let mut card = glass_card(theme).p(px(14.0)).gap(px(8.0));
    for (ix, (flag, key)) in toggles.into_iter().enumerate() {
        let emit = Rc::clone(&actions.on_command);
        let next_settings = settings.clone();
        card = card.child(switch_control(
            ("cc-filter-toggle", ix),
            lookup(locale, key),
            None,
            ToggleState::from(SwitchValue::from(settings.general.contains(flag))),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let mut updated = next_settings.clone();
                updated.general.toggle(flag);
                emit(CoreCommand::UpdateSettings(updated));
            },
        ));
    }

    let mut rules_card = glass_card(theme).p(px(14.0)).gap(px(6.0));
    if filters.is_empty() {
        rules_card = rules_card.child(
            div()
                .text_color(theme.text_muted)
                .text_size(px(12.5))
                .child(lookup(locale, LangKey::FiltersListEmpty)),
        );
    } else {
        for rule in filters.iter().take(12) {
            rules_card = rules_card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(8.0))
                    .rounded(px(theme.menu_radius))
                    .bg(theme.surface_elevated)
                    .child(
                        div()
                            .text_color(theme.text_primary)
                            .text_size(px(12.5))
                            .child(rule.pattern.clone()),
                    )
                    .child(pill_badge(
                        if rule.enabled { "Active" } else { "Muted" },
                        theme.accent_subtle,
                        theme.accent,
                    )),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(card)
        .child(rules_card)
}
