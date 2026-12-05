//! Tauri commands: thin, typed wrappers over the engine API.

// Tauri injects `State` by value; commands cannot take it by reference.
#![allow(clippy::needless_pass_by_value)]

use std::{sync::Arc, time::Duration};

use hizir_core::{
    app::grabber,
    domain::{
        DownloadDetails, DownloadId, DownloadPreview, DownloadView, EngineError, GrabOptions,
        NewDownload, QuotaStatus, Settings,
    },
};
use tauri::{AppHandle, State, WebviewWindow};

use crate::{AppState, after::AfterDone, flow, update, window};

type Result<T> = std::result::Result<T, String>;

fn message(error: EngineError) -> String {
    error.to_string()
}

#[tauri::command]
pub fn snapshot(state: State<'_, AppState>) -> Vec<DownloadView> {
    state.engine.snapshot()
}

#[tauri::command]
pub async fn finished(
    state: State<'_, AppState>,
    before: Option<DownloadId>,
    limit: u32,
) -> Result<Vec<DownloadView>> {
    state.engine.finished(before, limit).await.map_err(message)
}

#[tauri::command]
pub async fn add_download(
    app: AppHandle,
    state: State<'_, AppState>,
    download: NewDownload,
) -> Result<DownloadId> {
    let id = state.engine.add(download).await.map_err(message)?;
    flow::started(&app, id);
    Ok(id)
}

/// The download waiting in information dialog `id`.
#[tauri::command]
pub fn get_offer(state: State<'_, AppState>, id: u64) -> Option<NewDownload> {
    state.offers.get(id)
}

/// Name, size, range support and target folder, asked from the server.
#[tauri::command]
pub async fn preview_download(
    state: State<'_, AppState>,
    download: NewDownload,
) -> Result<DownloadPreview> {
    state.engine.preview(&download).await.map_err(message)
}

/// Starts (or queues paused) the download of an information dialog with the user's edits.
#[tauri::command]
pub async fn accept_offer(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
    download: NewDownload,
) -> Result<DownloadId> {
    let original = state
        .offers
        .take(id)
        .ok_or("this download is no longer waiting")?;
    // Only what the dialog shows can change; headers (cookies) stay as the browser sent them.
    let download = NewDownload {
        sources: original.sources,
        headers: original.headers,
        ..download
    };
    let paused = download.start_paused;
    let added = state.engine.add(download).await.map_err(message)?;
    let _ = window.close();
    if !paused {
        flow::started(&app, added);
    }
    Ok(added)
}

#[tauri::command]
pub fn dismiss_offer(window: WebviewWindow, state: State<'_, AppState>, id: u64) {
    state.offers.take(id);
    let _ = window.close();
}

#[tauri::command]
pub fn show_progress(app: AppHandle, id: DownloadId) {
    window::open_progress(&app, id);
}

/// The links waiting in link picker `id`.
#[tauri::command]
pub fn get_links(state: State<'_, AppState>, id: u64) -> Option<flow::LinkOffer> {
    state.link_offers.get(id)
}

/// Adds the chosen links (indexes into the offer) and closes the picker.
#[tauri::command]
pub async fn accept_links(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
    chosen: Vec<usize>,
    directory: Option<std::path::PathBuf>,
    queue: u32,
    start_paused: bool,
) -> Result<usize> {
    let offer = state
        .link_offers
        .take(id)
        .ok_or("these links are no longer waiting")?;
    let mut added = 0;
    for index in chosen {
        let Some(link) = offer.links.get(index) else {
            continue;
        };
        let download = NewDownload {
            directory: directory.clone(),
            queue,
            start_paused,
            ..link.download.clone()
        };
        if state.engine.add(download).await.is_ok() {
            added += 1;
        }
    }
    let _ = window.close();
    Ok(added)
}

