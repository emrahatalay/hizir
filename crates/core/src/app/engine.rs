//! The engine: public API for the UI, owner of all downloads and the queue.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU16, AtomicU64, Ordering},
    },
};

use tokio::{sync::Notify, task::JoinHandle};
use tokio_util::sync::CancellationToken;

use super::{
    adaptive::AdaptiveController,
    hosts::HostLimiter,
    metrics::SpeedMeter,
    quota::{self, QuotaMeter},
    registry::FetcherRegistry,
    scheduler,
    task::{self, Outcome, TaskResult, TaskShared, file_name_from_url, sanitize},
    tick,
};
use crate::{
    domain::{
        Category, Checkpoint, Connections, DownloadDetails, DownloadEvent, DownloadId,
        DownloadPreview, DownloadRecord, DownloadState, DownloadView, EngineError, Header,
        Language, LifecycleEvent, NewDownload, Phase, QuotaStatus, SegmentView, Settings,
        SourceRequest, UNBOUNDED, Validator,
    },
    ports::{
        Clock, CredentialStore, DigestFactory, EventSink, RateLimiter, RateLimiterFactory,
        StateStore, Storage,
    },
};

/// Everything the engine needs from the outside, wired by the composition root.
pub struct EngineDeps {
    pub fetchers: FetcherRegistry,
    pub storage: Arc<dyn Storage>,
    pub store: Arc<dyn StateStore>,
    pub credentials: Arc<dyn CredentialStore>,
    pub events: Arc<dyn EventSink>,
    pub clock: Arc<dyn Clock>,
    pub limiters: Arc<dyn RateLimiterFactory>,
    pub digests: Arc<dyn DigestFactory>,
    /// Language used when the settings say "follow the system".
    pub system_language: Language,
}

impl std::fmt::Debug for EngineDeps {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EngineDeps")
            .field("fetchers", &self.fetchers)
            .finish_non_exhaustive()
    }
}

/// Why a running task is being stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopIntent {
    Pause,
    Cancel,
    Requeue,
    Remove { delete_file: bool },
    Shutdown,
}

pub(crate) struct Run {
    cancel: CancellationToken,
    pub shared: Arc<TaskShared>,
    limiter: Arc<dyn RateLimiter>,
    intent: Option<StopIntent>,
    pub meter: SpeedMeter,
    /// Bytes already counted towards the hourly quota.
    pub counted: u64,
    pub adaptive: Option<AdaptiveController>,
    /// Last values sent to the UI, for diffing.
    pub sent: tick::Sent,
    handle: Option<JoinHandle<()>>,
}

pub(crate) struct Entry {
    pub record: DownloadRecord,
    pub run: Option<Run>,
}

pub(crate) struct State {
    pub entries: BTreeMap<DownloadId, Entry>,
    pub settings: Settings,
    pub sink_was_active: bool,
    pub quota: QuotaMeter,
    queue_busy: bool,
    shutting_down: bool,
}

pub(crate) struct Inner {
    pub deps: EngineDeps,
    state: Mutex<State>,
    /// Serializes database writes so an older snapshot never overwrites a newer one.
    persist_lock: tokio::sync::Mutex<()>,
    pending_checkpoints: Mutex<Vec<Checkpoint>>,
    pub wake: Notify,
    pub shutdown: CancellationToken,
    tick_handle: Mutex<Option<JoinHandle<()>>>,
    pub global_limiter: Arc<dyn RateLimiter>,
    pub hosts: Arc<HostLimiter>,
}

/// Handle to the running engine. Cheap to clone.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Engine").finish_non_exhaustive()
    }
}

