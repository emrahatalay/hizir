//! Bridges engine events to the webview, notifications and power management.

use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

use hizir_core::{
    app::Engine,
    domain::{DownloadState, Language, LifecycleEvent, ProgressPatch},
    ports::EventSink,
};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

use crate::{i18n, power, system};

pub const PROGRESS_EVENT: &str = "progress";
pub const LIFECYCLE_EVENT: &str = "lifecycle";

pub struct TauriSink {
    app: AppHandle,
    engine: OnceLock<Engine>,
    /// True while a webview exists. Without one, no progress patches are even built.
    window_open: AtomicBool,
    system_language: Language,
}

impl std::fmt::Debug for TauriSink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TauriSink")
            .field("window_open", &self.window_open)
            .finish_non_exhaustive()
    }
}

impl TauriSink {
    pub const fn new(app: AppHandle, system_language: Language) -> Self {
        Self {
            app,
            engine: OnceLock::new(),
            window_open: AtomicBool::new(false),
            system_language,
        }
    }

    pub fn attach(&self, engine: Engine) {
        let _ = self.engine.set(engine);
    }

    pub fn set_window_open(&self, open: bool) {
        self.window_open.store(open, Ordering::Release);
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
    fn is_active(&self) -> bool {
        self.window_open.load(Ordering::Acquire)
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
                    DownloadState::Completed => self.notify(strings.completed, name),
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
            LifecycleEvent::Removed(_) => {}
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
