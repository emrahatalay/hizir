//! Media streams end to end: HLS/DASH segments downloaded as one file over parallel
//! connections, and a media job combined by the muxer once its parts finish.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use hizir_core::{
    app::{CompletionTap, Engine, EngineDeps, FetcherRegistry, MediaDeps, MediaService},
    domain::{
        ChoiceKind, Connections, DownloadId, DownloadState, DownloadView, Language, LifecycleEvent,
        MediaError, MediaKind, MediaQuery, NewDownload, ProgressPatch, Settings,
    },
    ports::{EventSink, Muxer},
};
use hizir_infra::{
    FfmpegMuxer, HttpConfig, HttpFetcher, LocalStorage, ManifestResolver, MemoryCredentialStore,
    SegmentedFetcher, SqliteStore, StandardDigests, SystemClock, TokenBucketFactory, ToolFinder,
    YtDlpResolver, dash_stream_url, hls_stream_url,
};
use hizir_testkit::{TestServer, expected_sha256, hex};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;

const SIZE: u64 = 3 * 1024 * 1024 + 517;

struct Events(broadcast::Sender<LifecycleEvent>);

impl EventSink for Events {
    fn is_active(&self) -> bool {
        true
    }
    fn progress(&self, _patches: &[ProgressPatch]) {}
    fn lifecycle(&self, event: &LifecycleEvent) {
        let _ = self.0.send(event.clone());
    }
}

/// Copies the single input under the requested name, like `ffmpeg -c copy` into the same
/// container would.
struct CopyMuxer;

#[async_trait]
impl Muxer for CopyMuxer {
    fn available(&self) -> bool {
        true
    }

    async fn mux(
        &self,
        inputs: &[PathBuf],
        directory: &Path,
        name: &str,
    ) -> Result<(String, u64), MediaError> {
        let size = std::fs::copy(&inputs[0], directory.join(name))
            .map_err(|error| MediaError::Engine(error.to_string()))?;
        Ok((name.to_string(), size))
    }

