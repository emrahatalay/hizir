//! Shared harness: a real engine with real adapters against the local test server.

#![allow(dead_code)] // each test file uses a different subset

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use hizir_core::{
    app::{Engine, EngineDeps, FetcherRegistry},
    domain::{
        Connections, DownloadId, DownloadState, DownloadView, Language, LifecycleEvent,
        NewDownload, ProgressPatch, Settings,
    },
    ports::EventSink,
};
use hizir_infra::{
    HttpConfig, HttpFetcher, LocalStorage, MemoryCredentialStore, SqliteStore, StandardDigests,
    SystemClock, TokenBucketFactory,
};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;
use url::Url;

pub const MIB: u64 = 1024 * 1024;

pub struct Events {
    sender: broadcast::Sender<LifecycleEvent>,
}

impl EventSink for Events {
    fn is_active(&self) -> bool {
        true
    }

    fn progress(&self, _patches: &[ProgressPatch]) {}

    fn lifecycle(&self, event: &LifecycleEvent) {
        let _ = self.sender.send(event.clone());
    }
}

pub struct Harness {
    pub engine: Engine,
    pub events: broadcast::Receiver<LifecycleEvent>,
    pub directory: PathBuf,
}

pub fn settings(directory: &Path) -> Settings {
    Settings {
        download_dir: directory.to_path_buf(),
        categorize: false,
        connections: Connections::Fixed(4),
        max_retries: 6,
        ..Settings::default()
    }
}

pub async fn start(directory: &Path, database: &Path, settings: Settings) -> Harness {
    let (sender, events) = broadcast::channel(1024);
    let deps = EngineDeps {
        fetchers: FetcherRegistry::default()
            .register(Arc::new(HttpFetcher::new(&HttpConfig::default()).unwrap())),
        storage: Arc::new(LocalStorage),
        store: Arc::new(SqliteStore::open(database).unwrap()),
        credentials: Arc::new(MemoryCredentialStore::default()),
        events: Arc::new(Events { sender }),
        clock: Arc::new(SystemClock),
        limiters: Arc::new(TokenBucketFactory),
        digests: Arc::new(StandardDigests),
        system_language: Language::En,
    };
    let engine = Engine::start(deps, settings).await.unwrap();
    Harness {
        engine,
        events,
        directory: directory.to_path_buf(),
    }
}

impl Harness {
    pub async fn add(&self, url: Url) -> DownloadId {
        self.add_new(NewDownload {
            sources: vec![url],
            ..NewDownload::default()
        })
        .await
    }

    pub async fn add_new(&self, new: NewDownload) -> DownloadId {
        self.engine.add(new).await.unwrap()
    }

    /// Waits for a lifecycle event that puts `id` into `state`.
    pub async fn wait_for(&mut self, id: DownloadId, state: DownloadState) -> DownloadView {
        let wait = async {
            loop {
                match self.events.recv().await {
                    Ok(LifecycleEvent::Upserted(view)) if view.id == id && view.state == state => {
                        return view;
                    }
                    Ok(LifecycleEvent::Upserted(view))
                        if view.id == id && view.state == DownloadState::Failed =>
                    {
                        panic!("download failed: {:?}", view.error);
                    }
                    Err(broadcast::error::RecvError::Closed) => panic!("events closed"),
                    _ => {}
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(60), wait)
            .await
            .expect("timed out")
    }

    /// Like `wait_for`, but for an expected failure.
    pub async fn wait_for_failure(&mut self, id: DownloadId) -> DownloadView {
        let wait = async {
            loop {
                if let Ok(LifecycleEvent::Upserted(view)) = self.events.recv().await
                    && view.id == id
                    && view.state == DownloadState::Failed
                {
                    return view;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(60), wait)
            .await
            .expect("timed out")
    }

    /// Polls until some bytes are on disk.
    pub async fn wait_for_progress(&self, id: DownloadId, at_least: u64) {
        let wait = async {
            loop {
                let downloaded = self
                    .engine
                    .snapshot()
                    .into_iter()
                    .find(|view| view.id == id)
                    .map_or(0, |view| view.downloaded);
                if downloaded >= at_least {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(30), wait)
            .await
            .expect("no progress");
    }
}

pub fn file_sha256(view: &DownloadView) -> String {
    let path = Path::new(&view.directory).join(view.file_name.as_deref().unwrap());
    hizir_testkit::hex(&Sha256::digest(std::fs::read(path).unwrap()))
}
