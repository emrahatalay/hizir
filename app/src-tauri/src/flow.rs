//! What happens when a download arrives: the information dialog first (IDM-style) when the
//! user wants it, then a progress window once it starts.

use std::{
    collections::HashMap,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use hizir_core::domain::{DownloadId, NewDownload};
use tauri::{AppHandle, Manager};

use crate::{AppState, window};

/// Downloads waiting for the user's answer in an information dialog.
#[derive(Debug, Default)]
pub struct Offers {
    next: AtomicU64,
    pending: Mutex<HashMap<u64, NewDownload>>,
}

impl Offers {
    pub fn put(&self, download: NewDownload) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.lock().insert(id, download);
        id
    }

    pub fn get(&self, id: u64) -> Option<NewDownload> {
        self.lock().get(&id).cloned()
    }

    pub fn take(&self, id: u64) -> Option<NewDownload> {
        self.lock().remove(&id)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, NewDownload>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A download from the browser: shown in the information dialog, or started at once.
pub async fn incoming(app: &AppHandle, download: NewDownload) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.engine.settings().confirm_downloads {
        let offer = state.offers.put(download);
        window::open_confirm(app, offer);
        return Ok(());
    }
    let id = state
        .engine
        .add(download)
        .await
        .map_err(|error| error.to_string())?;
    started(app, id);
    Ok(())
}

/// Opens the progress window of a download that just started, when the user wants one.
pub fn started(app: &AppHandle, id: DownloadId) {
    let state = app.state::<AppState>();
    if state.engine.settings().show_progress_window {
        window::open_progress(app, id);
    }
}
