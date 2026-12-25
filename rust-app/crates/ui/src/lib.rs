//! Native GPUI-CE presentation shell for `LuxuryGram` Desktop.
//!
//! Architecture boundaries:
//! - Reads immutable [`UiSnapshot`] values lock-free via
//!   [`UiBridge`] (`ArcSwap`).
//! - Never executes network I/O, `Tokio` tasks, or blocking database reads inside `render()`.
//! - Emits typed [`CoreCommand`] messages over a bounded `flume` queue.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, BorrowAppContext as _, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ListAlignment, ListState, MouseButton, MouseMoveEvent,
    ParentElement, Render, Styled, TitlebarOptions, UniformListScrollHandle, Window, WindowBounds,
    WindowOptions, div, prelude::FluentBuilder as _, px,
};
use luxurygram_domain::settings::SpyToggles;
use luxurygram_domain::{CoreCommand, CoreEvent, PeerId, ToggleState, TopicId, UiSnapshot};

pub mod bridge;
pub mod callbacks;
pub mod command_palette;
pub mod components;
pub mod composer;
mod composer_drawers;
mod context_menu_dialog;
pub mod context_menus;
pub mod control_center;
pub mod dialogs;
mod dialogs_header;
mod dialogs_row;
pub mod error;
pub mod fonts;
mod icon_tint;
pub mod icons;
mod image_cache;
pub mod inspector;
pub mod modal_state;
pub mod modals;
pub mod onboarding;
mod onboarding_cards;
mod onboarding_qr;
pub mod rail;
mod shell_actions;
mod shell_events;
mod shell_files;
mod shell_inputs;
mod shell_modals;
mod shell_overlays;
mod shell_overlays_wave8;
mod shell_timeline_actions;
pub mod state;
mod state_helpers;
pub mod telemetry_hud;
pub mod theme;
pub mod timeline;
pub mod titlebar;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_wave5;
#[cfg(test)]
mod tests_wave7;
#[cfg(test)]
mod tests_wave8;
#[cfg(test)]
mod tests_wave9;

pub use bridge::UiBridge;
pub use error::UiError;
pub use state::{
    AccountDrawerState, ActiveOverlay, ComposerDrawer, ControlCenterTab, InspectorTab,
    InspectorVisibility, OnboardingMode, QuickSettingsSection, ToastSeverity, UiWorkspaceState,
};
pub use theme::{LuxuryTheme, MotionSetting};

use crate::components::text_input::LuxuryTextInput;
use crate::components::widgets::render_toast_host;
use crate::shell_inputs::create_shell_inputs;
use crate::titlebar::render_titlebar;

