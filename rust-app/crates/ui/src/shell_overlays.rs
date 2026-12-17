//! Modal and HUD overlay builders for [`LuxuryGramShell`].

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, Context, IntoElement as _};
use luxurygram_domain::{CoreCommand, FullMsgId, TopicId, UiSnapshot};

use crate::LuxuryGramShell;
use crate::command_palette::{CommandPaletteActions, PaletteAction, render_command_palette};
use crate::control_center::{ControlCenterActions, ControlCenterInputs, render_control_center};
use crate::modals::{MainMenuActions, render_main_menu_drawer};
use crate::state::{ActiveOverlay, ControlCenterTab, InspectorVisibility};
use crate::telemetry_hud::render_telemetry_hud;
use crate::theme::LuxuryTheme;
use crate::timeline::{ForwardModalActions, render_forward_modal};
use crate::titlebar::next_streamer_command;

impl LuxuryGramShell {
    pub(super) fn render_active_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        match &self.state.overlay {
            ActiveOverlay::None => None,
            ActiveOverlay::CommandPalette => Some(self.build_palette_overlay(snap, theme, cx)),
            ActiveOverlay::ControlCenter(tab) => {
                Some(self.build_control_center_overlay(snap, *tab, theme, cx))
            }
            ActiveOverlay::TelemetryHud => Some(self.build_telemetry_overlay(snap, theme, cx)),
            ActiveOverlay::ForwardPicker(ids) => {
                Some(self.build_forward_overlay(snap, ids, theme, cx))
            }
            ActiveOverlay::MediaViewer(msg_id) => {
                Some(self.build_media_viewer_overlay(snap, *msg_id, theme, cx))
            }
            ActiveOverlay::MessageShot(msg_id) => {
                Some(self.build_message_shot_overlay(snap, *msg_id, theme, cx))
            }
            ActiveOverlay::MessageDetails(msg_id) => {
                Some(self.build_message_details_overlay(snap, *msg_id, theme, cx))
            }
            ActiveOverlay::ExpandedPlayer => {
                Some(self.build_expanded_player_overlay(snap, theme, cx))
            }
            ActiveOverlay::WatcherModal => Some(self.build_watcher_overlay(snap, theme, cx)),
            ActiveOverlay::FunStatModal(peer) => {
                Some(self.build_funstat_overlay(snap, *peer, theme, cx))
            }
            ActiveOverlay::DownloadsModal => Some(self.build_downloads_overlay(snap, theme, cx)),
            ActiveOverlay::HiddenVault => Some(self.build_hidden_vault_overlay(snap, theme, cx)),
            ActiveOverlay::QuickSettings => {
                Some(self.build_quick_settings_overlay(snap, theme, cx))
            }
            ActiveOverlay::LanguagePicker => {
                Some(self.build_language_picker_overlay(snap, theme, cx))
            }
            ActiveOverlay::ProxySettings => {
                Some(self.build_proxy_settings_overlay(snap, theme, cx))
            }
            ActiveOverlay::CountryPicker => Some(self.build_country_picker_overlay(theme, cx)),
            ActiveOverlay::ContextMenu(menu) => {
                Some(self.build_context_menu_overlay(snap, menu, theme, cx))
            }
        }
    }

    fn build_palette_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let query = self.palette_input.read(cx).text().to_owned();
        let w_close = cx.entity().downgrade();
        let w_exec = cx.entity().downgrade();
        let actions = CommandPaletteActions {
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
            on_execute: Rc::new(move |action, _, cx| {
                let _ = w_exec.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    match action {
                        PaletteAction::Command(cmd) => shell.bridge.dispatch(*cmd),
                        PaletteAction::OpenOverlay(ov) => shell.state.overlay = ov,
                        PaletteAction::ToggleGhost => {
                            let s = shell.bridge.snapshot();
                            shell.toggle_master_ghost(&s);
                        }
                        PaletteAction::JumpToChat { peer, topic } => {
                            shell
                                .bridge
                                .dispatch(CoreCommand::SelectChat { peer, topic });
                        }
                    }
                    cx.notify();
                });
            }),
        };
        render_command_palette(
            snap,
            &self.palette_input,
            &query,
            self.state.palette_cursor,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    fn build_control_center_overlay(
        &self,
        snap: &UiSnapshot,
        tab: ControlCenterTab,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_tab = cx.entity().downgrade();
        let w_back = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();
        let w_theme = cx.entity().downgrade();
        let w_marks = cx.entity().downgrade();
        let w_proxy = cx.entity().downgrade();
        let w_import = cx.entity().downgrade();
        let w_ov = cx.entity().downgrade();
        let inputs = ControlCenterInputs {
            theme_source: &self.theme_source_input,
            deleted_mark: &self.deleted_mark_input,
            edited_mark: &self.edited_mark_input,
            proxy_uri: &self.proxy_uri_input,
            settings_import: &self.settings_import_input,
            exported_backup_json: self.state.exported_settings_json.as_deref(),
            inline_notice: self.state.inline_notice.as_deref(),
        };
        let actions = ControlCenterActions {
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_select_tab: Rc::new(move |next_tab, _, cx| {
                let _ = w_tab.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::ControlCenter(next_tab);
                    cx.notify();
                });
            }),
            on_back_to_settings: Rc::new(move |_, cx| {
                let _ = w_back.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::QuickSettings;
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.overlay = ActiveOverlay::None;
                    cx.notify();
                });
            }),
            on_apply_tdesktop_theme: Rc::new(move |_, cx| {
                let _ = w_theme.update(cx, Self::apply_tdesktop_theme_from_input);
            }),
            on_apply_marks: Rc::new(move |_, cx| {
                let _ = w_marks.update(cx, Self::apply_custom_marks);
            }),
            on_apply_proxy_uri: Rc::new(move |_, cx| {
                let _ = w_proxy.update(cx, Self::apply_proxy_uri_from_input);
            }),
            on_import_settings: Rc::new(move |_, cx| {
                let _ = w_import.update(cx, Self::import_settings_from_input);
            }),
            on_open_overlay: Rc::new(move |ov, _, cx| {
                let _ = w_ov.update(cx, |shell, cx| {
                    if let ActiveOverlay::FunStatModal(peer) = &ov {
                        shell
                            .bridge
                            .dispatch(CoreCommand::FetchFunStat { peer: *peer });
                    }
                    shell.state.overlay = ov.clone();
                    cx.notify();
                });
            }),
        };
        render_control_center(snap, tab, &inputs, self.state.locale, theme, &actions)
            .into_any_element()
    }

    fn build_telemetry_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let w_close = cx.entity().downgrade();
        let close_cb: crate::callbacks::UiVoidCallback = Rc::new(move |_, cx| {
            let _ = w_close.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::None;
                cx.notify();
            });
        });
        render_telemetry_hud(
            snap,
            &self.state.render_telemetry,
            self.state.locale,
            theme,
            &close_cb,
        )
        .into_any_element()
    }

    fn build_forward_overlay(
        &self,
        snap: &UiSnapshot,
        ids: &[FullMsgId],
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let fwd_ids = ids.to_vec();
        let w_attr = cx.entity().downgrade();
        let w_send = cx.entity().downgrade();
        let w_close = cx.entity().downgrade();
        let on_select_attribution: crate::callbacks::UiValueCallback<
            luxurygram_domain::ForwardAttribution,
        > = Rc::new(move |attr, _, cx| {
            let _ = w_attr.update(cx, |shell, cx| {
                shell.state.composer.forward_attribution = attr;
                cx.notify();
            });
        });
        let on_confirm: crate::timeline::ConfirmForwardCallback =
            Rc::new(move |to_peer, attribution, _, cx| {
                let _ = w_send.update(cx, |shell, cx| {
                    shell.bridge.dispatch(CoreCommand::ForwardMessages {
                        ids: fwd_ids.clone(),
                        to_peer,
                        to_topic: TopicId::NONE,
                        attribution,
                    });
                    shell.state.overlay = ActiveOverlay::None;
                    shell.state.composer.selected_messages.clear();
                    cx.notify();
                });
            });
        let on_close: crate::callbacks::UiVoidCallback = Rc::new(move |_, cx| {
            let _ = w_close.update(cx, |shell, cx| {
                shell.state.overlay = ActiveOverlay::None;
                cx.notify();
            });
        });
        let actions = ForwardModalActions {
            on_select_attribution,
            on_confirm,
            on_close,
        };

        render_forward_modal(
            snap,
            ids,
            self.state.composer.forward_attribution,
            self.state.locale,
            theme,
            &actions,
        )
        .into_any_element()
    }

    pub(super) fn build_main_menu_overlay(
        &self,
        snap: &UiSnapshot,
        theme: &LuxuryTheme,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let b = Arc::clone(&self.bridge);
        let w_close = cx.entity().downgrade();
        let w_acct = cx.entity().downgrade();
        let w_ov = cx.entity().downgrade();
        let w_insp = cx.entity().downgrade();
        let w_ghost = cx.entity().downgrade();
        let w_stream = cx.entity().downgrade();
        let w_add = cx.entity().downgrade();

        let actions = MainMenuActions {
            on_close: Rc::new(move |_, cx| {
                let _ = w_close.update(cx, |shell, cx| {
                    shell.state.main_menu_open = luxurygram_domain::ToggleState::Disabled;
                    shell.state.main_menu_accounts_expanded =
                        luxurygram_domain::ToggleState::Disabled;
                    cx.notify();
                });
            }),
            on_toggle_accounts: Rc::new(move |_, cx| {
                let _ = w_acct.update(cx, |shell, cx| {
                    shell.state.main_menu_accounts_expanded =
                        if shell.state.main_menu_accounts_expanded.is_enabled() {
                            luxurygram_domain::ToggleState::Disabled
                        } else {
                            luxurygram_domain::ToggleState::Enabled
                        };
                    cx.notify();
                });
            }),
            on_command: Rc::new(move |cmd| b.dispatch(cmd)),
            on_open_overlay: Rc::new(move |ov, _, cx| {
                let _ = w_ov.update(cx, |shell, cx| {
                    shell.state.overlay = ov.clone();
                    cx.notify();
                });
            }),
            on_open_inspector: Rc::new(move |tab, _, cx| {
                let _ = w_insp.update(cx, |shell, cx| {
                    shell.state.inspector_visibility = InspectorVisibility::Expanded;
                    shell.state.inspector_tab = tab;
                    cx.notify();
                });
            }),
            on_toggle_ghost: Rc::new(move |_, cx| {
                let _ = w_ghost.update(cx, |shell, _| {
                    let s = shell.bridge.snapshot();
                    shell.toggle_master_ghost(&s);
                });
            }),
            on_toggle_streamer: Rc::new(move |_, cx| {
                let _ = w_stream.update(cx, |shell, _| {
                    let s = shell.bridge.snapshot();
                    shell.bridge.dispatch(next_streamer_command(&s));
                });
            }),
            on_add_account: Rc::new(move |_, cx| {
                let _ = w_add.update(cx, |shell, _| {
                    shell.bridge.dispatch(CoreCommand::StartQrLogin);
                });
            }),
        };

        render_main_menu_drawer(
            snap,
            self.state.main_menu_accounts_expanded,
            self.state.locale,
            theme,
            &actions,
        )
    }
}
