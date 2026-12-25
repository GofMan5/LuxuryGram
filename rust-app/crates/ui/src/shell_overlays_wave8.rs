//! Wave 8 overlay builder helpers for [`LuxuryGramShell`]: Quick Settings,
//! Language Picker, Proxy Settings, and Country Dial-Code Picker.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, Context, Focusable as _, IntoElement as _};
use luxurygram_domain::{CoreCommand, UiSnapshot};

use crate::LuxuryGramShell;
use crate::callbacks::{UiValueCallback, UiVoidCallback};
use crate::components::text_input::LuxuryTextInput;
use crate::modals::{
    QuickPopupActions, QuickSettingsActions, render_country_picker_modal,
    render_language_picker_modal, render_proxy_settings_modal, render_quick_settings_modal,
};
use crate::state::ActiveOverlay;
use crate::theme::LuxuryTheme;

impl LuxuryGramShell {
    /// Updates the local accent swatch preview and persists `accent_override_rgb` via core settings.
    pub(crate) fn select_accent_override(
        &mut self,
        rgb_opt: Option<u32>,
        cx: &mut Context<'_, Self>,
    ) {
        let clamped = rgb_opt.map(|rgb| rgb & 0x00FF_FFFF);
        self.state.accent_override_rgb = clamped;
        let snap = self.bridge.snapshot();
        let mut settings = snap.control_center.settings.clone();
        settings.accent_override_rgb = clamped;
        self.bridge.dispatch(CoreCommand::UpdateSettings(settings));
        cx.notify();
    }

