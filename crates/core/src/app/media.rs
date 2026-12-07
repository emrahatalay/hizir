//! Media use cases: list the qualities of a stream or page, start the chosen one, and combine
//! separate tracks once every part has finished.
//!
//! A choice becomes ordinary engine downloads, so streams get the same parallel connections,
//! pause/resume and limits as files. When a plan has several streams (or needs a container
//! change) a [`MediaJob`] is stored; [`CompletionTap`] reports finished downloads and the job
//! runs the muxer, deletes the parts and points the first download at the combined file.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::mpsc;

use super::{Engine, task::sanitize};
use crate::{
    domain::{
        ChoiceNote, DownloadGroup, DownloadId, DownloadState, LifecycleEvent, MediaError,
        MediaInfo, MediaJob, MediaOption, MediaQuery, NewDownload, ProgressPatch, ResolvedMedia,
    },
    ports::{EventSink, MediaJobStore, MediaResolver, Muxer},
};

/// Resolved lists are reused when the user picks a quality (yt-dlp takes seconds).
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const CACHE_SIZE: usize = 16;

/// Called when combining a job fails; the parts stay on disk.
pub type FailureReport = Arc<dyn Fn(&MediaJob, &MediaError) + Send + Sync>;

pub struct MediaDeps {
    pub resolvers: Vec<Arc<dyn MediaResolver>>,
    pub muxer: Arc<dyn Muxer>,
    pub jobs: Arc<dyn MediaJobStore>,
    pub on_failure: FailureReport,
}