/// Crawls a site and opens the link picker with the files found. Returns how many.
#[tauri::command]
pub async fn grab_site(
    app: AppHandle,
    state: State<'_, AppState>,
    options: GrabOptions,
) -> Result<usize> {
    let options = options.normalized();
    let settings = state.engine.settings();
    let pages = Arc::clone(&state.pages);
    let crawl = grabber::grab(&*pages, &options, |url| settings.headers_for(url, &[]));
    let result = tokio::time::timeout(Duration::from_secs(180), crawl)
        .await
        .map_err(|_| "the site took too long".to_owned())??;
    let links: Vec<flow::OfferedLink> = result
        .files
        .into_iter()
        .take(crate::ipc::MAX_LINKS)
        .map(|link| flow::OfferedLink {
            url: link.url.to_string(),
            text: link.text,
            download: NewDownload {
                sources: vec![link.url],
                ..NewDownload::default()
            },
        })
        .collect();
    if links.is_empty() {
        return Ok(0);
    }
    let count = links.len();
    let title = url::Url::parse(options.url.trim())
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| options.url.clone());
    flow::links(
        &app,
        flow::LinkOffer {
            title,
            page_url: options.url,
            links,
        },
    );
    Ok(count)
}

/// Whether the app starts (in the tray) when the user logs in.
#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|error| error.to_string())?;
    launcher.is_enabled().map_err(|error| error.to_string())
}

/// How much of the hourly quota is used.
#[tauri::command]
pub fn download_quota(state: State<'_, AppState>) -> QuotaStatus {
    state.engine.quota()
}

/// Live connection and segment view for the progress window.
#[tauri::command]
pub fn download_details(state: State<'_, AppState>, id: DownloadId) -> Option<DownloadDetails> {
    state.engine.details(id)
}

#[tauri::command]
pub fn update_status(app: AppHandle, state: State<'_, AppState>) -> update::UpdateStatus {
    state.updates.status(&app)
}

/// "Check now" in the settings.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<update::UpdateStatus> {
    update::check(&app, false).await
}

/// Installs the waiting update and restarts the app.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<()> {
    update::install(&app).await
}

#[tauri::command]
pub fn get_after_done(state: State<'_, AppState>, id: DownloadId) -> AfterDone {
    state.sink.after_done.get(id)
}

/// Same choice for every id (the parts of a media download share one window).
#[tauri::command]
pub fn set_after_done(state: State<'_, AppState>, ids: Vec<DownloadId>, actions: AfterDone) {
    state.sink.after_done.set(&ids, actions);
}

/// Closes the window that calls it (information and progress dialogs).
#[tauri::command]
pub fn close_window(window: WebviewWindow) {
    let _ = window.close();
}

/// Resizes the calling window (progress window: detailed ↔ compact), keeping its top-left corner.
#[tauri::command]
pub fn resize_window(window: WebviewWindow, width: f64, height: f64) {
    if !(width.is_finite() && height.is_finite()) {
        return;
    }
    let size = tauri::LogicalSize::new(width.clamp(200.0, 2000.0), height.clamp(120.0, 2000.0));
    let _ = window.set_size(size);
}

#[tauri::command]
pub async fn pause(state: State<'_, AppState>, id: DownloadId) -> Result<()> {
    state.engine.pause(id).await.map_err(message)
}

#[tauri::command]
pub async fn resume(state: State<'_, AppState>, id: DownloadId) -> Result<()> {
    state.engine.resume(id).await.map_err(message)
}

#[tauri::command]
pub async fn restart(state: State<'_, AppState>, id: DownloadId) -> Result<()> {
    state.engine.restart(id).await.map_err(message)
}

#[tauri::command]
pub async fn cancel(state: State<'_, AppState>, id: DownloadId) -> Result<()> {
    state.engine.cancel(id).await.map_err(message)
}

#[tauri::command]
pub async fn remove(state: State<'_, AppState>, id: DownloadId, delete_file: bool) -> Result<()> {
    state.engine.remove(id, delete_file).await.map_err(message)
}

#[tauri::command]
pub async fn set_queue(state: State<'_, AppState>, id: DownloadId, queue: u32) -> Result<()> {
    state.engine.set_queue(id, queue).await.map_err(message)
}

#[tauri::command]
pub async fn set_speed_limit(
    state: State<'_, AppState>,
    id: DownloadId,
    limit: Option<u64>,
) -> Result<()> {
    state
        .engine
        .set_speed_limit(id, limit)
        .await
        .map_err(message)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.engine.settings()
}

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<Settings> {
    state
        .engine
        .update_settings(settings)
        .await
        .map_err(message)
}