impl Engine {
    /// Loads settings and unfinished downloads, then starts the queue. Must run inside Tokio.
    pub async fn start(deps: EngineDeps, defaults: Settings) -> Result<Self, EngineError> {
        let mut settings = deps
            .store
            .load_settings()
            .await?
            .unwrap_or_else(|| defaults.clone());
        if settings.download_dir.as_os_str().is_empty() {
            settings.download_dir = defaults.download_dir;
        }
        let mut settings = settings.normalized();
        let migrated_passwords = migrate_plaintext_logins(&mut settings, &*deps.credentials);
        if migrated_passwords {
            let _ = deps.store.save_settings(&settings).await;
        }
        let mut entries = BTreeMap::new();
        for mut record in deps.store.load_unfinished().await? {
            // A download that was running when the process died resumes from its checkpoint.
            if record.state == DownloadState::Running {
                record.state = DownloadState::Queued;
            }
            entries.insert(record.id, Entry { record, run: None });
        }
        migrate_partial_files(&deps, entries.values().map(|entry| &entry.record)).await;
        let global_limiter = deps.limiters.create(settings.global_speed_limit);
        let hosts = Arc::new(HostLimiter::new(usize::from(settings.max_per_host)));
        let inner = Arc::new(Inner {
            deps,
            state: Mutex::new(State {
                entries,
                settings,
                sink_was_active: false,
                quota: QuotaMeter::default(),
                queue_busy: false,
                shutting_down: false,
            }),
            persist_lock: tokio::sync::Mutex::new(()),
            pending_checkpoints: Mutex::new(Vec::new()),
            wake: Notify::new(),
            shutdown: CancellationToken::new(),
            tick_handle: Mutex::new(None),
            global_limiter,
            hosts,
        });
        let tick_task = tokio::spawn(tick::run(Arc::clone(&inner)));
        *inner
            .tick_handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(tick_task);
        inner.schedule().await;
        Ok(Self { inner })
    }

    pub async fn add(&self, new: NewDownload) -> Result<DownloadId, EngineError> {
        let record = self.inner.new_record(new)?;
        let id = self.inner.deps.store.insert(&record).await?;
        let record = DownloadRecord { id, ..record };
        self.inner.emit(&LifecycleEvent::Upserted(record.view()));
        self.inner
            .lock()
            .entries
            .insert(id, Entry { record, run: None });
        self.inner.schedule().await;
        Ok(id)
    }

    /// Asks the server about a download without adding it: final name, size, range support
    /// and the folder it would be saved to.
    pub async fn preview(&self, new: &NewDownload) -> Result<DownloadPreview, EngineError> {
        let primary = new
            .sources
            .first()
            .ok_or_else(|| EngineError::InvalidInput("at least one URL is required".into()))?;
        let fetcher = self
            .inner
            .deps
            .fetchers
            .find(primary)
            .ok_or_else(|| EngineError::InvalidInput(format!("unsupported URL: {primary}")))?;
        let meta = fetcher
            .probe(&SourceRequest {
                url: primary.clone(),
                headers: self.inner.headers_for(primary, &new.headers),
            })
            .await
            .map_err(|error| EngineError::InvalidInput(error.to_string()))?;
        let file_name = sanitize(
            &new.file_name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .or(meta.file_name)
                .unwrap_or_else(|| file_name_from_url(&meta.effective_url)),
        );
        let directory = new.directory.clone().unwrap_or_else(|| {
            self.inner
                .directory_for(&self.inner.settings(), &file_name, primary.host_str())
        });
        Ok(DownloadPreview {
            file_name,
            size: meta.size,
            resumable: meta.accepts_ranges,
            directory,
        })
    }

    pub async fn pause(&self, id: DownloadId) -> Result<(), EngineError> {
        if self.inner.stop(id, StopIntent::Pause)? {
            return Ok(());
        }
        self.inner.transition(id, DownloadEvent::Pause).await
    }

    pub async fn resume(&self, id: DownloadId) -> Result<(), EngineError> {
        self.inner.transition(id, DownloadEvent::Resume).await?;
        self.inner.schedule().await;
        Ok(())
    }

    /// Discards progress and downloads again (e.g. after the source changed).
    pub async fn restart(&self, id: DownloadId) -> Result<(), EngineError> {
        let partial = {
            let mut state = self.inner.lock();
            let entry = state
                .entries
                .get_mut(&id)
                .ok_or(EngineError::NotFound(id))?;
            if entry.run.is_some() {
                return Err(EngineError::InvalidInput("download is running".into()));
            }
            entry.record.state = entry.record.state.apply(DownloadEvent::Restart)?;
            let partial = entry.record.partial_path();
            entry.record.reset_progress();
            entry.record.file_name = None;
            partial
        };
        self.inner.remove_file(partial).await;
        self.inner.persist(id).await;
        self.inner.schedule().await;
        Ok(())
    }

    /// Stops the download and deletes the partial file; the record stays in history.
    pub async fn cancel(&self, id: DownloadId) -> Result<(), EngineError> {
        if self.inner.stop(id, StopIntent::Cancel)? {
            return Ok(());
        }
        self.inner.transition(id, DownloadEvent::Cancel).await?;
        let partial = self
            .inner
            .lock()
            .entries
            .remove(&id)
            .and_then(|entry| entry.record.partial_path());
        self.inner.remove_file(partial).await;
        Ok(())
    }