impl std::fmt::Debug for MediaDeps {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MediaDeps")
            .field("resolvers", &self.resolvers.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct MediaService {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    engine: Engine,
    deps: MediaDeps,
    cache: Mutex<HashMap<String, (Instant, Arc<ResolvedMedia>)>>,
    /// Jobs being combined right now, so repeated events do not start a second muxer.
    combining: Mutex<HashSet<i64>>,
}

impl MediaService {
    /// Starts listening for finished downloads (from [`CompletionTap`]) and finishes jobs
    /// whose parts completed while the app was closed.
    pub fn start(
        engine: Engine,
        deps: MediaDeps,
        mut finished: mpsc::UnboundedReceiver<DownloadId>,
    ) -> Self {
        let service = Self {
            inner: Arc::new(Inner {
                engine,
                deps,
                cache: Mutex::new(HashMap::new()),
                combining: Mutex::new(HashSet::new()),
            }),
        };
        let listener = service.clone();
        tokio::spawn(async move {
            listener.check_all_jobs().await;
            while let Some(id) = finished.recv().await {
                listener.on_finished(id).await;
            }
        });
        service
    }

    /// The quality list for the browser.
    pub async fn inspect(&self, query: &MediaQuery) -> Result<MediaInfo, MediaError> {
        let resolved = self.resolve(query, true).await?;
        let muxer_ready = self.inner.deps.muxer.available();
        let choices = resolved
            .options
            .iter()
            .map(|option| {
                let mut choice = option.choice.clone();
                // One stream that only wanted a container change is still usable as is.
                let blocked = option.plan.mux && option.plan.streams.len() > 1 && !muxer_ready;
                choice.available = !blocked;
                choice.note = blocked.then_some(ChoiceNote::NeedsFfmpeg);
                choice
            })
            .collect();
        Ok(MediaInfo {
            title: resolved.title.clone(),
            choices,
        })
    }

    /// Starts the chosen option; returns the downloads it created.
    pub async fn grab(
        &self,
        query: &MediaQuery,
        choice: &str,
    ) -> Result<Vec<DownloadId>, MediaError> {
        let resolved = self.resolve(query, false).await?;
        let option = resolved
            .options
            .iter()
            .find(|option| option.choice.id == choice)
            .ok_or(MediaError::UnknownChoice)?;
        let title = query.title.as_deref().unwrap_or(&resolved.title);
        self.start_option(title, option).await
    }

    async fn resolve(
        &self,
        query: &MediaQuery,
        fresh: bool,
    ) -> Result<Arc<ResolvedMedia>, MediaError> {
        let key = format!("{:?}|{}", query.kind, query.url);
        if !fresh && let Some(cached) = self.cached(&key) {
            return Ok(cached);
        }
        let handler = self
            .inner
            .deps
            .resolvers
            .iter()
            .find(|candidate| candidate.supports(query.kind))
            .ok_or_else(|| MediaError::Unsupported(format!("{:?}", query.kind)))?;
        let resolved = Arc::new(handler.resolve(query).await?);
        let mut cache = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        if cache.len() >= CACHE_SIZE
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(key, (Instant::now(), Arc::clone(&resolved)));
        Ok(resolved)
    }

    fn cached(&self, key: &str) -> Option<Arc<ResolvedMedia>> {
        let cache = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cache
            .get(key)
            .filter(|(at, _)| at.elapsed() < CACHE_TTL)
            .map(|(_, resolved)| Arc::clone(resolved))
    }

    async fn start_option(
        &self,
        title: &str,
        option: &MediaOption,
    ) -> Result<Vec<DownloadId>, MediaError> {
        let engine = &self.inner.engine;
        let plan = &option.plan;
        let base = base_name(title);
        let muxer_ready = self.inner.deps.muxer.available();
        let single = plan.streams.len() == 1;
        // Without ffmpeg a single stream is kept in its own container (e.g. `.ts`).
        let combine = plan.mux && (muxer_ready || !single);
        if plan.mux && !single && !muxer_ready {
            return Err(MediaError::ToolMissing("ffmpeg"));
        }
        if !combine {
            let stream = plan.streams.first().ok_or(MediaError::UnknownChoice)?;
            let extension = if plan.mux {
                &stream.extension
            } else {
                &plan.output_extension
            };
            let id = engine
                .add(NewDownload {
                    sources: vec![stream.url.clone()],
                    headers: stream.headers.clone(),
                    file_name: Some(format!("{base}.{extension}")),
                    ..NewDownload::default()
                })
                .await
                .map_err(|error| MediaError::Engine(error.to_string()))?;
            return Ok(vec![id]);
        }

        let output_name = format!("{base}.{}", plan.output_extension);
        let directory = engine.directory_for(&output_name);
        let group = DownloadGroup {
            key: group_key(),
            name: output_name.clone(),
            merge_error: None,
        };
        // Parts start paused so none can finish before its job is stored.
        let mut parts = Vec::with_capacity(plan.streams.len());
        for (index, stream) in plan.streams.iter().enumerate() {
            let added = engine
                .add(NewDownload {
                    sources: vec![stream.url.clone()],
                    headers: stream.headers.clone(),
                    directory: Some(directory.clone()),
                    file_name: Some(format!("{base}.part{}.{}", index + 1, stream.extension)),
                    start_paused: true,
                    group: Some(group.clone()),
                    ..NewDownload::default()
                })
                .await;
            match added {
                Ok(id) => parts.push(id),
                Err(error) => {
                    for id in parts {
                        let _ = engine.remove(id, true).await;
                    }
                    return Err(MediaError::Engine(error.to_string()));
                }
            }
        }
        let job = MediaJob {
            id: 0,
            parts: parts.clone(),
            directory,
            output_name,
            error: None,
        };
        self.inner
            .deps
            .jobs
            .insert_job(&job)
            .await
            .map_err(|error| MediaError::Engine(error.to_string()))?;
        for id in &parts {
            let _ = engine.resume(*id).await;
        }
        Ok(parts)
    }

    /// Manually retries combining a failed media job identified by any of its part downloads.
    pub async fn retry(&self, part_id: DownloadId) -> Result<(), MediaError> {
        let jobs = self
            .inner
            .deps
            .jobs
            .load_jobs()
            .await
            .map_err(|error| MediaError::Engine(error.to_string()))?;
        let job = jobs
            .into_iter()
            .find(|job| job.parts.contains(&part_id))
            .ok_or_else(|| MediaError::Engine("no media job waiting to combine".into()))?;
        self.try_combine(job, true).await
    }

    async fn on_finished(&self, id: DownloadId) {
        let Ok(jobs) = self.inner.deps.jobs.load_jobs().await else {
            return;
        };
        for job in jobs
            .into_iter()
            .filter(|job| job.error.is_none() && job.parts.contains(&id))
        {
            let _ = self.try_combine(job, false).await;
        }
    }

    async fn check_all_jobs(&self) {
        let Ok(jobs) = self.inner.deps.jobs.load_jobs().await else {
            return;
        };
        let muxer_ready = self.inner.deps.muxer.available();
        for job in jobs {
            // Skip previously failed jobs unless ffmpeg became available since the last run.
            if job.error.is_some() && !muxer_ready {
                continue;
            }
            let _ = self.try_combine(job, false).await;
        }
    }

    /// Combines the job if every part is complete; forgets it if a part was removed; keeps the
    /// job and records `merge_error` if combining fails so the user can retry without
    /// redownloading.
    async fn try_combine(&self, job: MediaJob, manual: bool) -> Result<(), MediaError> {
        let engine = &self.inner.engine;
        let mut inputs = Vec::with_capacity(job.parts.len());
        for id in &job.parts {
            match engine.view(*id).await {
                Ok(Some(view)) if view.state == DownloadState::Completed => {
                    // No group: this download already is the combined file.
                    let (Some(name), Some(_)) = (view.file_name, view.group) else {
                        return Ok(());
                    };
                    inputs.push(PathBuf::from(&view.directory).join(name));
                }
                // Still running, paused or failed: wait for the user or the next event.
                Ok(Some(_)) | Err(_) => return Ok(()),
                // A part was removed from the list: the job can never finish.
                Ok(None) => {
                    let _ = self.inner.deps.jobs.delete_job(job.id).await;
                    return Ok(());
                }
            }
        }
        if !self
            .inner
            .combining
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(job.id)
        {
            return Ok(());
        }
        // The job list may have been read before another call combined and deleted this job;
        // combining again would feed the combined file to the muxer as its own input.
        let still_waiting = self
            .inner
            .deps
            .jobs
            .load_jobs()
            .await
            .is_ok_and(|jobs| jobs.iter().any(|stored| stored.id == job.id));
        if !still_waiting {
            self.inner
                .combining
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&job.id);
            return Ok(());
        }
        if job.error.is_some() || manual {
            let _ = self.inner.deps.jobs.set_job_error(job.id, None).await;
            engine.set_group_error(&job.parts, None).await;
        }
        let result = self.combine(&job, &inputs).await;
        match &result {
            Ok(()) => {
                let _ = self.inner.deps.jobs.delete_job(job.id).await;
            }
            Err(error) => {
                let message = error.to_string();
                let _ = self
                    .inner
                    .deps
                    .jobs
                    .set_job_error(job.id, Some(&message))
                    .await;
                engine.set_group_error(&job.parts, Some(message)).await;
                if !manual {
                    (self.inner.deps.on_failure)(&job, error);
                }
            }
        }
        self.inner
            .combining
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&job.id);
        result
    }

