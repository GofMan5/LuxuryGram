//! Root GPUI shell workspace composition and view-action callback builders.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Context, Div, Focusable as _, ParentElement, Styled as _, div, prelude::FluentBuilder as _,
};
use luxurygram_domain::{AuthState, CoreCommand, UiSnapshot};

use crate::LuxuryGramShell;
use crate::components::text_input::LuxuryTextInput;
use crate::composer::{ComposerActions, next_sound_override, render_composer};
use crate::dialogs::{DialogsActions, render_dialogs_column};
use crate::inspector::{InspectorActions, render_inspector_drawer};
use crate::onboarding::{OnboardingActions, OnboardingInputs, render_onboarding_workspace};
use crate::rail::{RailActions, render_rail};
use crate::shell_files::open_attachment_picker;
use crate::state::{AccountDrawerState, ActiveOverlay, ComposerDrawer, InspectorVisibility};
use crate::theme::LuxuryTheme;
use crate::timeline::render_timeline_stage;
use crate::titlebar::{TitlebarActions, next_streamer_command};

impl LuxuryGramShell {
    pub(super) fn build_titlebar_actions(cx: &mut Context<'_, Self>) -> TitlebarActions {
        let weak_ov = cx.entity().downgrade();
        let weak_st = cx.entity().downgrade();
        let weak_gh = cx.entity().downgrade();
        TitlebarActions {
            on_open_overlay: Rc::new(move |overlay, window, cx| {
                let _ = weak_ov.update(cx, |shell, cx| {
                    shell.state.overlay = if shell.state.overlay == overlay {
                        ActiveOverlay::None
                    } else {
                        overlay.clone()
                    };
                    if shell.state.overlay == ActiveOverlay::CommandPalette {
                        let fh = shell.palette_input.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                    }
                    cx.notify();
                });
            }),
            on_toggle_streamer: Rc::new(move |_, cx| {
                let _ = weak_st.update(cx, |shell, _| {
                    let snap = shell.bridge.snapshot();
                    shell.bridge.dispatch(next_streamer_command(&snap));
                });
            }),
            on_toggle_ghost: Rc::new(move |_, cx| {
                let _ = weak_gh.update(cx, |shell, _| {
                    let snap = shell.bridge.snapshot();
                    shell.toggle_master_ghost(&snap);
                });
            }),
        }
    }

    pub(super) fn build_workspace_body(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if !matches!(snap.auth, AuthState::Authorized { .. }) {
            return self.build_onboarding_body(snap, theme, cx);
        }

        let rail = render_rail(
            snap,
            self.state.locale,
            self.state.main_menu_open,
            self.state.account_drawer,
            theme,
            &self.build_rail_actions(cx),
        );
        let dialogs_col = render_dialogs_column(
            snap,
            self.state.locale,
            self.state.dialog_column_width,
            &self.search_input,
            &self.dialog_scroll,
            theme,
            &self.build_dialogs_actions(cx),
        );
        let stage = render_timeline_stage(
            snap,
            &self.message_list,
            &self.state.composer,
            self.state.reveal_filtered,
            self.state.locale,
            theme,
            &self.build_timeline_actions(cx),
        );
        let composer_preview = self.composer_input.read(cx).text().to_owned();
        let composer_el = render_composer(
            snap,
            &self.state.composer,
            &self.composer_input,
            &composer_preview,
            self.state.locale,
            theme,
            &self.build_composer_actions(cx),
        );
        let inspector_el = render_inspector_drawer(
            snap,
            self.state.inspector_visibility,
            self.state.inspector_tab,
            self.state.inspected_message_id,
            self.state.locale,
            theme,
            &self.build_inspector_actions(cx),
        );

        let center_col = div()
            .flex()
            .flex_1()
            .flex_col()
            .h_full()
            .overflow_hidden()
            .child(stage)
            .when_some(composer_el, ParentElement::child);

        div()
            .flex()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .child(rail)
            .child(dialogs_col)
            .child(center_col)
            .when_some(inspector_el, ParentElement::child)
    }