    /// Removes the download from the list, optionally deleting its file.
    pub async fn remove(&self, id: DownloadId, delete_file: bool) -> Result<(), EngineError> {
        if self.inner.stop(id, StopIntent::Remove { delete_file })? {
            return Ok(());
        }
        let in_memory = self
            .inner
            .lock()
            .entries
            .remove(&id)
            .map(|entry| entry.record);
        let record = match in_memory {
            Some(record) => Some(record),
            None => self.inner.deps.store.load(id).await?,
        };
        let record = record.ok_or(EngineError::NotFound(id))?;
        self.inner.deps.store.delete(id).await?;
        if delete_file {
            self.inner
                .remove_record_files(&record, record.state == DownloadState::Completed)
                .await;
        }
        self.inner.emit(&LifecycleEvent::Removed(id));
        self.inner.schedule().await;
        Ok(())
    }

    /// Moves a download to another queue (0 = main) and lets the queues re-decide.
    pub async fn set_queue(&self, id: DownloadId, queue: u32) -> Result<(), EngineError> {
        {
            let mut state = self.inner.lock();
            let entry = state
                .entries
                .get_mut(&id)
                .ok_or(EngineError::NotFound(id))?;
            entry.record.queue = queue;
        }
        self.inner.persist(id).await;
        self.inner.schedule().await;
        Ok(())
    }

