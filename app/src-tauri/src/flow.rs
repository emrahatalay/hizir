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
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{AppState, window};

/// Things waiting for the user's answer in a dialog window, by window number.
#[derive(Debug)]
pub struct Pending<T> {
    next: AtomicU64,
    pending: Mutex<HashMap<u64, T>>,
}

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self {
            next: AtomicU64::new(0),
            pending: Mutex::new(HashMap::new()),
        }
    }
}

impl<T: Clone> Pending<T> {
    pub fn put(&self, value: T) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.lock().insert(id, value);
        id
    }

    pub fn get(&self, id: u64) -> Option<T> {
        self.lock().get(&id).cloned()
    }

    pub fn take(&self, id: u64) -> Option<T> {
        self.lock().remove(&id)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, T>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Downloads waiting in an information dialog.
pub type Offers = Pending<NewDownload>;

/// Links of a page waiting in the link picker. Each download already carries its headers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LinkOffer {
    pub title: String,
    pub page_url: String,
    pub links: Vec<OfferedLink>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OfferedLink {
    pub url: String,
    pub text: String,
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub download: NewDownload,
}

pub type LinkOffers = Pending<LinkOffer>;

/// A page's links from the browser: the picker window lets the user choose.
pub fn links(app: &AppHandle, offer: LinkOffer) {
    let state = app.state::<AppState>();
    let id = state.link_offers.put(offer);
    window::open_links(app, id);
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
