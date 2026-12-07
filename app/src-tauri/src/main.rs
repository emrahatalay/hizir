//! Hızır desktop app: the composition root. Concrete adapters are wired here and nowhere else.

// Release builds on Windows must not open a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod after;
mod commands;
mod composition;
mod flow;
mod i18n;
mod ipc;
mod power;
mod sink;
mod system;
mod tray;
mod update;
mod window;

use std::{
    fs::File,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use hizir_core::app::Engine;
use hizir_native_host::{discovery, protocol::Request};
use tauri::{Manager, RunEvent};

/// Holds `<app_data_dir>/instance.lock` for the lifetime of the primary desktop process.
static INSTANCE_LOCK: Mutex<Option<File>> = Mutex::new(None);

/// Frees the instance lock just before `app.restart()`: the new process starts before this one
/// exits and would otherwise find the lock taken and quit.
pub fn release_instance_lock() {
    drop(
        INSTANCE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take(),
    );
}

/// Shared with every command.
#[derive(Debug)]
pub struct AppState {
    pub engine: Engine,
    pub sink: Arc<sink::TauriSink>,
    pub media: hizir_core::app::MediaService,
    pub ytdlp: Arc<hizir_infra::YtDlpResolver>,
    pub tray: OnceLock<tray::TrayMenu>,
    pub offers: std::sync::Arc<flow::Offers>,
    pub link_offers: std::sync::Arc<flow::LinkOffers>,
    /// Reads pages for the site grabber (same HTTP client as downloads).
    pub pages: std::sync::Arc<hizir_infra::HttpFetcher>,
    /// The running site grab (its number and token), so a new one or Cancel can stop it.
    pub grab_cancel: std::sync::Mutex<Option<(u64, tokio_util::sync::CancellationToken)>>,
    pub updates: std::sync::Arc<update::Updates>,
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hizir=info,warn".into()),
        )
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_drag::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Login item: starts in the tray only, like a manual `--hidden` start.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .setup(|app| {
            let hidden = std::env::args().any(|arg| arg == "--hidden");
            ensure_single_instance(app.handle(), hidden)?;
            let state = composition::build(app.handle())?;
            ipc::serve(app.handle(), state.engine.clone(), state.media.clone());
            let tray_menu = tray::create(app.handle(), &state)?;
            let _ = state.tray.set(tray_menu);
            app.manage(state);
            update::start(app.handle());
            // `--hidden` starts in the tray only (login items, background measurements).
            if hidden {
                window::on_destroyed(app.handle());
            } else {
                window::show_main(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::snapshot,
            commands::finished,
            commands::add_download,
            commands::pause,
            commands::resume,
            commands::restart,
            commands::retry_merge,
            commands::cancel,
            commands::remove,
            commands::open_download,
            commands::reveal_download,
            commands::set_speed_limit,
            commands::get_settings,
            commands::save_settings,
            commands::get_offer,
            commands::preview_download,
            commands::accept_offer,
            commands::dismiss_offer,
            commands::show_progress,
            commands::close_window,
            commands::resize_window,
            commands::download_details,
            commands::download_quota,
            commands::grab_site,
            commands::cancel_grab,
            commands::get_autostart,
            commands::set_autostart,
            commands::set_queue,
            commands::get_links,
            commands::accept_links,
            commands::get_after_done,
            commands::set_after_done,
            commands::update_status,
            commands::check_update,
            commands::install_update,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(error) => {
            tracing::error!(%error, "failed to start");
            std::process::exit(1);
        }
    };
    app.run(on_event);
}

fn on_event(handle: &tauri::AppHandle, event: RunEvent) {
    match event {
        // Closing the last window keeps the engine and tray alive; only "Quit" exits.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } if label == window::MAIN => {
            window::on_destroyed(handle);
        }
        // An information dialog closed with its own button: the offer is dropped.
        RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } if label.starts_with(window::CONFIRM_PREFIX) => {
            if let (Some(state), Ok(offer)) = (
                handle.try_state::<AppState>(),
                label[window::CONFIRM_PREFIX.len()..].parse::<u64>(),
            ) {
                state.offers.take(offer);
            }
        }
        RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } if label.starts_with(window::LINKS_PREFIX) => {
            if let (Some(state), Ok(offer)) = (
                handle.try_state::<AppState>(),
                label[window::LINKS_PREFIX.len()..].parse::<u64>(),
            ) {
                state.link_offers.take(offer);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show_main(handle),
        RunEvent::Exit => ipc::shutdown(),
        _ => {}
    }
}

/// Ensures at most one Hızır desktop process touches `hizir.db` and `ipc.json`.
/// When another instance is already running, asks it to focus the main window (unless `--hidden`)
/// and exits cleanly.
fn ensure_single_instance(
    app: &tauri::AppHandle,
    hidden: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    if let Some(lock) = discovery::try_lock_instance(&dir)? {
        *INSTANCE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lock);
        return Ok(());
    }
    if !hidden {
        // The running instance may still be starting its IPC listener.
        let deadline = Instant::now() + Duration::from_secs(2);
        while discovery::send_request(
            &dir,
            &Request::Show,
            Duration::from_millis(300),
            Duration::from_secs(2),
        )
        .is_err()
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    std::process::exit(0);
}
