//! Bridges engine events to the webview, notifications and power management.

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use hizir_core::{
    app::Engine,
    domain::{DownloadState, DownloadView, Language, LifecycleEvent, ProgressPatch, VirusScan},
    ports::EventSink,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Semaphore;

use crate::{after::AfterDoneTable, i18n, power, system};

pub const PROGRESS_EVENT: &str = "progress";
pub const LIFECYCLE_EVENT: &str = "lifecycle";
const MAX_CONCURRENT_SCANS: usize = 2;
const SCAN_TIMEOUT: Duration = Duration::from_secs(120);

pub struct TauriSink {
    app: AppHandle,
    engine: OnceLock<Engine>,
    system_language: Language,
    scan_slots: Arc<Semaphore>,
    pub after_done: AfterDoneTable,
}

impl std::fmt::Debug for TauriSink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("TauriSink").finish_non_exhaustive()
    }
}

impl TauriSink {
    pub fn new(app: AppHandle, system_language: Language) -> Self {
        Self {
            app,
            engine: OnceLock::new(),
            system_language,
            scan_slots: Arc::new(Semaphore::new(MAX_CONCURRENT_SCANS)),
            after_done: AfterDoneTable::default(),
        }
    }

    pub fn attach(&self, engine: Engine) {
        let _ = self.engine.set(engine);
    }

    pub fn language(&self) -> Language {
        self.engine
            .get()
            .and_then(|engine| engine.settings().language)
            .unwrap_or(self.system_language)
    }

    fn notify(&self, title: &str, body: &str) {
        let _ = self
            .app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show();
    }

    /// A media job's tracks could not be combined.
    pub fn notify_merge_failed(&self, output_name: &str) {
        self.notify(i18n::strings(self.language()).merge_failed, output_name);
    }

    /// Runs the virus checker on a finished file in the background; warns when it complains.
    fn scan(&self, view: &DownloadView) {
        let Some(scan) = self
            .engine
            .get()
            .map(|engine| engine.settings().virus_scan)
            .filter(VirusScan::is_active)
        else {
            return;
        };
        let Some(name) = view.file_name.clone() else {
            return;
        };
        let path = std::path::Path::new(&view.directory).join(&name);
        let arguments = scan.arguments_for(&path.to_string_lossy());
        let strings = i18n::strings(self.language());
        let app = self.app.clone();
        let slots = Arc::clone(&self.scan_slots);
        tauri::async_runtime::spawn(async move {
            let Ok(_permit) = slots.acquire_owned().await else {
                return;
            };
            let title = match system::scan_file(&scan.program, &arguments, SCAN_TIMEOUT).await {
                Ok(true) => return,
                Ok(false) => strings.scan_warning,
                Err(error) => {
                    tracing::warn!(%error, program = %scan.program, "virus scan failed");
                    strings.scan_failed
                }
            };
            let _ = app.notification().builder().title(title).body(&name).show();
        });
    }

    fn power_off_now(&self) {
        let Some(engine) = self.engine.get().cloned() else {
            return;
        };
        tauri::async_runtime::spawn(async move {
            engine.shutdown().await;
            system::power_off();
        });
    }

    fn on_queue_finished(&self) {
        let Some(engine) = self.engine.get().cloned() else {
            return;
        };
        let mut settings = engine.settings();
        if !settings.shutdown_when_done {
            return;
        }
        // One-shot, like IDM: the option resets so the next session does not power off.
        settings.shutdown_when_done = false;
        tauri::async_runtime::spawn(async move {
            let _ = engine.update_settings(settings).await;
            engine.shutdown().await;
            system::power_off();
        });
    }
}

impl EventSink for TauriSink {
    /// Any window (main, information or progress) shows live data. Without one, no progress
    /// patches are even built.
    fn is_active(&self) -> bool {
        !self.app.webview_windows().is_empty()
    }

    fn progress(&self, patches: &[ProgressPatch]) {
        let _ = self.app.emit(PROGRESS_EVENT, patches);
    }

    fn lifecycle(&self, event: &LifecycleEvent) {
        if self.is_active() {
            let _ = self.app.emit(LIFECYCLE_EVENT, event);
        }
        match event {
            LifecycleEvent::Upserted(view) => {
                let strings = i18n::strings(self.language());
                let name = view.file_name.as_deref().unwrap_or(&view.url);
                match view.state {
                    // The tracks of a media download are announced once, as the combined file.
                    DownloadState::Completed if is_media_part(name) => {}
                    DownloadState::Completed => {
                        self.notify(strings.completed, name);
                        self.scan(view);
                        if self.after_done.run(&self.app, view) {
                            self.power_off_now();
                        }
                    }
                    DownloadState::Failed => self.notify(strings.failed, name),
                    _ => {}
                }
                let busy = self.engine.get().is_some_and(|engine| {
                    engine
                        .snapshot()
                        .iter()
                        .any(|v| v.state == DownloadState::Running)
                }) || view.state == DownloadState::Running;
                power::set_busy(&self.app, busy);
            }
            LifecycleEvent::Removed(id) => self.after_done.forget(*id),
            LifecycleEvent::QueueFinished => {
                power::set_busy(&self.app, false);
                self.on_queue_finished();
            }
        }
    }
}

/// `Title.part1.mp4`: one track of a media download (see `MediaService`).
fn is_media_part(name: &str) -> bool {
    let mut pieces = name.rsplit('.');
    let _extension = pieces.next();
    pieces.next().is_some_and(|piece| {
        piece
            .strip_prefix("part")
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::is_media_part;

    #[test]
    fn media_parts_are_recognized() {
        assert!(is_media_part("Clip.part1.mp4"));
        assert!(is_media_part("A.b.part12.m4a"));
        assert!(!is_media_part("Clip.mp4"));
        assert!(!is_media_part("Clip.part.mp4"));
        assert!(!is_media_part("part1"));
    }
}