    fn build_onboarding_body(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let weak_mode = cx.entity().downgrade();
        let weak_submit = cx.entity().downgrade();
        let weak_ov = cx.entity().downgrade();
        let weak_otp = cx.entity().downgrade();
        let weak_eye = cx.entity().downgrade();
        let bridge = Arc::clone(&self.bridge);
        let phone_code_text = self.phone_code_input.read(cx).text().to_owned();
        let phone_text = self.phone_input.read(cx).text().to_owned();
        let otp_text = self.otp_input.read(cx).text().to_owned();
        let pass_text = self.password_input.read(cx).text().to_owned();
        let inputs = OnboardingInputs {
            phone_code: &self.phone_code_input,
            phone: &self.phone_input,
            otp: &self.otp_input,
            password: &self.password_input,
            bot_token: &self.bot_token_input,
            phone_code_preview: &phone_code_text,
            phone_preview: &phone_text,
            otp_preview: &otp_text,
            password_preview: &pass_text,
            password_revealed: self.state.password_revealed,
            qr_cache: self.state.qr_cache.as_ref(),
            inline_notice: self.state.inline_notice.as_ref(),
        };
        let actions = OnboardingActions {
            on_command: Rc::new(move |cmd| bridge.dispatch(cmd)),
            on_switch_mode: Rc::new(move |mode, window, cx| {
                let _ = weak_mode.update(cx, |shell, cx| {
                    shell.state.onboarding_mode = mode;
                    shell.state.inline_notice = None;
                    match mode {
                        crate::state::OnboardingMode::PhoneNumber => {
                            let fh = shell.phone_input.read(cx).focus_handle(cx);
                            window.focus(&fh, cx);
                        }
                        crate::state::OnboardingMode::BotToken => {
                            let fh = shell.bot_token_input.read(cx).focus_handle(cx);
                            window.focus(&fh, cx);
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            }),
            on_submit_active_field: Rc::new(move |_, cx| {
                let _ = weak_submit.update(cx, Self::submit_active_auth_field);
            }),
            on_open_overlay: Rc::new(move |overlay, window, cx| {
                let _ = weak_ov.update(cx, |shell, cx| {
                    shell.open_wave8_overlay(&overlay, window, cx);
                });
            }),
            on_focus_otp: Rc::new(move |window, cx| {
                let _ = weak_otp.update(cx, |shell, cx| {
                    let fh = shell.otp_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                });
            }),
            on_toggle_password_mask: Rc::new(move |_, cx| {
                let _ = weak_eye.update(cx, |shell, cx| {
                    let next = if shell.state.password_revealed.is_enabled() {
                        luxurygram_domain::ToggleState::Disabled
                    } else {
                        luxurygram_domain::ToggleState::Enabled
                    };
                    shell.state.password_revealed = next;
                    let mode = if next.is_enabled() {
                        crate::components::text_input::InputMaskMode::Plain
                    } else {
                        crate::components::text_input::InputMaskMode::Password
                    };
                    shell
                        .password_input
                        .update(cx, |inp, cx| inp.set_mask_mode(mode, cx));
                    cx.notify();
                });
            }),
        };
        render_onboarding_workspace(
            snap,
            self.state.locale,
            self.state.onboarding_mode,
            &inputs,
            theme,
            &actions,
        )
    }

    fn build_rail_actions(&self, cx: &mut Context<'_, Self>) -> RailActions {
        let weak_menu = cx.entity().downgrade();
        let weak_acct = cx.entity().downgrade();
        let weak_ov = cx.entity().downgrade();
        let weak_gh = cx.entity().downgrade();
        let weak_add = cx.entity().downgrade();
        let bridge_rail = Arc::clone(&self.bridge);
        RailActions {
            on_toggle_main_menu: Rc::new(move |_, cx| {
                let _ = weak_menu.update(cx, |shell, cx| {
                    shell.state.main_menu_open = if shell.state.main_menu_open.is_enabled() {
                        luxurygram_domain::ToggleState::Disabled
                    } else {
                        luxurygram_domain::ToggleState::Enabled
                    };
                    cx.notify();
                });
            }),
            on_toggle_accounts: Rc::new(move |_, cx| {
                let _ = weak_acct.update(cx, |shell, cx| {
                    shell.state.account_drawer = match shell.state.account_drawer {
                        AccountDrawerState::Closed => AccountDrawerState::Open,
                        AccountDrawerState::Open => AccountDrawerState::Closed,
                    };
                    cx.notify();
                });
            }),
            on_open_overlay: Rc::new(move |overlay, _, cx| {
                let _ = weak_ov.update(cx, |shell, cx| {
                    shell.state.overlay = overlay.clone();
                    cx.notify();
                });
            }),
            on_toggle_ghost: Rc::new(move |_, cx| {
                let _ = weak_gh.update(cx, |shell, _| {
                    let snap = shell.bridge.snapshot();
                    shell.toggle_master_ghost(&snap);
                });
            }),
            on_add_account: Rc::new(move |_, cx| {
                let _ = weak_add.update(cx, |shell, _| {
                    shell.bridge.dispatch(CoreCommand::StartQrLogin);
                });
            }),
            on_command: Rc::new(move |cmd| bridge_rail.dispatch(cmd)),
        }
    }

    fn build_dialogs_actions(&self, cx: &mut Context<'_, Self>) -> DialogsActions {
        let weak_resize = cx.entity().downgrade();
        let weak_clear_search = cx.entity().downgrade();
        let weak_menu = cx.entity().downgrade();
        let weak_ov = cx.entity().downgrade();
        let bridge_dialogs = Arc::clone(&self.bridge);
        DialogsActions {
            on_command: Rc::new(move |cmd| bridge_dialogs.dispatch(cmd)),
            on_start_resize: Rc::new(move |ev, _, cx| {
                let _ = weak_resize.update(cx, |shell, _| {
                    shell.resize_drag_anchor =
                        Some((f32::from(ev.position.x), shell.state.dialog_column_width));
                });
            }),
            on_clear_search: Rc::new(move |_, cx| {
                let _ = weak_clear_search.update(cx, |shell, cx| {
                    shell.search_input.update(cx, LuxuryTextInput::clear);
                    shell.bridge.dispatch(CoreCommand::Search {
                        query: String::new(),
                        scope_peer: None,
                    });
                });
            }),
            on_open_context_menu: Rc::new(move |menu, _, cx| {
                let _ = weak_menu.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::ContextMenu(menu.clone());
                    cx.notify();
                });
            }),
            on_open_overlay: Rc::new(move |overlay, _, cx| {
                let _ = weak_ov.update(cx, |shell, cx| {
                    shell.state.overlay = overlay.clone();
                    cx.notify();
                });
            }),
        }
    }

    pub(super) fn build_composer_actions(&self, cx: &mut Context<'_, Self>) -> ComposerActions {
        let w_send = cx.entity().downgrade();
        let w_clr = cx.entity().downgrade();
        let w_audio = cx.entity().downgrade();
        let w_drw = cx.entity().downgrade();
        let w_att = cx.entity().downgrade();
        let w_rem = cx.entity().downgrade();
        let w_ins = cx.entity().downgrade();
        let b = Arc::clone(&self.bridge);

        ComposerActions {
            on_send: Rc::new(move |_, _, window, cx| {
                let _ = w_send.update(cx, |shell, cx| {
                    let txt = shell.composer_input.read(cx).text().to_owned();
                    shell.submit_composer_text(txt, window, cx);
                });
            }),
            on_clear_context: Rc::new(move |_, cx| {
                let _ = w_clr.update(cx, |shell, cx| {
                    shell.state.composer.reply_to = None;
                    shell.state.composer.editing = None;
                    cx.notify();
                });
            }),
            on_cycle_sound: Rc::new(move |_, cx| {
                let _ = w_audio.update(cx, |shell, cx| {
                    shell.state.composer.sound_override =
                        next_sound_override(shell.state.composer.sound_override);
                    cx.notify();
                });
            }),
            on_toggle_drawer: Rc::new(move |drawer, _, cx| {
                let _ = w_drw.update(cx, |shell, cx| {
                    shell.state.composer.drawer = if shell.state.composer.drawer == drawer {
                        ComposerDrawer::Closed
                    } else {
                        drawer
                    };
                    cx.notify();
                });
            }),
            on_attach_files: Rc::new(move |_, cx| open_attachment_picker(w_att.clone(), cx)),
            on_remove_attachment: Rc::new(move |id, _, cx| {
                let _ = w_rem.update(cx, |shell, cx| {
                    shell
                        .state
                        .composer
                        .attachments
                        .retain(|a| a.client_id != id);
                    cx.notify();
                });
            }),
            on_insert_snippet: Rc::new(move |snippet, window, cx| {
                let _ = w_ins.update(cx, |shell, cx| {
                    shell.composer_input.update(cx, |input, cx| {
                        input.insert_at_cursor(snippet, window, cx);
                    });
                });
            }),
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
        }
    }

    fn build_inspector_actions(&self, cx: &mut Context<'_, Self>) -> InspectorActions {
        let w_tab = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();
        let w_ov = cx.entity().downgrade();
        let b = Arc::clone(&self.bridge);
        InspectorActions {
            on_select_tab: Rc::new(move |tab, _, cx| {
                let _ = w_tab.update(cx, |shell, cx| {
                    shell.state.inspector_tab = tab;
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.inspector_visibility = InspectorVisibility::Collapsed;
                    cx.notify();
                });
            }),
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_open_overlay: Rc::new(move |overlay, _, cx| {
                let _ = w_ov.update(cx, |shell, cx| {
                    if let ActiveOverlay::FunStatModal(peer) = &overlay {
                        shell
                            .bridge
                            .dispatch(CoreCommand::FetchFunStat { peer: *peer });
                    }
                    shell.state.overlay = overlay.clone();
                    cx.notify();
                });
            }),
        }
    }
}
