//! The main window is destroyed on close (not hidden) so the webview's memory is released;
//! it is rebuilt from config on demand and reloads state from the engine.

use tauri::{AppHandle, Manager, WebviewWindowBuilder};

use crate::AppState;

pub const MAIN: &str = "main";

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN)
    else {
        return;
    };
    match WebviewWindowBuilder::from_config(app, config).and_then(WebviewWindowBuilder::build) {
        Ok(window) => {
            let _ = window.set_focus();
            if let Some(state) = app.try_state::<AppState>() {
                state.sink.set_window_open(true);
            }
            #[cfg(target_os = "macos")]
            let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        }
        Err(error) => tracing::error!(%error, "could not create the main window"),
    }
}

pub fn on_destroyed(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.sink.set_window_open(false);
    }
    // Background mode: no Dock icon, only the menu bar item.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}