    /// Builds [`QuickSettingsActions`] callbacks for the Quick Settings modal.
    pub(crate) fn build_quick_settings_actions(
        &self,
        cx: &mut Context<'_, Self>,
    ) -> QuickSettingsActions {
        let b = Arc::clone(&self.bridge);
        let w_sec = cx.entity().downgrade();
        let w_ov = cx.entity().downgrade();
        let w_acc = cx.entity().downgrade();
        let w_upd = cx.entity().downgrade();
        let w_drag = cx.entity().downgrade();
        let w_commit = cx.entity().downgrade();
        let w_cls = cx.entity().downgrade();
        let locale = self.state.locale;
        let snap = self.bridge.snapshot();
        let active_scale = self.state.effective_scale(&snap);
        QuickSettingsActions {
            active_section: self.state.quick_settings_section,
            active_scale_percent: active_scale,
            on_select_section: Rc::new(move |section, _, cx| {
                let _ = w_sec.update(cx, |shell, cx| {
                    shell.state.quick_settings_section = section;
                    cx.notify();
                });
            }),
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_start_scale_drag: Rc::new(move |scale, track, window, cx| {
                let _ = w_drag.update(cx, |shell, cx| {
                    shell.scale_drag_track = Some(track);
                    shell.apply_scale_immediately(scale, window, cx);
                });
            }),
            on_commit_scale: Rc::new(move |scale, window, cx| {
                let _ = w_commit.update(cx, |shell, cx| {
                    shell.commit_scale_change(scale, window, cx);
                });
            }),
            on_open_overlay: Rc::new(move |ov, window, cx| {
                let _ = w_ov.update(cx, |shell, cx| {
                    shell.open_wave8_overlay(&ov, window, cx);
                });
            }),
            on_select_accent: Rc::new(move |rgb_opt, _, cx| {
                let _ = w_acc.update(cx, |shell, cx| {
                    shell.select_accent_override(rgb_opt, cx);
                });
            }),
            on_check_updates: Rc::new(move |_, cx| {
                let _ = w_upd.update(cx, |shell, cx| {
                    let msg = match locale {
                        luxurygram_l10n::Locale::Ru => format!(
                            "Установлена актуальная версия LuxuryGram v{} x64",
                            luxurygram_domain::LUXURY_PRODUCT_VERSION
                        ),
                        _ => format!(
                            "LuxuryGram v{} x64 is up to date",
                            luxurygram_domain::LUXURY_PRODUCT_VERSION
                        ),
                    };
                    shell
                        .state
                        .push_toast(msg, crate::state::ToastSeverity::Info);
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_cls.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        }
    }

    pub(super) fn build_quick_settings_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let actions = self.build_quick_settings_actions(cx);
        render_quick_settings_modal(
            snap,
            self.state.accent_override_rgb,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_language_picker_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let query = self.language_search_input.read(cx).text().to_owned();
        let actions = self.build_quick_popup_actions(cx);
        render_language_picker_modal(
            snap,
            self.state.locale,
            self.state.pending_locale,
            &self.language_search_input,
            &query,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_proxy_settings_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let actions = self.build_quick_popup_actions(cx);
        render_proxy_settings_modal(
            snap,
            &self.proxy_uri_input,
            self.state.ipv6_enabled,
            self.state.inline_notice.as_ref(),
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_country_picker_overlay(
        &self,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let query = self.country_search_input.read(cx).text().to_owned();
        let w_pick = cx.entity().downgrade();
        let w_cls = cx.entity().downgrade();
        let on_select_code: UiValueCallback<&'static str> =
            Rc::new(move |dial_code, window, cx| {
                let _ = w_pick.update(cx, |shell, cx| {
                    shell
                        .phone_code_input
                        .update(cx, |inp, cx| inp.set_text(dial_code, cx));
                    let existing = shell.phone_input.read(cx).text().trim().to_owned();
                    if existing.starts_with('+') {
                        let stripped = existing
                            .split_once(' ')
                            .map_or("", |(_, rest)| rest.trim_start());
                        shell
                            .phone_input
                            .update(cx, |inp, cx| inp.set_text(stripped, cx));
                    }
                    shell
                        .country_search_input
                        .update(cx, LuxuryTextInput::clear);
                    shell.state.inline_notice = None;
                    shell.state.overlay = ActiveOverlay::None;
                    let fh = shell.phone_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                });
            });
        let on_close: UiVoidCallback = Rc::new(move |_, cx| {
            let _ = w_cls.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::None;
                cx.notify();
            });
        });
        render_country_picker_modal(
            &self.country_search_input,
            &query,
            self.state.locale,
            theme,
            &on_select_code,
            &on_close,
        )
        .into_any_element()
    }

    fn build_quick_popup_actions(&self, cx: &mut Context<'_, Self>) -> QuickPopupActions {
        let b = Arc::clone(&self.bridge);
        let w_ov = cx.entity().downgrade();
        let w_lang = cx.entity().downgrade();
        let w_uri = cx.entity().downgrade();
        let w_ipv6 = cx.entity().downgrade();
        let w_cls = cx.entity().downgrade();
        QuickPopupActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_open_overlay: Rc::new(move |ov, window, cx| {
                let _ = w_ov.update(cx, |shell, cx| {
                    shell.open_wave8_overlay(&ov, window, cx);
                });
            }),
            on_stage_locale: Rc::new(move |loc, _, cx| {
                let _ = w_lang.update(cx, |shell, cx| {
                    shell.state.pending_locale = Some(loc);
                    cx.notify();
                });
            }),
            on_apply_proxy_uri: Rc::new(move |_, cx| {
                let _ = w_uri.update(cx, Self::apply_proxy_uri_from_input);
            }),
            on_toggle_ipv6: Rc::new(move |_, cx| {
                let _ = w_ipv6.update(cx, |shell, cx| {
                    shell.state.ipv6_enabled = if shell.state.ipv6_enabled.is_enabled() {
                        luxurygram_domain::ToggleState::Disabled
                    } else {
                        luxurygram_domain::ToggleState::Enabled
                    };
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_cls.update(cx, |shell, cx| {
                    shell.state.pending_locale = None;
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
        }
    }

    pub(crate) fn prepare_media_viewer_open(&mut self, id: luxurygram_domain::FullMsgId) {
        if self.state.media_viewer.msg_id != Some(id) {
            self.state.media_viewer.msg_id = Some(id);
            self.state.media_viewer.payload = None;
            self.state.media_viewer.mime_type = None;
        }
        self.state.media_viewer.unavailable = false;
    }

    pub(crate) fn open_wave8_overlay(
        &mut self,
        ov: &ActiveOverlay,
        window: &mut gpui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let ActiveOverlay::MediaViewer(id) = ov {
            self.prepare_media_viewer_open(*id);
        }
        self.state.overlay = ov.clone();
        match ov {
            ActiveOverlay::LanguagePicker => {
                self.state.pending_locale = Some(self.state.locale);
                let fh = self.language_search_input.read(cx).focus_handle(cx);
                window.focus(&fh, cx);
            }
            ActiveOverlay::CountryPicker => {
                let fh = self.country_search_input.read(cx).focus_handle(cx);
                window.focus(&fh, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}
