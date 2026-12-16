//! `LuxuryGram` Desktop composition root and application entrypoint.

#![forbid(unsafe_code)]

mod asset_catalog;
mod assets;
mod bootstrap;
mod cli;
mod diagnostics;
mod paths;

use std::cell::{Cell, RefCell};
use std::io::{self, Write as _};
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gpui::{App, AppContext as _, Bounds, QuitMode, Window, WindowBounds, px, size};
use luxurygram_core::CoreEngine;
use luxurygram_domain::SpyToggles;
use luxurygram_ui::{LuxuryGramShell, launch_window_options};
use luxurygram_win_capture_guard::{CaptureProtectionMode, set_window_capture_protection};
use mimalloc::MiMalloc;
use raw_window_handle::HasWindowHandle;

use crate::cli::{CliOutcome, ExecutionMode, LaunchOptions};

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

fn main() -> Result<()> {
    diagnostics::ensure_rustls_crypto_provider();
    diagnostics::init_tracing();
    diagnostics::install_sanitized_panic_hook();

    match cli::parse_args_from(std::env::args_os())? {
        CliOutcome::ExitSuccess(message) => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            write!(handle, "{message}")?;
            Ok(())
        }
        CliOutcome::Launch(launch) => match launch.execution {
            ExecutionMode::HeadlessSmoke => {
                let report = bootstrap::run_headless_smoke(&launch)?;
                bootstrap::write_smoke_report(&report)
            }
            ExecutionMode::Gui => launch_gui(&launch),
        },
    }
}

fn launch_gui(launch: &LaunchOptions) -> Result<()> {
    let runtime = bootstrap::boot_runtime(launch)?;
    let engine = Arc::clone(&runtime.engine);
    let bridge_cell = RefCell::new(Some(runtime.ui_bridge));
    let window_icon = assets::decode_window_icon().ok();

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .with_assets(assets::LuxuryAssetSource::new())
        .run(move |cx: &mut App| {
            luxurygram_ui::fonts::register_bundled_fonts(cx);

            let Some(bridge) = bridge_cell.borrow_mut().take() else {
                tracing::error!("UiBridge already consumed before main window creation");
                cx.quit();
                return;
            };

            let quit_engine = Arc::clone(&engine);
            cx.on_app_quit(move |_| {
                let shutdown_engine = Arc::clone(&quit_engine);
                async move {
                    shutdown_engine.shutdown();
                }
            })
            .detach();

            let initial_bounds = Bounds::centered(None, size(px(1180.0), px(780.0)), cx);
            let mut options = launch_window_options(Some(WindowBounds::Windowed(initial_bounds)));
            options.app_id = Some("io.github.gofman5.LuxuryGram".to_owned());
            options.window_min_size = Some(size(px(640.0), px(480.0)));
            options.icon = window_icon;

            let streamer_engine = Arc::clone(&engine);
            let last_capture_mode = Rc::new(Cell::new(None));

            if let Err(err) = cx.open_window(options, move |window, cx| {
                let shell = cx.new(|cx| LuxuryGramShell::new(bridge, window, cx));
                sync_window_streamer_guard(window, &streamer_engine, &last_capture_mode);

                let observe_engine = Arc::clone(&streamer_engine);
                let observe_mode = Rc::clone(&last_capture_mode);
                window
                    .observe(&shell, cx, move |_, window, _| {
                        sync_window_streamer_guard(window, &observe_engine, &observe_mode);
                    })
                    .detach();

                shell
            }) {
                tracing::error!(error = %err, "failed to open LuxuryGram main window");
                cx.quit();
                return;
            }
            cx.activate(true);
        });

    Ok(())
}

const fn desired_capture_protection(spy: SpyToggles) -> CaptureProtectionMode {
    if spy.contains(SpyToggles::STREAMER_MODE) {
        CaptureProtectionMode::ExcludeFromCapture
    } else {
        CaptureProtectionMode::None
    }
}

fn sync_window_streamer_guard(
    window: &Window,
    engine: &CoreEngine,
    last_mode: &Cell<Option<CaptureProtectionMode>>,
) {
    let target = desired_capture_protection(engine.load_snapshot().control_center.settings.spy);
    if last_mode.get() == Some(target) {
        return;
    }
    match HasWindowHandle::window_handle(window) {
        Ok(handle) => {
            if let Err(err) = set_window_capture_protection(handle.as_raw(), target) {
                tracing::warn!(
                    error = %err,
                    ?target,
                    "failed applying Win32 Streamer Mode capture protection"
                );
            }
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                "failed acquiring window handle for Win32 Streamer Mode capture protection"
            );
        }
    }
    last_mode.set(Some(target));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamer_toggle_maps_to_expected_capture_protection_mode() {
        assert_eq!(
            desired_capture_protection(SpyToggles::empty()),
            CaptureProtectionMode::None
        );
        assert_eq!(
            desired_capture_protection(SpyToggles::STREAMER_MODE),
            CaptureProtectionMode::ExcludeFromCapture
        );
    }
}