    async fn combine(&self, job: &MediaJob, inputs: &[PathBuf]) -> Result<(), MediaError> {
        let engine = &self.inner.engine;
        let (output_name, size) = self
            .inner
            .deps
            .muxer
            .mux(inputs, &job.directory, &job.output_name)
            .await?;
        self.inner.deps.muxer.remove(inputs).await;
        let (first, rest) = job.parts.split_first().ok_or(MediaError::UnknownChoice)?;
        engine
            .adopt_output(*first, output_name, size)
            .await
            .map_err(|error| MediaError::Engine(error.to_string()))?;
        for id in rest {
            let _ = engine.remove(*id, false).await;
        }
        Ok(())
    }
}

/// Reports completed downloads to the [`MediaService`] and passes every event on.
pub struct CompletionTap {
    inner: Arc<dyn EventSink>,
    finished: mpsc::UnboundedSender<DownloadId>,
}

impl std::fmt::Debug for CompletionTap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompletionTap")
            .finish_non_exhaustive()
    }
}

impl CompletionTap {
    pub fn new(inner: Arc<dyn EventSink>) -> (Self, mpsc::UnboundedReceiver<DownloadId>) {
        let (finished, receiver) = mpsc::unbounded_channel();
        (Self { inner, finished }, receiver)
    }
}

impl EventSink for CompletionTap {
    fn is_active(&self) -> bool {
        self.inner.is_active()
    }

    fn progress(&self, patches: &[ProgressPatch]) {
        self.inner.progress(patches);
    }

    fn lifecycle(&self, event: &LifecycleEvent) {
        if let LifecycleEvent::Upserted(view) = event
            && view.state == DownloadState::Completed
            // Only parts trigger a merge; the combined file (no group) never does.
            && view
                .group
                .as_ref()
                .is_some_and(|group| group.merge_error.is_none())
        {
            let _ = self.finished.send(view.id);
        }
        self.inner.lifecycle(event);
    }
}

/// A file name from a page title: no reserved characters, bounded length.
/// Unique within this machine: wall-clock nanoseconds plus a process counter.
fn group_key() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!(
        "media-{nanos:x}-{}",
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn base_name(title: &str) -> String {
    let cleaned = sanitize(title.trim());
    let trimmed: String = cleaned.chars().take(150).collect();
    let trimmed = trimmed.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "media".into()
    } else {
        sanitize(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_name_is_safe_and_bounded() {
        assert_eq!(base_name("  A/B: c?  "), "A_B_ c_");
        assert_eq!(base_name("..."), "download");
        assert_eq!(base_name(&"x".repeat(300)).chars().count(), 150);
    }
}