    async fn remove(&self, paths: &[PathBuf]) {
        for path in paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Setup {
    engine: Engine,
    media: MediaService,
    events: broadcast::Receiver<LifecycleEvent>,
    directory: PathBuf,
    _temp: tempfile::TempDir,
}

async fn setup() -> Setup {
    setup_with(false).await
}

/// `real`: yt-dlp and ffmpeg from the system instead of the copy muxer.
async fn setup_with(real: bool) -> Setup {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().to_path_buf();
    let (sender, events) = broadcast::channel(4096);
    let (tap, finished) = CompletionTap::new(Arc::new(Events(sender)));
    let http = HttpFetcher::new(&HttpConfig::default()).unwrap();
    let store = Arc::new(SqliteStore::open(&directory.join("db.sqlite")).unwrap());
    let engine = Engine::start(
        EngineDeps {
            fetchers: FetcherRegistry::default()
                .register(Arc::new(SegmentedFetcher::new(http.clone())))
                .register(Arc::new(http.clone())),
            storage: Arc::new(LocalStorage),
            store: store.clone(),
            credentials: Arc::new(MemoryCredentialStore::default()),
            events: Arc::new(tap),
            clock: Arc::new(SystemClock),
            limiters: Arc::new(TokenBucketFactory),
            digests: Arc::new(StandardDigests),
            system_language: Language::En,
        },
        Settings {
            download_dir: directory.clone(),
            categorize: false,
            connections: Connections::Fixed(4),
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    let media = MediaService::start(
        engine.clone(),
        MediaDeps {
            resolvers: vec![
                Arc::new(ManifestResolver::new(http)),
                Arc::new(YtDlpResolver::new(ToolFinder::system())),
            ],
            muxer: if real {
                Arc::new(FfmpegMuxer::new(ToolFinder::system()))
            } else {
                Arc::new(CopyMuxer)
            },
            jobs: store,
            on_failure: Arc::new(|job, error| panic!("combining {job:?} failed: {error}")),
        },
        finished,
    );
    Setup {
        engine,
        media,
        events,
        directory,
        _temp: temp,
    }
}

async fn wait_for(
    events: &mut broadcast::Receiver<LifecycleEvent>,
    matches: impl Fn(&DownloadView) -> bool,
) -> DownloadView {
    let wait = async {
        loop {
            match events.recv().await {
                Ok(LifecycleEvent::Upserted(view)) if view.state == DownloadState::Failed => {
                    panic!("download failed: {:?}", view.error);
                }
                Ok(LifecycleEvent::Upserted(view)) if matches(&view) => return view,
                Err(broadcast::error::RecvError::Closed) => panic!("events closed"),
                _ => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .expect("timed out")
}

fn sha256(path: &Path) -> String {
    hex(&Sha256::digest(std::fs::read(path).unwrap()))
}

async fn download_stream(url: url::Url) {
    let mut setup = setup().await;
    let id = setup
        .engine
        .add(NewDownload {
            sources: vec![url],
            file_name: Some("stream.bin".into()),
            ..NewDownload::default()
        })
        .await
        .unwrap();
    let done = wait_for(&mut setup.events, |view| {
        view.id == id && view.state == DownloadState::Completed
    })
    .await;
    assert_eq!(done.size, Some(SIZE), "every segment size was probed");
    assert_eq!(
        sha256(&setup.directory.join("stream.bin")),
        expected_sha256(SIZE, 0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hls_segments_download_as_one_file() {
    let server = TestServer::start().await.unwrap();
    let playlist = server.media_url(&format!("/hls/{SIZE}/9/media.m3u8"));
    download_stream(hls_stream_url(&playlist).unwrap()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn long_hls_playlist_skips_upfront_probes_and_prefetches_in_parallel() {
    let server = TestServer::start().await.unwrap();
    // More segments than `MAX_UPFRONT_PROBES` (600).
    let playlist = server.media_url(&format!("/hls/{SIZE}/700/media.m3u8"));
    download_stream(hls_stream_url(&playlist).unwrap()).await;
    // 1 manifest fetch + 700 segment fetches (no 700 upfront probes).
    assert!(
        server.requests() <= 705,
        "expected no upfront per-segment probes, got {} requests",
        server.requests()
    );
}

/// Fails like a missing ffmpeg until `ready` is set, then copies like `CopyMuxer`.
struct FlakyMuxer {
    ready: AtomicBool,
}

#[async_trait]
impl Muxer for FlakyMuxer {
    fn available(&self) -> bool {
        true
    }

    async fn mux(
        &self,
        inputs: &[PathBuf],
        directory: &Path,
        name: &str,
    ) -> Result<(String, u64), MediaError> {
        if !self.ready.load(Ordering::Acquire) {
            return Err(MediaError::ToolMissing("ffmpeg"));
        }
        CopyMuxer.mux(inputs, directory, name).await
    }

    async fn remove(&self, paths: &[PathBuf]) {
        CopyMuxer.remove(paths).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_merge_keeps_job_and_succeeds_on_manual_retry() {
    let server = TestServer::start().await.unwrap();
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().to_path_buf();
    let (sender, mut events) = broadcast::channel(4096);
    let (tap, finished) = CompletionTap::new(Arc::new(Events(sender)));
    let http = HttpFetcher::new(&HttpConfig::default()).unwrap();
    let store = Arc::new(SqliteStore::open(&directory.join("db.sqlite")).unwrap());
    let engine = Engine::start(
        EngineDeps {
            fetchers: FetcherRegistry::default()
                .register(Arc::new(SegmentedFetcher::new(http.clone())))
                .register(Arc::new(http.clone())),
            storage: Arc::new(LocalStorage),
            store: store.clone(),
            credentials: Arc::new(MemoryCredentialStore::default()),
            events: Arc::new(tap),
            clock: Arc::new(SystemClock),
            limiters: Arc::new(TokenBucketFactory),
            digests: Arc::new(StandardDigests),
            system_language: Language::En,
        },
        Settings {
            download_dir: directory.clone(),
            categorize: false,
            connections: Connections::Fixed(4),
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    let muxer = Arc::new(FlakyMuxer {
        ready: AtomicBool::new(false),
    });
    let failures = Arc::new(AtomicBool::new(false));
    let failures_seen = Arc::clone(&failures);
    let media = MediaService::start(
        engine.clone(),
        MediaDeps {
            resolvers: vec![Arc::new(ManifestResolver::new(http))],
            muxer: muxer.clone(),
            jobs: store,
            on_failure: Arc::new(move |_, _| {
                failures_seen.store(true, Ordering::Release);
            }),
        },
        finished,
    );

    let query = MediaQuery {
        kind: MediaKind::Hls,
        url: server.media_url(&format!("/hls/{SIZE}/4/master.m3u8")),
        title: Some("Retry Clip".into()),
        headers: Vec::new(),
    };
    let info = media.inspect(&query).await.unwrap();
    let ids = media.grab(&query, &info.choices[0].id).await.unwrap();
    let id = ids[0];

    let failed_merge = wait_for(&mut events, |view| {
        view.id == id
            && view
                .group
                .as_ref()
                .and_then(|group| group.merge_error.as_deref())
                .is_some()
    })
    .await;
    // The failure callback runs right after the error is stored (and the event sent).
    tokio::time::timeout(Duration::from_secs(5), async {
        while !failures.load(Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the merge failure was not reported");
    assert_eq!(
        failed_merge.group.unwrap().merge_error.as_deref(),
        Some("ffmpeg is not installed")
    );

    // Fix the muxer and retry without redownloading any part.
    muxer.ready.store(true, Ordering::Release);
    media.retry(id).await.unwrap();
    let combined = engine.view(id).await.unwrap().unwrap();
    assert_eq!(combined.group, None);
    assert_eq!(combined.file_name.as_deref(), Some("Retry Clip.mp4"));
    assert_eq!(
        sha256(&directory.join("Retry Clip.mp4")),
        expected_sha256(SIZE, 0)
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dash_representation_downloads_as_one_file() {
    let server = TestServer::start().await.unwrap();
    let manifest = server.media_url(&format!("/dash/{SIZE}/6/manifest.mpd"));
    download_stream(dash_stream_url(&manifest, "v").unwrap()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn chosen_quality_is_downloaded_and_remuxed() {
    let server = TestServer::start().await.unwrap();
    let mut setup = setup().await;
    let query = MediaQuery {
        kind: MediaKind::Hls,
        url: server.media_url(&format!("/hls/{SIZE}/5/master.m3u8")),
        title: Some("My: Clip".into()),
        headers: Vec::new(),
    };
    let info = setup.media.inspect(&query).await.unwrap();
    assert_eq!(info.title, "My: Clip");
    let choice = &info.choices[0];
    assert_eq!(choice.kind, ChoiceKind::Video);
    assert_eq!(choice.label, "720p MP4", "MPEG-TS is offered as MP4");
    assert_eq!(choice.detail.as_deref(), Some("H.264 + AAC"));
    assert!(choice.available);

    let ids = setup.media.grab(&query, &choice.id).await.unwrap();
    assert_eq!(ids.len(), 1);
    let id: DownloadId = ids[0];
    let part = setup.engine.view(id).await.unwrap().unwrap();
    assert_eq!(
        part.group.map(|group| group.name).as_deref(),
        Some("My_ Clip.mp4"),
        "parts are shown as one row under the final name"
    );
    // The part completes first; the job then renames the download to the combined file.
    let combined = wait_for(&mut setup.events, |view| {
        view.id == id
            && view.state == DownloadState::Completed
            && view
                .file_name
                .as_deref()
                .is_some_and(|name| !name.contains(".part"))
    })
    .await;
    assert_eq!(
        combined.group, None,
        "a combined file is an ordinary download"
    );
    let name = combined.file_name.unwrap();
    assert_eq!(name, "My_ Clip.mp4");
    assert_eq!(combined.size, Some(SIZE));
    assert_eq!(
        sha256(&setup.directory.join(&name)),
        expected_sha256(SIZE, 0)
    );
    assert!(
        !setup.directory.join("My_ Clip.part1.ts").exists(),
        "the part is deleted after combining"
    );
}

/// Needs network, yt-dlp and ffmpeg:
/// `cargo test -p hizir-testkit --test media youtube -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads from YouTube with the system yt-dlp and ffmpeg"]
async fn youtube_smallest_quality_end_to_end() {
    let mut setup = setup_with(true).await;
    let query = MediaQuery {
        kind: MediaKind::Page,
        // Big Buck Bunny, Blender Foundation (CC BY 3.0).
        url: url::Url::parse("https://www.youtube.com/watch?v=aqz-KE-bpKQ").unwrap(),
        title: None,
        headers: Vec::new(),
    };
    let info = setup.media.inspect(&query).await.unwrap();
    let smallest = info
        .choices
        .iter()
        .filter(|choice| choice.kind == ChoiceKind::Video)
        .min_by_key(|choice| choice.size.unwrap_or(u64::MAX))
        .unwrap();
    println!(
        "{} -> {} ({:?} bytes)",
        info.title, smallest.label, smallest.size
    );
    let started = std::time::Instant::now();
    let ids = setup.media.grab(&query, &smallest.id).await.unwrap();
    assert_eq!(ids.len(), 2, "video and audio tracks");
    let combined = tokio::time::timeout(Duration::from_secs(600), async {
        loop {
            if let Ok(LifecycleEvent::Upserted(view)) = setup.events.recv().await {
                assert_ne!(view.state, DownloadState::Failed, "{:?}", view.error);
                if view.id == ids[0]
                    && view.state == DownloadState::Completed
                    && view
                        .file_name
                        .as_deref()
                        .is_some_and(|name| !name.contains(".part"))
                {
                    return view;
                }
            }
        }
    })
    .await
    .expect("timed out");
    let name = combined.file_name.unwrap();
    println!(
        "{name}: {:?} bytes in {:?}",
        combined.size,
        started.elapsed()
    );
    let path = setup.directory.join(&name);
    let probe = std::process::Command::new(ToolFinder::system().find("ffprobe").unwrap())
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(&path)
        .output()
        .unwrap();
    let streams = String::from_utf8_lossy(&probe.stdout);
    println!(
        "streams: {}",
        streams.split_whitespace().collect::<Vec<_>>().join(", ")
    );
    assert!(streams.contains("video") && streams.contains("audio"));
    assert_eq!(
        setup
            .engine
            .snapshot()
            .iter()
            .filter(|view| view.id == ids[1])
            .count(),
        0
    );
}