/// Builds cross-platform frameless [`WindowOptions`] enabling Windows 11 Mica Alt backdrop.
#[must_use]
pub fn launch_window_options(bounds: Option<WindowBounds>) -> WindowOptions {
    WindowOptions {
        window_bounds: bounds,
        titlebar: Some(TitlebarOptions {
            title: Some("LuxuryGram".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: true,
        show: true,
        is_movable: true,
        is_resizable: true,
        is_minimizable: true,
        #[cfg(target_os = "windows")]
        windows_window_background: gpui::WindowsWindowBackground::MicaAltBackdrop,
        #[cfg(target_os = "macos")]
        macos_window_background: gpui::MacosWindowBackground::Blurred,
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        linux_window_background: gpui::LinuxWindowBackground::Transparent,
        ..Default::default()
    }
}

/// Root GPUI desktop shell composing the titlebar, folder rail, virtualized chat list,
/// fluid timeline stage, composer, collapsible inspector, and overlay workspaces.
pub struct LuxuryGramShell {
    pub(crate) bridge: Arc<UiBridge>,
    pub(crate) state: UiWorkspaceState,
    focus_handle: FocusHandle,
    pub(crate) dialog_scroll: UniformListScrollHandle,
    pub(crate) message_list: ListState,
    pub(crate) live_rendered_rows: Rc<Cell<state::FrameRenderedRows>>,
    last_snapshot_gen: u64,
    last_synced_snapshot: Option<Arc<UiSnapshot>>,
    last_message_count: usize,
    last_active_chat: Option<(PeerId, TopicId)>,
    last_streamer_mode: ToggleState,
    pub(crate) last_placeholder_locale: Option<luxurygram_l10n::Locale>,
    pub(crate) resize_drag_anchor: Option<(f32, f32)>,
    pub(crate) scale_drag_track: Option<gpui::Bounds<gpui::Pixels>>,
    pub(crate) search_input: Entity<LuxuryTextInput>,
    pub(crate) composer_input: Entity<LuxuryTextInput>,
    pub(crate) palette_input: Entity<LuxuryTextInput>,
    pub(crate) phone_code_input: Entity<LuxuryTextInput>,
    pub(crate) phone_input: Entity<LuxuryTextInput>,
    pub(crate) otp_input: Entity<LuxuryTextInput>,
    pub(crate) password_input: Entity<LuxuryTextInput>,
    pub(crate) bot_token_input: Entity<LuxuryTextInput>,
    pub(crate) theme_source_input: Entity<LuxuryTextInput>,
    pub(crate) deleted_mark_input: Entity<LuxuryTextInput>,
    pub(crate) edited_mark_input: Entity<LuxuryTextInput>,
    pub(crate) proxy_uri_input: Entity<LuxuryTextInput>,
    pub(crate) funstat_filter_input: Entity<LuxuryTextInput>,
    pub(crate) settings_import_input: Entity<LuxuryTextInput>,
    pub(crate) language_search_input: Entity<LuxuryTextInput>,
    pub(crate) country_search_input: Entity<LuxuryTextInput>,
}

impl std::fmt::Debug for LuxuryGramShell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuxuryGramShell")
            .field("generation", &self.last_snapshot_gen)
            .field("locale", &self.state.locale)
            .field("overlay", &self.state.overlay)
            .finish_non_exhaustive()
    }
}

impl Focusable for LuxuryGramShell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl LuxuryGramShell {
    /// Initializes the root GPUI shell view, input entities, theme global, and `CoreEvent` pump.
    #[must_use]
    pub fn new(mut bridge: UiBridge, _window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        crate::fonts::register_bundled_fonts(cx);
        let initial = bridge.snapshot().clone();
        let mut initial_theme = LuxuryTheme::default();
        initial_theme.sync_from_settings(&initial.control_center.settings);
        initial_theme.apply_accent_override(initial.control_center.settings.accent_override_rgb);
        cx.set_global(initial_theme);

        let event_rx = bridge.take_event_receiver();
        let shared_bridge = Arc::new(bridge);
        let inputs = create_shell_inputs(&initial, &shared_bridge, cx);

        let mut state = UiWorkspaceState::default();
        state.sync_from_snapshot(&initial);
        let initial_locale = state.locale;

        if let Some(rx) = event_rx {
            cx.spawn(async move |weak, cx| {
                while let Ok(ev) = rx.recv_async().await {
                    let ok = weak.update(cx, |shell, cx| {
                        shell.handle_core_event(ev, cx);
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }

        let msg_count = initial.messages.len();
        let active_pair = initial.active_chat.map(|p| (p, initial.active_topic));

        Self {
            bridge: shared_bridge,
            state,
            focus_handle: cx.focus_handle(),
            dialog_scroll: UniformListScrollHandle::default(),
            message_list: ListState::new(msg_count, ListAlignment::Bottom, px(360.0)),
            live_rendered_rows: Rc::new(Cell::new(state::FrameRenderedRows::default())),
            last_snapshot_gen: initial.generation,
            last_synced_snapshot: None,
            last_message_count: msg_count,
            last_active_chat: active_pair,
            last_streamer_mode: ToggleState::Disabled,
            last_placeholder_locale: Some(initial_locale),
            resize_drag_anchor: None,
            scale_drag_track: None,
            search_input: inputs.search,
            composer_input: inputs.composer,
            palette_input: inputs.palette,
            phone_code_input: inputs.phone_code,
            phone_input: inputs.phone,
            otp_input: inputs.otp,
            password_input: inputs.password,
            bot_token_input: inputs.bot_token,
            theme_source_input: inputs.theme_source,
            deleted_mark_input: inputs.deleted_mark,
            edited_mark_input: inputs.edited_mark,
            proxy_uri_input: inputs.proxy_uri,
            funstat_filter_input: inputs.funstat_filter,
            settings_import_input: inputs.settings_import,
            language_search_input: inputs.language_search,
            country_search_input: inputs.country_search,
        }
    }

    /// Reads immutable [`UiWorkspaceState`] for tests and inspection.
    #[must_use]
    pub const fn workspace_state(&self) -> &UiWorkspaceState {
        &self.state
    }

    /// Handles an asynchronous [`CoreEvent`] published by `crates/core`.
    pub fn handle_core_event(&mut self, event: CoreEvent, cx: &mut Context<'_, Self>) {
        match event {
            CoreEvent::SnapshotReady { generation } => {
                self.last_snapshot_gen = generation;
                let snap = Arc::clone(&self.bridge.snapshot());
                self.sync_snapshot_derived(&snap, cx);
            }
            CoreEvent::Toast { message } => {
                self.state.push_toast(message, ToastSeverity::Info);
            }
            CoreEvent::RecoverableError { summary } => {
                self.state.inline_notice = Some(summary.clone());
                self.state.push_toast(summary, ToastSeverity::Error);
            }
            CoreEvent::AuthChanged(auth) => {
                let snap = self.bridge.snapshot();
                self.state.sync_from_snapshot(&snap);
                if matches!(
                    auth,
                    luxurygram_domain::AuthState::AwaitingCode { .. }
                        | luxurygram_domain::AuthState::AwaitingPassword { .. }
                        | luxurygram_domain::AuthState::Authorized { .. }
                ) {
                    self.state.inline_notice = None;
                }
            }
            CoreEvent::MediaViewerReady {
                id,
                bytes,
                mime_type,
            } => {
                if self.state.media_viewer.msg_id != Some(id) {
                    return;
                }
                if bytes.is_empty() {
                    self.state.media_viewer.payload = None;
                    self.state.media_viewer.mime_type = None;
                    self.state.media_viewer.unavailable = true;
                } else {
                    self.state.media_viewer.payload = Some(bytes);
                    self.state.media_viewer.mime_type = mime_type;
                    self.state.media_viewer.unavailable = false;
                }
            }
            CoreEvent::SettingsBackupReady { json } => {
                self.state.exported_settings_json = Some(json.clone());
                cx.write_to_clipboard(ClipboardItem::new_string(json));
                self.state
                    .push_toast("Settings JSON exported & copied", ToastSeverity::Info);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Triggers master Ghost Mode toggle preserving locked bits.
    pub fn toggle_master_ghost(&self, snapshot: &UiSnapshot) {
        let acct = snapshot.active_account;
        let profile = acct.map_or(snapshot.control_center.settings.ghost.global, |id| {
            snapshot.control_center.settings.ghost.effective_for(id)
        });
        let target = if profile.flags.any_packet_suppressed() {
            ToggleState::Disabled
        } else {
            ToggleState::Enabled
        };
        let next_flags = profile.flags.apply_master_toggle(target);
        self.bridge.dispatch(CoreCommand::SetGhostMode {
            account: acct,
            flags: next_flags,
        });
    }

    /// Applies a UI scale change synchronously in `0ms` for smooth live slider dragging.
    pub(crate) fn apply_scale_immediately(
        &mut self,
        scale: u16,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let clamped = scale.clamp(50, 300);
        self.state.live_scale_override = Some(clamped);
        cx.update_global::<LuxuryTheme, _>(|theme, _| {
            theme.ui_scale_percent = clamped;
        });
        window.set_rem_size(px(crate::theme::scaled_px(16.0, clamped)));
        cx.notify();
    }

    /// Applies UI scale synchronously and dispatches a single background settings commit.
    pub(crate) fn commit_scale_change(
        &mut self,
        scale: u16,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let clamped = scale.clamp(50, 300);
        self.state.pending_scale_commit = Some(clamped);
        self.apply_scale_immediately(clamped, window, cx);
        let snap = self.bridge.snapshot();
        if snap.control_center.settings.ui_scale_percent != clamped {
            let mut next = snap.control_center.settings.clone();
            next.ui_scale_percent = clamped;
            self.bridge.dispatch(CoreCommand::UpdateSettings(next));
        }
    }

    fn sync_snapshot_derived(&mut self, snap: &Arc<UiSnapshot>, cx: &mut Context<'_, Self>) {
        if self
            .last_synced_snapshot
            .as_ref()
            .is_some_and(|prev| Arc::ptr_eq(prev, snap))
        {
            return;
        }
        self.last_synced_snapshot = Some(Arc::clone(snap));
        self.state.sync_from_snapshot(snap);
        self.sync_localized_placeholders(self.state.locale, cx);
        let accent_override = self.state.accent_override_rgb;
        let effective_scale = self.state.effective_scale(snap);
        cx.update_global::<LuxuryTheme, _>(|theme, _| {
            theme.sync_from_settings(&snap.control_center.settings);
            theme.ui_scale_percent = effective_scale;
            theme.apply_accent_override(accent_override);
        });
        let reduce_motion = LuxuryTheme::of(cx).motion == MotionSetting::Reduced;
        cx.set_reduce_motion(reduce_motion);

        let active_pair = snap.active_chat.map(|p| (p, snap.active_topic));
        let msg_count = snap.messages.len();
        if active_pair != self.last_active_chat {
            self.message_list.reset(msg_count);
            self.last_active_chat = active_pair;
            self.last_message_count = msg_count;
        } else if msg_count > self.last_message_count {
            self.message_list.splice(
                self.last_message_count..self.last_message_count,
                msg_count - self.last_message_count,
            );
            self.last_message_count = msg_count;
        } else if msg_count != self.last_message_count {
            self.message_list.reset(msg_count);
            self.last_message_count = msg_count;
        }
    }

    fn sync_capture_protection(&mut self, window: &mut Window, snap: &UiSnapshot) {
        let desired = if snap
            .control_center
            .settings
            .spy
            .contains(SpyToggles::STREAMER_MODE)
        {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        };
        if desired == self.last_streamer_mode {
            return;
        }
        self.last_streamer_mode = desired;
        let mode = if desired.is_enabled() {
            luxurygram_win_capture_guard::CaptureProtectionMode::ExcludeFromCapture
        } else {
            luxurygram_win_capture_guard::CaptureProtectionMode::None
        };
        if let Ok(wh) = raw_window_handle::HasWindowHandle::window_handle(window) {
            let _ = luxurygram_win_capture_guard::set_window_capture_protection(wh.as_raw(), mode);
        }
    }
}

impl Render for LuxuryGramShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let render_start = Instant::now();
        let prev_rows = self
            .live_rendered_rows
            .replace(state::FrameRenderedRows::default());
        self.state.render_telemetry.visible_message_count = prev_rows.rendered_count();
        let snap = Arc::clone(&self.bridge.snapshot());
        self.sync_snapshot_derived(&snap, cx);
        self.sync_capture_protection(window, &snap);
        let theme = LuxuryTheme::of(cx);
        window.set_rem_size(theme.scaled_px(16.0));

        let titlebar_actions = Self::build_titlebar_actions(cx);
        let titlebar_el = render_titlebar(&snap, self.state.locale, &theme, &titlebar_actions);
        let workspace_el = self.build_workspace_body(&snap, &theme, cx);
        let overlay_el = self.render_active_overlay(&snap, &theme, cx);

        let w_toast = cx.entity().downgrade();
        let toasts_el = render_toast_host(&self.state.toasts, &theme, move |id, _, cx| {
            let _ = w_toast.update(cx, |shell, cx| {
                shell.state.dismiss_toast(id);
                cx.notify();
            });
        });

        let elapsed_us = u64::try_from(render_start.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.state.record_render_time_us(elapsed_us);

        div()
            .id("luxurygram-root-shell")
            .font(crate::fonts::luxury_ui_font())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_key_down))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if let Some((start_x, start_width)) = this.resize_drag_anchor {
                    let delta = ev.position.x.as_f32() - start_x;
                    this.state.dialog_column_width = (start_width + delta).clamp(260.0, 540.0);
                    cx.notify();
                } else if let Some(track) = this.scale_drag_track {
                    let next_scale = crate::modals::quick_settings_scale::slider_x_to_scale(
                        ev.position.x,
                        track,
                    );
                    if this.state.live_scale_override != Some(next_scale) {
                        this.apply_scale_immediately(next_scale, window, cx);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseUpEvent, window, cx| {
                    if this.resize_drag_anchor.take().is_some() {
                        let snap = this.bridge.snapshot();
                        let mut settings = snap.control_center.settings.clone();
                        settings.dialog_column_width =
                            quantize_width_u16(this.state.dialog_column_width);
                        this.bridge.dispatch(CoreCommand::UpdateSettings(settings));
                        cx.notify();
                    }
                    if let Some(track) = this.scale_drag_track.take() {
                        let final_scale = crate::modals::quick_settings_scale::slider_x_to_scale(
                            ev.position.x,
                            track,
                        );
                        this.commit_scale_change(final_scale, window, cx);
                    }
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.window_bg)
            .text_color(theme.text_primary)
            .child(titlebar_el)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(workspace_el)
                    .when(self.state.main_menu_open.is_enabled(), |el| {
                        el.child(self.build_main_menu_overlay(&snap, &theme, cx))
                    })
                    .when_some(overlay_el, ParentElement::child)
                    .when_some(toasts_el, ParentElement::child),
            )
    }
}

fn quantize_width_u16(width_px: f32) -> u16 {
    let clamped = width_px.clamp(260.0, 540.0);
    let mut w = 260_u16;
    while w < 540 && f32::from(w) + 0.5 < clamped {
        w += 1;
    }
    w
}
