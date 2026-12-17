//! Input submission, custom theme/mark persistence, and global shortcut handlers for [`LuxuryGramShell`].

use compact_str::CompactString;
use gpui::{BorrowAppContext as _, Context, Focusable as _, KeyDownEvent, Window};
use luxurygram_domain::settings::ProxyConfig;
use luxurygram_domain::{AuthState, CoreCommand};

use crate::LuxuryGramShell;
use crate::components::text_input::LuxuryTextInput;
use crate::composer::build_composer_submit_command;
use crate::state::{ActiveOverlay, InspectorVisibility, OnboardingMode, ToastSeverity};
use crate::theme::LuxuryTheme;

impl LuxuryGramShell {
    pub(super) fn submit_composer_text(
        &mut self,
        text: String,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let snap = self.bridge.snapshot();
        let Some(peer) = snap.active_chat else {
            return;
        };
        let topic = snap.active_topic;
        let sound = self.state.composer.sound_override;
        let has_files = !self.state.composer.attachments.is_empty();

        if has_files && self.state.composer.editing.is_none() {
            let mut caption_left = (!text.trim().is_empty()).then_some(text.clone());
            let mut dispatched_file = false;
            for item in &self.state.composer.attachments {
                if let Some(path) = &item.file_path {
                    dispatched_file = true;
                    self.bridge.dispatch(CoreCommand::SendMediaMessage {
                        peer,
                        topic,
                        path: path.to_string_lossy().into_owned(),
                        caption: caption_left.take(),
                        sound,
                    });
                }
            }
            if dispatched_file {
                self.composer_input.update(cx, LuxuryTextInput::clear);
                self.state.composer.reply_to = None;
                self.state.composer.attachments.clear();
                cx.notify();
                return;
            }
        }

        if let Some(cmd) = build_composer_submit_command(peer, topic, text, &self.state.composer) {
            self.bridge.dispatch(cmd);
            self.composer_input.update(cx, LuxuryTextInput::clear);
            self.state.composer.reply_to = None;
            self.state.composer.editing = None;
            self.state.composer.attachments.clear();
            cx.notify();
        }
    }

