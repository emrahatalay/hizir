//! Builds the engine from concrete adapters.

use std::sync::Arc;

use hizir_core::{
    app::{CompletionTap, Engine, EngineDeps, FetcherRegistry, MediaDeps, MediaService},
    domain::{Language, Settings},
    ports::StateStore,
};
use hizir_infra::{
    FfmpegMuxer, HttpConfig, HttpFetcher, LocalStorage, ManifestResolver, SegmentedFetcher,
    SqliteStore, StandardDigests, SystemClock, SystemCredentialStore, TokenBucketFactory,
    ToolFinder, YtDlpResolver,
};
use tauri::{AppHandle, Manager};

use crate::{AppState, sink::TauriSink};

pub fn build(app: &AppHandle) -> Result<AppState, Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    let store = Arc::new(SqliteStore::open(&data_dir.join("hizir.db"))?);
    let system_language =
        sys_locale::get_locale().map_or(Language::En, |tag| Language::from_tag(&tag));
    let defaults = Settings {
        download_dir: app
            .path()
            .download_dir()
            .unwrap_or_else(|_| data_dir.join("Downloads")),
        ..Settings::default()
    };
    // The proxy is read before the engine starts because the HTTP client is built once.
    let saved = tauri::async_runtime::block_on(store.load_settings())?;
    let proxy = saved.as_ref().and_then(|settings| settings.proxy.clone());
    let fetcher = HttpFetcher::new(&HttpConfig {
        proxy,
        user_agent: None,
    })?;

    let sink = Arc::new(TauriSink::new(app.clone(), system_language));
    // Finished downloads are also reported to the media service, which combines tracks.
    let (tap, finished) = CompletionTap::new(sink.clone());
    let deps = EngineDeps {
        fetchers: FetcherRegistry::default()
            .register(Arc::new(SegmentedFetcher::new(fetcher.clone())))
            .register(Arc::new(fetcher.clone())),
        storage: Arc::new(LocalStorage),
        store: store.clone(),
        credentials: Arc::new(SystemCredentialStore::new(&data_dir)),
        events: Arc::new(tap),
        clock: Arc::new(SystemClock),
        limiters: Arc::new(TokenBucketFactory),
        digests: Arc::new(StandardDigests),
        system_language,
    };
    let engine = tauri::async_runtime::block_on(Engine::start(deps, defaults))?;
    sink.attach(engine.clone());

    let tools = ToolFinder::system();
    let ytdlp = Arc::new(YtDlpResolver::new(tools.clone()));
    ytdlp.set_proxy(saved.as_ref().and_then(|settings| settings.proxy.clone()));
    let failures = sink.clone();
    let media_deps = MediaDeps {
        resolvers: vec![
            Arc::new(ManifestResolver::new(fetcher.clone())),
            Arc::clone(&ytdlp) as Arc<dyn hizir_core::ports::MediaResolver>,
        ],
        muxer: Arc::new(FfmpegMuxer::new(tools)),
        jobs: store,
        on_failure: Arc::new(move |job, error| {
            tracing::warn!(%error, output = %job.output_name, "combining media failed");
            failures.notify_merge_failed(&job.output_name);
        }),
    };
    // `MediaService::start` spawns its listener, so it runs inside the runtime.
    let media = tauri::async_runtime::block_on({
        let engine = engine.clone();
        async move { MediaService::start(engine, media_deps, finished) }
    });
    Ok(AppState {
        engine,
        sink,
        media,
        ytdlp,
        tray: std::sync::OnceLock::new(),
        offers: Arc::default(),
        link_offers: Arc::default(),
        pages: Arc::new(fetcher),
        grab_cancel: std::sync::Mutex::new(None),
        updates: Arc::default(),
    })
}
