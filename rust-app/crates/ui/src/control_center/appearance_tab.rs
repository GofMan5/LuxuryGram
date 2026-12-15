//! Control Center Appearance tab: 4 themes, 12 real app icons, UI density & rounding
//! controls, Issue `#4` Rare Unicode preview, and custom `.tdesktop-theme` overrides.

use std::rc::Rc;

use gpui::{
    Div, FontWeight, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::{
    AppIconKind, GeneralToggles, LuxurySettings, ShowPeerIdMode, ThemePreset, ToggleState,
};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use super::{ControlCenterActions, ControlCenterInputs, SwitchValue};
use crate::callbacks::CommandCallback;
use crate::command_palette::theme_name;
use crate::components::widgets::{
    ButtonVariant, SwitchLockHint, action_pill, glass_card, switch_control,
};
use crate::fonts::{ISSUE_4_UNICODE_SAMPLES, luxury_ui_font};
use crate::icons::app_icon_emblem;
use crate::theme::LuxuryTheme;

pub(super) fn render_appearance_tab(
    snapshot: &UiSnapshot,
    inputs: &ControlCenterInputs<'_>,
    locale: Locale,
    theme: &LuxuryTheme,
    actions: &ControlCenterActions,
) -> Div {
    let settings = &snapshot.control_center.settings;
    let emit_locale = Rc::clone(&actions.on_command);
    let locale_settings = settings.clone();
    let next_locale_code = if locale == Locale::En { "ru" } else { "en" };
    let emit_peer = Rc::clone(&actions.on_command);
    let peer_settings = settings.clone();
    let on_apply_theme = Rc::clone(&actions.on_apply_tdesktop_theme);

    let main_card = glass_card(theme)
        .p(px(14.0))
        .gap(px(12.0))
        .child(render_theme_preset_row(
            settings,
            theme,
            &actions.on_command,
        ))
        .child(render_app_icon_row(settings, theme, &actions.on_command))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(action_pill(
                    "cc-toggle-locale",
                    format!("Language: {} -> {next_locale_code}", locale.native_name()),
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| {
                        let mut updated = locale_settings.clone();
                        updated.locale_code = compact_str::CompactString::from(next_locale_code);
                        emit_locale(CoreCommand::UpdateSettings(updated));
                    },
                ))
                .child(action_pill(
                    "cc-toggle-peer-id",
                    match settings.show_peer_id {
                        ShowPeerIdMode::Hidden => "Peer ID: Hidden",
                        ShowPeerIdMode::TelegramApi => "Peer ID: Telegram API",
                        _ => "Peer ID: Bot API (-100)",
                    },
                    ButtonVariant::Secondary,
                    theme,
                    move |_, _, _| {
                        let mut updated = peer_settings.clone();
                        updated.show_peer_id = match updated.show_peer_id {
                            ShowPeerIdMode::Hidden => ShowPeerIdMode::TelegramApi,
                            ShowPeerIdMode::TelegramApi => ShowPeerIdMode::BotApi,
                            _ => ShowPeerIdMode::Hidden,
                        };
                        emit_peer(CoreCommand::UpdateSettings(updated));
                    },
                )),
        )
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child("Custom `.tdesktop-theme` overrides (`windowBg: #AARRGGBB;`):"),
        )
        .child(inputs.theme_source.clone())
        .when_some(inputs.inline_notice, |el, notice| {
            el.child(
                div()
                    .text_color(theme.gold_badge)
                    .text_size(px(12.0))
                    .child(notice.to_owned()),
            )
        })
        .child(action_pill(
            "cc-apply-tdesktop-theme",
            lookup(locale, LangKey::ActionApply),
            ButtonVariant::Primary,
            theme,
            move |_, window, cx| on_apply_theme(window, cx),
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(main_card)
        .child(render_appearance_switches(
            settings,
            theme,
            &actions.on_command,
        ))
        .child(render_geometry_and_unicode_card(
            settings,
            theme,
            &actions.on_command,
        ))
}

fn render_theme_preset_row(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let presets = [
        ThemePreset::ObsidianGold,
        ThemePreset::ClassicDark,
        ThemePreset::TintedBlue,
        ThemePreset::Daylight,
    ];
    let mut row = div().flex().items_center().gap(px(8.0)).flex_wrap();
    for (ix, preset) in presets.into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        row = row.child(action_pill(
            ("cc-theme", ix),
            theme_name(preset),
            if settings.theme_preset == preset {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            theme,
            move |_, _, _| emit(CoreCommand::SetThemePreset(preset)),
        ));
    }
    row
}

fn render_app_icon_row(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let icons = [
        (AppIconKind::Default, "Default"),
        (AppIconKind::Alt, "Alt"),
        (AppIconKind::Discord, "Discord"),
        (AppIconKind::Spotify, "Spotify"),
        (AppIconKind::Extera, "Extera"),
        (AppIconKind::Nothing, "Nothing"),
        (AppIconKind::Bard, "Bard"),
        (AppIconKind::YaPlus, "YaPlus"),
        (AppIconKind::Win95, "Win95"),
        (AppIconKind::Chibi, "Chibi"),
        (AppIconKind::Chibi2, "Chibi2"),
        (AppIconKind::Extera2, "Extera2"),
    ];
    let mut row = div().flex().items_center().gap(px(6.0)).flex_wrap();
    for (ix, (kind, name)) in icons.into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        let active = settings.app_icon == kind;
        let bg = if active {
            theme.accent_subtle
        } else {
            theme.surface_card
        };
        let hover_bg = theme.surface_elevated;
        row = row.child(
            div()
                .id(("cc-icon", ix))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(theme.menu_radius))
                .bg(bg)
                .border_1()
                .border_color(if active {
                    theme.accent
                } else {
                    theme.border_subtle
                })
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, _| emit(CoreCommand::SetAppIcon(kind)))
                .child(app_icon_emblem(kind, 20.0, theme))
                .child(
                    div()
                        .text_color(if active {
                            theme.accent
                        } else {
                            theme.text_secondary
                        })
                        .text_size(px(11.5))
                        .child(name),
                ),
        );
    }
    row
}