    pub(super) fn submit_active_auth_field(&mut self, cx: &mut Context<'_, Self>) {
        let snap = self.bridge.snapshot();
        let locale = self.state.locale;
        match &snap.auth {
            AuthState::LoggedOut | AuthState::QrTokenPending { .. } | AuthState::AwaitingPhone => {
                if self.state.onboarding_mode == OnboardingMode::BotToken {
                    let token = self.bot_token_input.read(cx).text().trim().to_owned();
                    if token.is_empty() {
                        let err = match locale {
                            luxurygram_l10n::Locale::Ru => "Введите токен бота от @BotFather",
                            _ => "Enter a @BotFather bot token",
                        };
                        self.state.inline_notice = Some(err.into());
                    } else {
                        self.state.inline_notice = None;
                        self.bridge.dispatch(CoreCommand::SubmitBotToken {
                            token: CompactString::from(token),
                        });
                    }
                } else {
                    let code = self.phone_code_input.read(cx).text().trim().to_owned();
                    let local = self.phone_input.read(cx).text().trim().to_owned();
                    let phone = crate::onboarding::combine_full_phone(&code, &local);
                    let has_local_digits = local.chars().any(|ch| ch.is_ascii_digit());
                    if phone.is_empty() || (!has_local_digits && !local.starts_with('+')) {
                        let err = match locale {
                            luxurygram_l10n::Locale::Ru => "Введите корректный номер телефона",
                            _ => "Enter a valid phone number",
                        };
                        self.state.inline_notice = Some(err.into());
                    } else {
                        self.state.inline_notice = None;
                        self.bridge.dispatch(CoreCommand::SubmitPhone {
                            phone: CompactString::from(phone),
                        });
                    }
                }
            }
            AuthState::AwaitingCode { .. } => {
                let code = self.otp_input.read(cx).text().trim().to_owned();
                if !code.is_empty() {
                    self.state.inline_notice = None;
                    self.bridge.dispatch(CoreCommand::SubmitAuthCode {
                        code: compact_str::CompactString::from(code),
                    });
                }
            }
            AuthState::AwaitingPassword { .. } | AuthState::Locked => {
                let password = self.password_input.read(cx).text().to_owned();
                if !password.is_empty() {
                    self.state.inline_notice = None;
                    self.bridge.dispatch(CoreCommand::SubmitPassword {
                        password: compact_str::CompactString::from(password),
                    });
                    self.password_input.update(cx, LuxuryTextInput::clear);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn apply_tdesktop_theme_from_input(&mut self, cx: &mut Context<'_, Self>) {
        let source = self.theme_source_input.read(cx).text().to_owned();
        let res =
            cx.update_global::<LuxuryTheme, _>(|theme, _| theme.apply_tdesktop_theme(&source));
        match res {
            Ok(count) => {
                self.state.inline_notice = Some(compact_str::CompactString::from(format!(
                    "Applied {count} theme overrides"
                )));
                self.state.push_toast(
                    format!("Applied {count} custom theme overrides"),
                    ToastSeverity::Info,
                );
            }
            Err(err) => {
                self.state.inline_notice = Some(compact_str::CompactString::from(err.to_string()));
                self.state.push_toast(err.to_string(), ToastSeverity::Error);
            }
        }
        cx.notify();
    }

    pub(super) fn apply_custom_marks(&mut self, cx: &mut Context<'_, Self>) {
        let snap = self.bridge.snapshot();
        let mut settings = snap.control_center.settings.clone();
        let del = self.deleted_mark_input.read(cx).text().trim().to_owned();
        let ed = self.edited_mark_input.read(cx).text().trim().to_owned();
        if !del.is_empty() {
            settings.deleted_mark = compact_str::CompactString::from(del);
        }
        if !ed.is_empty() {
            settings.edited_mark = compact_str::CompactString::from(ed);
        }
        self.bridge.dispatch(CoreCommand::UpdateSettings(settings));
        self.state
            .push_toast("Updated Anti-Recall badges", ToastSeverity::Info);
        cx.notify();
    }

    pub(super) fn apply_proxy_uri_from_input(&mut self, cx: &mut Context<'_, Self>) {
        let raw = self.proxy_uri_input.read(cx).text().trim().to_owned();
        let parsed = parse_proxy_uri(&raw);
        match parsed {
            Ok(proxy) => {
                if let Err(err) = proxy.validate() {
                    let msg = err.to_string();
                    self.state.inline_notice = Some(CompactString::from(msg.as_str()));
                    self.state.push_toast(msg, ToastSeverity::Error);
                } else {
                    self.state.inline_notice = None;
                    self.bridge.dispatch(CoreCommand::SetProxy(proxy));
                    self.state
                        .push_toast("Applied proxy configuration", ToastSeverity::Info);
                }
            }
            Err(msg) => {
                self.state.inline_notice = Some(CompactString::from(msg));
                self.state.push_toast(msg, ToastSeverity::Error);
            }
        }
        cx.notify();
    }

    pub(super) fn import_settings_from_input(&mut self, cx: &mut Context<'_, Self>) {
        let raw_json = self.settings_import_input.read(cx).text().trim().to_owned();
        if raw_json.is_empty() {
            self.state
                .push_toast("Paste exported settings JSON first", ToastSeverity::Error);
            return;
        }
        self.bridge.dispatch(CoreCommand::ImportSettingsBackup {
            path: None,
            raw_json: Some(raw_json),
        });
        cx.notify();
    }

    pub(super) fn handle_global_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let ctrl_like = mods.control || mods.platform;
        let key = event.keystroke.key.as_str();

        if ctrl_like && key.eq_ignore_ascii_case("k") {
            let next = if self.state.overlay == ActiveOverlay::CommandPalette {
                ActiveOverlay::None
            } else {
                ActiveOverlay::CommandPalette
            };
            self.state.overlay = next.clone();
            if next == ActiveOverlay::CommandPalette {
                let focus = self.palette_input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            cx.notify();
            return;
        }
        if ctrl_like && mods.shift && key.eq_ignore_ascii_case("p") {
            self.state.overlay = if self.state.overlay == ActiveOverlay::TelemetryHud {
                ActiveOverlay::None
            } else {
                ActiveOverlay::TelemetryHud
            };
            cx.notify();
            return;
        }
        if ctrl_like && key == "," {
            self.state.overlay = if self.state.overlay == ActiveOverlay::QuickSettings {
                ActiveOverlay::None
            } else {
                ActiveOverlay::QuickSettings
            };
            cx.notify();
            return;
        }
        if ctrl_like && key.eq_ignore_ascii_case("g") {
            let snap = self.bridge.snapshot();
            self.toggle_master_ghost(&snap);
            return;
        }
        if ctrl_like && key.eq_ignore_ascii_case("i") {
            self.state.inspector_visibility = match self.state.inspector_visibility {
                InspectorVisibility::Expanded => InspectorVisibility::Collapsed,
                InspectorVisibility::Collapsed => InspectorVisibility::Expanded,
            };
            cx.notify();
            return;
        }
        if ctrl_like && key.eq_ignore_ascii_case("h") {
            self.state.overlay = if self.state.overlay == ActiveOverlay::HiddenVault {
                ActiveOverlay::None
            } else {
                ActiveOverlay::HiddenVault
            };
            cx.notify();
            return;
        }
        if key == "space"
            && !ctrl_like
            && !mods.alt
            && !self.any_text_input_focused(window, cx)
            && self.bridge.snapshot().player.track_id.is_some()
        {
            self.bridge.dispatch(CoreCommand::PlayerTogglePlay);
            return;
        }
        if key == "escape" {
            self.handle_escape_key(cx);
        }
    }

    fn any_text_input_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        [
            &self.search_input,
            &self.composer_input,
            &self.palette_input,
            &self.phone_code_input,
            &self.phone_input,
            &self.otp_input,
            &self.password_input,
            &self.bot_token_input,
            &self.theme_source_input,
            &self.deleted_mark_input,
            &self.edited_mark_input,
            &self.proxy_uri_input,
            &self.funstat_filter_input,
            &self.settings_import_input,
            &self.language_search_input,
            &self.country_search_input,
        ]
        .iter()
        .any(|entity| entity.read(cx).focus_handle(cx).is_focused(window))
    }

    fn handle_escape_key(&mut self, cx: &mut Context<'_, Self>) {
        if self.state.main_menu_open.is_enabled() {
            self.state.main_menu_open = luxurygram_domain::ToggleState::Disabled;
            self.state.main_menu_accounts_expanded = luxurygram_domain::ToggleState::Disabled;
            cx.notify();
        } else if self.state.overlay != ActiveOverlay::None {
            self.state.pending_locale = None;
            self.state.overlay = ActiveOverlay::None;
            cx.notify();
        } else if !self.state.composer.selected_messages.is_empty() {
            self.state.composer.selected_messages.clear();
            self.state.composer.selection_range_active = luxurygram_domain::ToggleState::Disabled;
            cx.notify();
        } else if self.state.composer.reply_to.is_some() || self.state.composer.editing.is_some() {
            self.state.composer.reply_to = None;
            self.state.composer.editing = None;
            cx.notify();
        }
    }
}

fn parse_proxy_uri(raw: &str) -> Result<ProxyConfig, &'static str> {
    if raw.is_empty() || raw.eq_ignore_ascii_case("direct") || raw.eq_ignore_ascii_case("off") {
        return Ok(ProxyConfig::Disabled);
    }
    if raw.eq_ignore_ascii_case("system") {
        return Ok(ProxyConfig::System);
    }
    if let Some(rest) = raw.strip_prefix("socks5://") {
        let (host, port) = split_host_port(rest, 1080)?;
        return Ok(ProxyConfig::Socks5 {
            host: CompactString::from(host),
            port,
            auth: None,
        });
    }
    if let Some(rest) = raw.strip_prefix("http://") {
        let (host, port) = split_host_port(rest, 8080)?;
        return Ok(ProxyConfig::Http {
            host: CompactString::from(host),
            port,
            auth: None,
        });
    }
    if raw.starts_with("vmess://") {
        return Ok(ProxyConfig::Vmess {
            uri: raw.to_owned(),
            host: CompactString::const_new("127.0.0.1"),
            port: 10808,
        });
    }
    if raw.starts_with("vless://") {
        let after_at = raw.split('@').nth(1).unwrap_or("127.0.0.1:443");
        let host_port = after_at.split(['?', '#']).next().unwrap_or("127.0.0.1:443");
        let (host, port) = split_host_port(host_port, 443)?;
        return Ok(ProxyConfig::Vless {
            uri: raw.to_owned(),
            host: CompactString::from(host),
            port,
        });
    }
    Err(
        "Supported formats: vmess://, vless://, socks5://host:port, http://host:port, system, direct",
    )
}

fn split_host_port(raw: &str, default_port: u16) -> Result<(&str, u16), &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some((host, port_str)) = trimmed.rsplit_once(':')
        && !host.is_empty()
    {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| "Proxy port must be 1..=65535")?;
        return Ok((host, port));
    }
    if trimmed.is_empty() {
        return Err("Proxy host must not be empty");
    }
    Ok((trimmed, default_port))
}
