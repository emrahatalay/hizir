//! Tauri commands: thin, typed wrappers over the engine API.

// Tauri injects `State` by value; commands cannot take it by reference.
#![allow(clippy::needless_pass_by_value)]

use hizir_core::domain::{DownloadId, DownloadView, EngineError, NewDownload, Settings};
use tauri::State;

use crate::AppState;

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
pub async fn add_download(state: State<'_, AppState>, download: NewDownload) -> Result<DownloadId> {
    state.engine.add(download).await.map_err(message)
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