fn render_appearance_switches(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let flags = [
        (
            GeneralToggles::FIT_ALL_FOLDER_TABS,
            "Fit All Folder Tabs (Issue #2)",
        ),
        (
            GeneralToggles::COMPACT_SELECTION_TOOLBAR,
            "Compact Selection Toolbar (Issue #6)",
        ),
        (
            GeneralToggles::DISABLE_CHAT_SELECTION_LIMIT,
            "Remove 100-Message Selection Limit",
        ),
        (
            GeneralToggles::DISABLE_CUSTOM_BACKGROUNDS,
            "Disable Chat Wallpapers",
        ),
        (
            GeneralToggles::ADAPTIVE_COVER_COLOR,
            "Adaptive Player Cover Accent",
        ),
        (
            GeneralToggles::QUICK_ADMIN_SHORTCUTS,
            "Quick Admin Shortcuts in Header",
        ),
        (
            GeneralToggles::REPLACE_BOTTOM_INFO_WITH_ICONS,
            "Replace Bottom Marks with Icons",
        ),
        (GeneralToggles::LOCAL_PREMIUM, "Local Client Premium"),
    ];
    let mut card = glass_card(theme).p(px(14.0)).gap(px(6.0));
    for (ix, (flag, label)) in flags.into_iter().enumerate() {
        let emit = Rc::clone(on_command);
        let next = settings.clone();
        card = card.child(switch_control(
            ("cc-app-toggle", ix),
            label,
            None,
            ToggleState::from(SwitchValue::from(settings.general.contains(flag))),
            SwitchLockHint::Unlocked,
            theme,
            move |_, _, _| {
                let mut updated = next.clone();
                updated.general.toggle(flag);
                emit(CoreCommand::UpdateSettings(updated));
            },
        ));
    }
    card
}

fn render_geometry_and_unicode_card(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let samples = ISSUE_4_UNICODE_SAMPLES
        .iter()
        .map(|(glyph, name)| format!("{glyph} ({name})"))
        .collect::<Vec<_>>()
        .join("  ·  ");

    glass_card(theme)
        .p(px(14.0))
        .gap(px(10.0))
        .child(render_radius_controls(settings, theme, on_command))
        .child(render_unicode_preview_card(&samples, theme))
}

fn render_radius_controls(
    settings: &LuxurySettings,
    theme: &LuxuryTheme,
    on_command: &CommandCallback,
) -> Div {
    let emit_av_dec = Rc::clone(on_command);
    let emit_av_inc = Rc::clone(on_command);
    let emit_bub_dec = Rc::clone(on_command);
    let emit_bub_inc = Rc::clone(on_command);
    let s_av_dec = settings.clone();
    let s_av_inc = settings.clone();
    let s_bub_dec = settings.clone();
    let s_bub_inc = settings.clone();

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .flex_wrap()
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(format!("Avatar Radius: {}px", settings.avatar_corners)),
        )
        .child(action_pill(
            "cc-av-dec",
            "-",
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| {
                let mut u = s_av_dec.clone();
                u.avatar_corners = u.avatar_corners.saturating_sub(2);
                emit_av_dec(CoreCommand::UpdateSettings(u));
            },
        ))
        .child(action_pill(
            "cc-av-inc",
            "+",
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| {
                let mut u = s_av_inc.clone();
                u.avatar_corners = (u.avatar_corners + 2).min(23);
                emit_av_inc(CoreCommand::UpdateSettings(u));
            },
        ))
        .child(
            div()
                .text_color(theme.text_secondary)
                .text_size(px(12.0))
                .child(format!(
                    "Bubble Radius: {}px",
                    settings.message_bubble_radius
                )),
        )
        .child(action_pill(
            "cc-bub-dec",
            "-",
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| {
                let mut u = s_bub_dec.clone();
                u.message_bubble_radius = u.message_bubble_radius.saturating_sub(2);
                emit_bub_dec(CoreCommand::UpdateSettings(u));
            },
        ))
        .child(action_pill(
            "cc-bub-inc",
            "+",
            ButtonVariant::Secondary,
            theme,
            move |_, _, _| {
                let mut u = s_bub_inc.clone();
                u.message_bubble_radius = (u.message_bubble_radius + 2).min(16);
                emit_bub_inc(CoreCommand::UpdateSettings(u));
            },
        ))
}

fn render_unicode_preview_card(samples: &str, theme: &LuxuryTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(theme.rail_bg)
        .child(
            div()
                .text_color(theme.gold_badge)
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Issue #4 Rare Unicode Fallback Preview"),
        )
        .child(
            div()
                .font(luxury_ui_font())
                .text_color(theme.text_primary)
                .text_size(px(14.0))
                .child(SharedString::from(samples.to_owned())),
        )
}