    pub async fn set_speed_limit(
        &self,
        id: DownloadId,
        limit: Option<u64>,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.inner.lock();
            let entry = state
                .entries
                .get_mut(&id)
                .ok_or(EngineError::NotFound(id))?;
            entry.record.speed_limit = limit;
            if let Some(run) = &entry.run {
                run.limiter.set_rate(limit);
            }
        }
        self.inner.persist(id).await;
        Ok(())
    }

    /// Unfinished downloads with live progress (finished ones are paged from the store).
    pub fn snapshot(&self) -> Vec<DownloadView> {
        let state = self.inner.lock();
        state
            .entries
            .values()
            .map(|entry| {
                let mut view = entry.record.view();
                if let Some(run) = &entry.run {
                    view.downloaded = run.shared.downloaded.load(Ordering::Relaxed);
                }
                view
            })
            .collect()
    }

    pub async fn finished(
        &self,
        before: Option<DownloadId>,
        limit: u32,
    ) -> Result<Vec<DownloadView>, EngineError> {
        Ok(self.inner.deps.store.page_finished(before, limit).await?)
    }

    pub fn settings(&self) -> Settings {
        self.inner.settings()
    }

    /// Resolves request headers for `url`, injecting any matching site login from the OS
    /// credential store.
    pub fn headers_for(&self, url: &url::Url, headers: &[Header]) -> Vec<Header> {
        self.inner.headers_for(url, headers)
    }

    /// The current view of one download, finished ones included.
    pub async fn view(&self, id: DownloadId) -> Result<Option<DownloadView>, EngineError> {
        let live = self.inner.lock().entries.get(&id).map(|entry| {
            let mut view = entry.record.view();
            if let Some(run) = &entry.run {
                view.downloaded = run.shared.downloaded.load(Ordering::Relaxed);
            }
            view
        });
        match live {
            Some(view) => Ok(Some(view)),
            None => Ok(self
                .inner
                .deps
                .store
                .load(id)
                .await?
                .map(|record| record.view())),
        }
    }

    /// How much of the hourly quota is used.
    pub fn quota(&self) -> QuotaStatus {
        let mut state = self.inner.lock();
        let limit = state.settings.hourly_quota;
        let now = self.inner.deps.clock.now();
        state.quota.status(now, limit)
    }

    /// What each connection is doing and which parts are still missing, for the progress
    /// window. `None` for downloads that are not in memory (finished ones are not).
    pub fn details(&self, id: DownloadId) -> Option<DownloadDetails> {
        let state = self.inner.lock();
        let entry = state.entries.get(&id)?;
        let record = &entry.record;
        let mut details = DownloadDetails {
            id,
            phase: Phase::Idle,
            attempt: 0,
            max_retries: state.settings.max_retries,
            size: record.size,
            speed_limit: record.speed_limit,
            segments: Vec::new(),
            connections: Vec::new(),
        };
        match &entry.run {
            Some(run) => {
                (details.phase, details.attempt) = run.shared.phase();
                details.connections = run.shared.connections();
                details.segments = run.shared.segments().unwrap_or_default();
            }
            None => {
                details.segments = record
                    .remaining
                    .iter()
                    .filter(|range| !range.is_empty() && range.end != UNBOUNDED)
                    .map(|range| SegmentView {
                        start: range.start,
                        head: range.start,
                        end: range.end,
                        active: false,
                    })
                    .collect();
            }
        }
        if record.size.is_none() {
            details.segments.clear();
        }
        Some(details)
    }

    /// The folder a file of this name goes to with the current settings (category subfolder).
    pub fn directory_for(&self, file_name: &str) -> PathBuf {
        self.inner
            .directory_for(&self.inner.settings(), file_name, None)
    }

    /// Points a completed download at a different file in its folder (the combined output
    /// of a media job), so the list shows the final file.
    pub async fn adopt_output(
        &self,
        id: DownloadId,
        file_name: String,
        size: u64,
    ) -> Result<(), EngineError> {
        if self.inner.lock().entries.contains_key(&id) {
            return Err(EngineError::InvalidInput("download is not finished".into()));
        }
        let mut record = self
            .inner
            .deps
            .store
            .load(id)
            .await?
            .ok_or(EngineError::NotFound(id))?;
        record.file_name = Some(file_name);
        record.size = Some(size);
        record.downloaded = size;
        // The parts became one file: it is shown as an ordinary download from now on.
        record.group = None;
        self.inner.deps.store.update(&record).await?;
        self.inner.emit(&LifecycleEvent::Upserted(record.view()));
        Ok(())
    }

    /// Records or clears a media-combine error on completed group parts so the UI can display
    /// the failure and offer a manual retry.
    pub async fn set_group_error(&self, ids: &[DownloadId], error: Option<String>) {
        let _order = self.inner.persist_lock.lock().await;
        for id in ids {
            let Ok(Some(mut record)) = self.inner.deps.store.load(*id).await else {
                continue;
            };
            let Some(group) = record.group.as_mut() else {
                continue;
            };
            group.merge_error.clone_from(&error);
            if self.inner.deps.store.update(&record).await.is_ok() {
                self.inner.emit(&LifecycleEvent::Upserted(record.view()));
            }
        }
    }

    pub async fn update_settings(&self, settings: Settings) -> Result<Settings, EngineError> {
        let mut settings = settings.normalized();
        let previous_logins = self.inner.lock().settings.site_logins.clone();
        sync_site_logins(
            &previous_logins,
            &mut settings,
            &*self.inner.deps.credentials,
        )
        .map_err(EngineError::InvalidInput)?;
        self.inner.deps.store.save_settings(&settings).await?;
        {
            let mut state = self.inner.lock();
            let now = self.inner.deps.clock.now();
            let exhausted = state.quota.exhausted(now, settings.hourly_quota);
            state.quota.crawling = exhausted;
            self.inner.global_limiter.set_rate(quota::effective_rate(
                settings.global_speed_limit,
                exhausted,
            ));
            self.inner
                .hosts
                .set_limit(usize::from(settings.max_per_host));
            state.settings = settings.clone();
        }
        self.inner.schedule().await;
        Ok(settings)
    }

    /// Stops every task with a final checkpoint; running downloads resume on next start.
    pub async fn shutdown(&self) {
        self.inner.shutdown.cancel();
        let handles: Vec<JoinHandle<()>> = {
            let mut state = self.inner.lock();
            state.shutting_down = true;
            state
                .entries
                .values_mut()
                .filter_map(|entry| entry.run.as_mut())
                .filter_map(|run| {
                    run.intent = Some(StopIntent::Shutdown);
                    run.cancel.cancel();
                    run.handle.take()
                })
                .collect()
        };
        self.inner.wake.notify_waiters();
        for handle in handles {
            let _ = handle.await;
        }
        let tick_handle = self
            .inner
            .tick_handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(tick_handle) = tick_handle {
            let _ = tick_handle.await;
        }
        self.inner.flush_checkpoints().await;
        self.inner.deps.store.close().await;
    }
}

impl Inner {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    pub(crate) fn headers_for(&self, url: &url::Url, headers: &[Header]) -> Vec<Header> {
        let settings = self.settings();
        settings.headers_for_with(url, headers, |host, username| {
            self.deps.credentials.get(host, username)
        })
    }

    pub(crate) fn emit(&self, event: &LifecycleEvent) {
        self.deps.events.lifecycle(event);
    }

