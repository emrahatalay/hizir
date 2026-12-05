//! Windows are destroyed on close (not hidden) so the webview's memory is released. The main
//! window is rebuilt from config on demand; the information and progress windows (IDM-style
//! dialogs) are small windows of the same frontend, told which page to show by a route.

use hizir_core::domain::DownloadId;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const CONFIRM_PREFIX: &str = "confirm-";
pub const PROGRESS_PREFIX: &str = "progress-";
pub const LINKS_PREFIX: &str = "links-";

/// The information dialog for pending download `offer`.
pub fn open_confirm(app: &AppHandle, offer: u64) {
    open_dialog(
        app,
        &format!("{CONFIRM_PREFIX}{offer}"),
        &format!("confirm/{offer}"),
        (560.0, 430.0),
        (448.0, 344.0),
    );
}

/// The link picker for a page's links (`offer` in `LinkOffers`).
pub fn open_links(app: &AppHandle, offer: u64) {
    open_dialog(
        app,
        &format!("{LINKS_PREFIX}{offer}"),
        &format!("links/{offer}"),
        (820.0, 600.0),
        (560.0, 400.0),
    );
}

/// The progress window of a download; focused if already open. It opens detailed; the page
/// shrinks it to the compact size (see `resize_window`) when that was the last choice.
pub fn open_progress(app: &AppHandle, id: DownloadId) {
    open_dialog(
        app,
        &format!("{PROGRESS_PREFIX}{}", id.0),
        &format!("progress/{}", id.0),
        (540.0, 470.0),
        (380.0, 170.0),
    );
}

fn open_dialog(
    app: &AppHandle,
    label: &str,
    route: &str,
    (width, height): (f64, f64),
    (min_width, min_height): (f64, f64),
) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    // The route is set before the page loads, so the frontend renders the right page at once.
    let script = format!("window.__HIZIR_ROUTE__ = {route:?};");
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("Hızır")
        .inner_size(width, height)
        .min_inner_size(min_width, min_height)
        .center()
        .always_on_top(true)
        .initialization_script(&script)
        .build();
    match built {
        Ok(window) => {
            let _ = window.set_focus();
        }
        Err(error) => tracing::error!(%error, label, "could not create a window"),
    }
}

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
            #[cfg(target_os = "macos")]
            let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        }
        Err(error) => tracing::error!(%error, "could not create the main window"),
    }
}

pub fn on_destroyed(app: &AppHandle) {
    // Background mode: no Dock icon, only the menu bar item.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}
