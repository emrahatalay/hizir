//! Builds the engine from concrete adapters.

use std::sync::Arc;

use hizir_core::{
    app::{Engine, EngineDeps, FetcherRegistry},
    domain::{Language, Settings},
    ports::StateStore,
};
use hizir_infra::{
    HttpConfig, HttpFetcher, LocalStorage, SqliteStore, StandardDigests, SystemClock,
    TokenBucketFactory,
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
    let deps = EngineDeps {
        fetchers: FetcherRegistry::default().register(Arc::new(fetcher)),
        storage: Arc::new(LocalStorage),
        store,
        events: sink.clone(),
        clock: Arc::new(SystemClock),
        limiters: Arc::new(TokenBucketFactory),
        digests: Arc::new(StandardDigests),
        system_language,
    };
    let engine = tauri::async_runtime::block_on(Engine::start(deps, defaults))?;
    sink.attach(engine.clone());
    Ok(AppState { engine, sink })
}