    fn language(&self, settings: &Settings) -> Language {
        settings.language.unwrap_or(self.deps.system_language)
    }

    /// Custom categories first (their own folder, or a subfolder named after them), then the
    /// built-in file type subfolders.
    fn directory_for(&self, settings: &Settings, file_name: &str, host: Option<&str>) -> PathBuf {
        let mut directory = PathBuf::from(&settings.download_dir);
        if let Some(category) = settings.custom_category(file_name, host) {
            return match &category.directory {
                Some(own) if !own.as_os_str().is_empty() => own.clone(),
                _ if settings.categorize => directory.join(sanitize(&category.name)),
                _ => directory,
            };
        }
        if settings.categorize {
            directory
                .push(Category::from_file_name(file_name).folder_name(self.language(settings)));
        }
        directory
    }

    fn new_record(&self, new: NewDownload) -> Result<DownloadRecord, EngineError> {
        let primary = new
            .sources
            .first()
            .ok_or_else(|| EngineError::InvalidInput("at least one URL is required".into()))?;
        if self.deps.fetchers.find(primary).is_none() {
            return Err(EngineError::InvalidInput(format!(
                "unsupported URL: {primary}"
            )));
        }
        let settings = self.settings();
        let file_name = new.file_name.as_deref().map(sanitize);
        let directory = new.directory.unwrap_or_else(|| {
            let name = file_name
                .clone()
                .unwrap_or_else(|| file_name_from_url(primary));
            self.directory_for(&settings, &name, primary.host_str())
        });
        let state = if new.start_paused {
            DownloadState::Paused
        } else {
            DownloadState::Queued
        };
        Ok(DownloadRecord {
            id: DownloadId(0),
            sources: new.sources,
            headers: new.headers,
            directory,
            file_name,
            state,
            error: None,
            size: None,
            accepts_ranges: false,
            validator: Validator::default(),
            downloaded: 0,
            remaining: Vec::new(),
            connections: new.connections,
            speed_limit: new.speed_limit,
            checksum: new.checksum,
            created_at: self.deps.clock.unix_seconds(),
            finished_at: None,
            group: new.group,
            queue: new.queue,
        })
    }

    /// Applies a state event to an idle download, persists and notifies.
    async fn transition(&self, id: DownloadId, event: DownloadEvent) -> Result<(), EngineError> {
        {
            let mut state = self.lock();
            let entry = state
                .entries
                .get_mut(&id)
                .ok_or(EngineError::NotFound(id))?;
            entry.record.state = entry.record.state.apply(event)?;
            if matches!(event, DownloadEvent::Resume) {
                entry.record.error = None;
            }
            if entry.record.state.is_finished() {
                entry.record.finished_at = Some(self.deps.clock.unix_seconds());
            }
        }
        self.persist(id).await;
        Ok(())
    }

    /// Asks a running task to stop. Returns false if the download is not running.
    fn stop(&self, id: DownloadId, intent: StopIntent) -> Result<bool, EngineError> {
        let mut state = self.lock();
        let entry = state.entries.get_mut(&id);
        let Some(entry) = entry else {
            return if matches!(intent, StopIntent::Remove { .. }) {
                Ok(false)
            } else {
                Err(EngineError::NotFound(id))
            };
        };
        let Some(run) = &mut entry.run else {
            return Ok(false);
        };
        run.intent = Some(intent);
        run.cancel.cancel();
        Ok(true)
    }

    /// Writes the current in-memory record and tells the UI.
    async fn persist(&self, id: DownloadId) {
        let _order = self.persist_lock.lock().await;
        let Some((record, view)) = self.lock().entries.get(&id).map(|entry| {
            let mut view = entry.record.view();
            if let Some(run) = &entry.run {
                view.downloaded = run.shared.downloaded.load(Ordering::Relaxed);
            }
            (entry.record.clone(), view)
        }) else {
            return;
        };
        // Store adapters log their own failures; the next update writes the full row again.
        let _ = self.deps.store.update(&record).await;
        self.emit(&LifecycleEvent::Upserted(view));
    }

    async fn remove_file(&self, path: Option<PathBuf>) {
        let Some(path) = path else { return };
        let storage = Arc::clone(&self.deps.storage);
        let _ = tokio::task::spawn_blocking(move || storage.remove(&path)).await;
    }

    async fn remove_record_files(&self, record: &DownloadRecord, completed: bool) {
        self.remove_file(record.partial_path()).await;
        if completed {
            self.remove_file(record.target_path()).await;
        }
    }

