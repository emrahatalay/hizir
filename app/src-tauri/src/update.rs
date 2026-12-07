//! Self-update from GitHub releases (`tauri-plugin-updater`, signed `latest.json`).
//!
//! The app checks shortly after start and then twice a day. A found update is installed when
//! the user asks, or on its own once nothing is downloading and no window is open, so a running
//! download or the user's work is never cut by a restart.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use hizir_core::domain::DownloadState;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{AppState, i18n};

pub const UPDATE_EVENT: &str = "update";

const FIRST_CHECK: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
/// How often a waiting update looks for an idle moment to install.
const IDLE_POLL: Duration = Duration::from_secs(10 * 60);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "UpdatePhase"))]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
    },
    Installing {
        version: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        received: u64,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        total: Option<u64>,
    },
    Failed {
        message: String,
    },
}

/// What the settings page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UpdateStatus {
    pub current: String,
    /// False for development builds and Linux packages other than `AppImage`.
    pub supported: bool,
    #[serde(flatten)]
    pub phase: Phase,
}

#[derive(Default)]
pub struct Updates {
    phase: Mutex<Option<Phase>>,
    pending: Mutex<Option<Update>>,
    /// The version the user was last told about, so a notification is shown once.
    notified: Mutex<Option<String>>,
}

impl std::fmt::Debug for Updates {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Updates").finish_non_exhaustive()
    }
}

/// Only the bundle formats the updater can replace in place.
pub fn supported() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    if cfg!(target_os = "linux") {
        return std::env::var_os("APPIMAGE").is_some();
    }
    true
}

impl Updates {
    pub fn status(&self, app: &AppHandle) -> UpdateStatus {
        UpdateStatus {
            current: app.package_info().version.to_string(),
            supported: supported(),
            phase: lock(&self.phase).clone().unwrap_or(Phase::Idle),
        }
    }

    fn set(&self, app: &AppHandle, phase: Phase) {
        *lock(&self.phase) = Some(phase);
        let _ = app.emit(UPDATE_EVENT, self.status(app));
    }

    fn installing(&self) -> bool {
        matches!(*lock(&self.phase), Some(Phase::Installing { .. }))
    }

    fn has_pending(&self) -> bool {
        lock(&self.pending).is_some()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn updates(app: &AppHandle) -> Option<Arc<Updates>> {
    app.try_state::<AppState>()
        .map(|state| Arc::clone(&state.updates))
}

/// Asks the release feed for a newer version. `announce` shows a notification for it.
pub async fn check(app: &AppHandle, announce: bool) -> Result<UpdateStatus, String> {
    let updates = updates(app).ok_or("the app is still starting")?;
    if !supported() {
        return Err("updates are not supported for this build".to_owned());
    }
    if updates.installing() {
        return Ok(updates.status(app));
    }
    updates.set(app, Phase::Checking);
    match find(app).await {
        Ok(Some(update)) => {
            let version = update.version.clone();
            *lock(&updates.pending) = Some(update);
            updates.set(
                app,
                Phase::Available {
                    version: version.clone(),
                },
            );
            // A version found by "Check now" is already on screen: never notify it later.
            let first_time =
                lock(&updates.notified).replace(version.clone()).as_ref() != Some(&version);
            if announce && first_time {
                notify_available(app, &version);
            }
        }
        Ok(None) => {
            *lock(&updates.pending) = None;
            updates.set(app, Phase::UpToDate);
        }
        Err(message) => updates.set(app, Phase::Failed { message }),
    }
    Ok(updates.status(app))
}

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let mut builder = app.updater_builder();
    // Same proxy as the downloads.
    let proxy = app
        .try_state::<AppState>()
        .and_then(|state| state.engine.settings().proxy)
        .and_then(|proxy| url::Url::parse(proxy.trim()).ok());
    if let Some(proxy) = proxy {
        builder = builder.proxy(proxy);
    }
    let updater = builder.build().map_err(|error| error.to_string())?;
    updater.check().await.map_err(|error| error.to_string())
}

fn notify_available(app: &AppHandle, version: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let strings = i18n::strings(state.sink.language());
    let _ = app
        .notification()
        .builder()
        .title(format!("Hızır {version}"))
        .body(strings.update_available)
        .show();
}

/// Downloads and installs the waiting update, then restarts the app. Downloads stop cleanly
/// first and continue after the restart.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let updates = updates(app).ok_or("the app is still starting")?;
    if updates.installing() {
        return Ok(());
    }
    let update = lock(&updates.pending)
        .clone()
        .ok_or("no update is waiting")?;
    let version = update.version.clone();
    updates.set(
        app,
        Phase::Installing {
            version: version.clone(),
            received: 0,
            total: None,
        },
    );

    let mut received = 0_u64;
    let mut last = Instant::now();
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                if last.elapsed() >= PROGRESS_EVERY {
                    last = Instant::now();
                    updates.set(
                        app,
                        Phase::Installing {
                            version: version.clone(),
                            received,
                            total,
                        },
                    );
                }
            },
            || {},
        )
        .await;
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = error.to_string();
            tracing::warn!(%message, "downloading the update failed");
            updates.set(
                app,
                Phase::Failed {
                    message: message.clone(),
                },
            );
            return Err(message);
        }
    };

    // The engine checkpoints and closes the database before files are replaced.
    if let Some(state) = app.try_state::<AppState>() {
        state.engine.shutdown().await;
    }
    // On Windows this starts the installer and exits the process.
    if let Err(error) = update.install(bytes) {
        tracing::error!(%error, "installing the update failed");
    }
    // The engine is stopped either way: start again, on the new version if it was installed.
    crate::release_instance_lock();
    app.restart();
}

/// Nothing is downloading and the user is not looking at any window.
fn idle(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    app.webview_windows().is_empty()
        && state
            .engine
            .snapshot()
            .iter()
            .all(|view| !matches!(view.state, DownloadState::Running | DownloadState::Queued))
}

fn auto_update(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .is_some_and(|state| state.engine.settings().auto_update)
}

/// Background checks and quiet installs; does nothing for builds that cannot update.
pub fn start(app: &AppHandle) {
    if !supported() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        let mut last_check: Option<Instant> = None;
        loop {
            if auto_update(&app) {
                let due = last_check.is_none_or(|at| at.elapsed() >= CHECK_EVERY);
                if due {
                    last_check = Some(Instant::now());
                    if let Err(error) = check(&app, true).await {
                        tracing::debug!(%error, "update check skipped");
                    }
                }
                let waiting = updates(&app).is_some_and(|updates| updates.has_pending());
                if waiting && idle(&app) {
                    let _ = install(&app).await;
                }
            }
            tokio::time::sleep(IDLE_POLL).await;
        }
    });
}