    /// Called by a task once the file exists and the name and size are known.
    pub(crate) async fn on_prepared(&self, prepared: &DownloadRecord) {
        if let Some(entry) = self.lock().entries.get_mut(&prepared.id) {
            let record = &mut entry.record;
            record.file_name.clone_from(&prepared.file_name);
            record.size = prepared.size;
            record.accepts_ranges = prepared.accepts_ranges;
            record.validator = prepared.validator.clone();
            record.remaining.clone_from(&prepared.remaining);
            record.downloaded = prepared.downloaded;
        }
        self.persist(prepared.id).await;
    }

    pub(crate) fn queue_checkpoint(&self, checkpoint: Checkpoint) {
        self.pending_checkpoints
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(checkpoint);
    }

    /// Writes every queued checkpoint in one transaction.
    pub(crate) async fn flush_checkpoints(&self) {
        let _order = self.persist_lock.lock().await;
        let batch: Vec<Checkpoint> = std::mem::take(
            &mut *self
                .pending_checkpoints
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        if batch.is_empty() {
            return;
        }
        {
            let mut state = self.lock();
            for checkpoint in &batch {
                if let Some(entry) = state.entries.get_mut(&checkpoint.id) {
                    entry.record.downloaded = checkpoint.downloaded;
                    entry.record.remaining.clone_from(&checkpoint.remaining);
                }
            }
        }
        // A failed checkpoint is retried implicitly by the next one, which carries full state.
        let _ = self.deps.store.checkpoint(&batch).await;
    }

    /// Starts queued downloads into free slots and requeues running ones outside the window.
    pub(crate) async fn schedule(self: &Arc<Self>) {
        let mut started = Vec::new();
        {
            let mut state = self.lock();
            if state.shutting_down {
                return;
            }
            let queued: Vec<(DownloadId, u32)> = state
                .entries
                .values()
                .filter(|entry| entry.record.state == DownloadState::Queued && entry.run.is_none())
                .map(|entry| (entry.record.id, entry.record.queue))
                .collect();
            let running: Vec<(DownloadId, u32)> = state
                .entries
                .values()
                .filter(|entry| entry.run.as_ref().is_some_and(|run| run.intent.is_none()))
                .map(|entry| (entry.record.id, entry.record.queue))
                .collect();
            let decision = scheduler::decide_queues(
                &scheduler::QueueSpec::all(&state.settings),
                &queued,
                &running,
                self.deps.clock.local_minute_of_day(),
                self.deps.clock.local_weekday(),
            );
            for id in &decision.requeue {
                if let Some(run) = state
                    .entries
                    .get_mut(id)
                    .and_then(|entry| entry.run.as_mut())
                {
                    run.intent = Some(StopIntent::Requeue);
                    run.cancel.cancel();
                }
            }
            for id in decision.start {
                if self.start_locked(&mut state, id) {
                    started.push(id);
                }
            }
            if started.is_empty() && queued.is_empty() && running.is_empty() {
                if std::mem::take(&mut state.queue_busy) {
                    drop(state);
                    self.emit(&LifecycleEvent::QueueFinished);
                }
            } else {
                state.queue_busy = true;
            }
        }
        for id in started {
            self.persist(id).await;
        }
    }

    fn start_locked(self: &Arc<Self>, state: &mut State, id: DownloadId) -> bool {
        let max_connections = u16::from(state.settings.max_connections);
        let default_connections = state.settings.connections;
        let Some(entry) = state.entries.get_mut(&id) else {
            return false;
        };
        let Ok(next) = entry.record.state.apply(DownloadEvent::Start) else {
            return false;
        };
        entry.record.state = next;
        entry.record.error = None;

        let (desired, adaptive) = match entry.record.connections.unwrap_or(default_connections) {
            Connections::Adaptive => {
                let controller = AdaptiveController::new(max_connections);
                (controller.target(), Some(controller))
            }
            Connections::Fixed(count) => (u16::from(count.clamp(1, 32)), None),
        };
        let shared = Arc::new(TaskShared {
            desired: AtomicU16::new(desired),
            downloaded: Arc::new(AtomicU64::new(entry.record.downloaded)),
            ..TaskShared::default()
        });
        let cancel = CancellationToken::new();
        let limiter = self.deps.limiters.create(entry.record.speed_limit);
        let handle = tokio::spawn({
            let inner = Arc::clone(self);
            let record = entry.record.clone();
            let cancel = cancel.clone();
            let shared = Arc::clone(&shared);
            let limiter = Arc::clone(&limiter);
            async move {
                let result = task::run(Arc::clone(&inner), record, cancel, shared, limiter).await;
                inner.finish(result).await;
            }
        });
        let counted = shared.downloaded.load(Ordering::Relaxed);
        entry.run = Some(Run {
            cancel,
            shared,
            limiter,
            intent: None,
            meter: SpeedMeter::default(),
            counted,
            adaptive,
            sent: tick::Sent::default(),
            handle: Some(handle),
        });
        self.wake.notify_one();
        true
    }

    /// Applies a finished task's result according to why it stopped.
    async fn finish(self: &Arc<Self>, result: TaskResult) {
        let TaskResult {
            record: final_record,
            outcome,
        } = result;
        let id = final_record.id;
        let guard = self.persist_lock.lock().await;
        self.pending_checkpoints
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|checkpoint| checkpoint.id != id);
        let Some((record, intent)) = self.apply_result(final_record, &outcome) else {
            return;
        };
        let finalized = matches!(outcome, Outcome::Completed);
        if let Some(StopIntent::Remove { delete_file }) = intent {
            let _ = self.deps.store.delete(id).await;
            if delete_file {
                self.remove_record_files(&record, finalized).await;
            }
            self.emit(&LifecycleEvent::Removed(id));
        } else {
            if record.state == DownloadState::Cancelled {
                self.remove_record_files(&record, finalized).await;
            }
            let _ = self.deps.store.update(&record).await;
            self.emit(&LifecycleEvent::Upserted(record.view()));
        }
        drop(guard);
        self.schedule().await;
    }

    /// Updates the in-memory entry; finished downloads leave memory (history lives in SQLite).
    fn apply_result(
        &self,
        final_record: DownloadRecord,
        outcome: &Outcome,
    ) -> Option<(DownloadRecord, Option<StopIntent>)> {
        let id = final_record.id;
        let mut state = self.lock();
        let entry = state.entries.get_mut(&id)?;
        let intent = entry.run.take().and_then(|run| run.intent);
        let record = &mut entry.record;
        record.file_name = final_record.file_name;
        record.size = final_record.size;
        record.accepts_ranges = final_record.accepts_ranges;
        record.validator = final_record.validator;
        record.downloaded = final_record.downloaded;
        record.remaining = final_record.remaining;
        let event = match (outcome, intent) {
            (_, Some(StopIntent::Remove { .. })) => None,
            (Outcome::Completed, _) => Some(DownloadEvent::Complete),
            // Stopped without an intent cannot happen; park it rather than lose it.
            (_, Some(StopIntent::Pause)) | (Outcome::Stopped, None) => Some(DownloadEvent::Pause),
            (_, Some(StopIntent::Cancel)) => Some(DownloadEvent::Cancel),
            (_, Some(StopIntent::Requeue | StopIntent::Shutdown)) => Some(DownloadEvent::Requeue),
            (Outcome::Failed(reason), None) => {
                record.error = Some(reason.clone());
                Some(DownloadEvent::Fail)
            }
        };
        if let Some(event) = event {
            record.state = record.state.apply(event).unwrap_or(record.state);
        }
        if record.state.is_finished() {
            record.finished_at = Some(self.deps.clock.unix_seconds());
        }
        let snapshot = record.clone();
        if snapshot.state.is_finished() || event.is_none() {
            state.entries.remove(&id);
        }
        Some((snapshot, intent))
    }
}

/// Moves any pre-existing plaintext passwords out of `Settings` into the credential store on
/// startup; returns `true` when `settings` was scrubbed and should be re-saved. Logins without a
/// plaintext password keep their stored `has_password`, so the keychain is not read at startup
/// (an unsigned app would otherwise be asked for keychain access after every update).
fn migrate_plaintext_logins(settings: &mut Settings, credentials: &dyn CredentialStore) -> bool {
    let mut scrubbed = false;
    for login in &mut settings.site_logins {
        let host = login.normalized_host();
        if host.is_empty() || login.password.is_empty() {
            continue;
        }
        if credentials
            .set(&host, login.username.trim(), &login.password)
            .is_ok()
        {
            login.password.clear();
            login.has_password = true;
            scrubbed = true;
        }
    }
    scrubbed
}

/// Stores new/updated passwords in `credentials`, scrubs them from `settings` before SQLite
/// persistence, and deletes credentials of removed site logins. `has_password` comes from the
/// previous settings, never from the UI, and the keychain is not read.
fn sync_site_logins(
    previous: &[crate::domain::SiteLogin],
    settings: &mut Settings,
    credentials: &dyn CredentialStore,
) -> Result<(), String> {
    let same = |a: &crate::domain::SiteLogin, b: &crate::domain::SiteLogin| {
        a.normalized_host() == b.normalized_host() && a.username.trim() == b.username.trim()
    };
    settings
        .site_logins
        .retain(|login| !login.normalized_host().is_empty());
    for login in &mut settings.site_logins {
        let host = login.normalized_host();
        let username = login.username.trim().to_owned();
        login.host.clone_from(&host);
        login.username.clone_from(&username);
        if login.password.is_empty() {
            login.has_password = previous
                .iter()
                .any(|old| old.has_password && same(old, login));
        } else {
            credentials.set(&host, &username, &login.password)?;
            login.password.clear();
            login.has_password = true;
        }
    }
    for old in previous {
        let kept = settings
            .site_logins
            .iter()
            .any(|current| same(current, old));
        if !kept && !old.normalized_host().is_empty() {
            credentials.delete(&old.normalized_host(), old.username.trim());
        }
    }
    Ok(())
}

const PARTIALS_MIGRATED: &str = "partial_files_v1";

/// Before 0.1.7 unfinished downloads were written under their final name. Once, on the first
/// start of a version with `.hizir` partial files, those files are renamed so they resume. It
/// runs only once (a stored flag), so a same-named file that appears later is never mistaken
/// for a partial download and touched.
async fn migrate_partial_files<'a>(
    deps: &EngineDeps,
    records: impl Iterator<Item = &'a DownloadRecord>,
) {
    if deps
        .store
        .load_flag(PARTIALS_MIGRATED)
        .await
        .unwrap_or(true)
    {
        return;
    }
    let moves: Vec<_> = records
        .filter(|record| record.has_progress())
        .filter_map(|record| Some((record.target_path()?, record.partial_path()?)))
        .collect();
    let storage = Arc::clone(&deps.storage);
    let _ = tokio::task::spawn_blocking(move || {
        for (legacy, partial) in moves {
            // A file that cannot be renamed simply downloads again from the start.
            if !storage.exists(&partial) && storage.exists(&legacy) {
                let _ = storage.rename(&legacy, &partial);
            }
        }
    })
    .await;
    let _ = deps.store.save_flag(PARTIALS_MIGRATED).await;
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, sync::Mutex};

    use super::*;
    use crate::domain::SiteLogin;

    #[derive(Default)]
    struct Keys(Mutex<HashMap<(String, String), String>>);

    impl CredentialStore for Keys {
        fn get(&self, _: &str, _: &str) -> Option<String> {
            panic!("the keychain must not be read when settings are saved");
        }
        fn set(&self, host: &str, user: &str, password: &str) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .insert((host.into(), user.into()), password.into());
            Ok(())
        }
        fn delete(&self, host: &str, user: &str) {
            self.0.lock().unwrap().remove(&(host.into(), user.into()));
        }
    }

    fn login(host: &str, password: &str, has_password: bool) -> SiteLogin {
        SiteLogin {
            host: host.into(),
            username: "u".into(),
            password: password.into(),
            has_password,
        }
    }

    #[test]
    fn saving_logins_stores_new_passwords_and_keeps_the_saved_flag() {
        let keys = Keys::default();
        let previous = [login("a.com", "", true), login("gone.com", "", true)];
        keys.set("gone.com", "u", "old").unwrap();
        let mut settings = Settings {
            // The UI cannot claim a password exists for a new site.
            site_logins: vec![
                login("A.com ", "", false),
                login("b.com", "secret", false),
                login("c.com", "", true),
            ],
            ..Settings::default()
        };
        sync_site_logins(&previous, &mut settings, &keys).unwrap();
        let flags: Vec<_> = settings
            .site_logins
            .iter()
            .map(|login| {
                (
                    login.host.as_str(),
                    login.has_password,
                    login.password.is_empty(),
                )
            })
            .collect();
        assert_eq!(
            flags,
            [
                ("a.com", true, true),
                ("b.com", true, true),
                ("c.com", false, true)
            ]
        );
        let stored = keys.0.lock().unwrap();
        assert_eq!(
            stored
                .get(&("b.com".into(), "u".into()))
                .map(String::as_str),
            Some("secret")
        );
        assert!(!stored.contains_key(&("gone.com".into(), "u".into())));
    }
}
