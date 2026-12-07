//! Thin headless client for running the engine without the UI (benchmarks, debugging).
//!
//! ```text
//! hizir get <url> [--connections adaptive|N] [--out DIR] [--limit BYTES_PER_SEC]
//! ```

// Display-only arithmetic: byte counts fit f64 precision for any real file.
#![allow(clippy::cast_precision_loss)]

use std::{path::PathBuf, process::ExitCode, sync::Arc, time::Instant};

use hizir_core::{
    app::{Engine, EngineDeps, FetcherRegistry},
    domain::{
        Connections, DownloadState, Language, LifecycleEvent, NewDownload, ProgressPatch, Settings,
    },
    ports::EventSink,
};
use hizir_infra::{
    HttpConfig, HttpFetcher, LocalStorage, MemoryCredentialStore, SqliteStore, StandardDigests,
    SystemClock, TokenBucketFactory,
};
use tokio::sync::mpsc;
use url::Url;

struct Options {
    url: Url,
    connections: Connections,
    out: PathBuf,
    limit: Option<u64>,
}

fn parse(arguments: &[String]) -> Result<Options, String> {
    let [command, url, rest @ ..] = arguments else {
        return Err(usage());
    };
    if command != "get" {
        return Err(usage());
    }
    let mut options = Options {
        url: Url::parse(url).map_err(|error| format!("invalid URL: {error}"))?,
        connections: Connections::Adaptive,
        out: std::env::current_dir().map_err(|error| error.to_string())?,
        limit: None,
    };
    for pair in rest.chunks(2) {
        let [flag, value] = pair else {
            return Err(usage());
        };
        match flag.as_str() {
            "--connections" | "-c" if value == "adaptive" => {
                options.connections = Connections::Adaptive;
            }
            "--connections" | "-c" => {
                let count = value.parse().map_err(|_| usage())?;
                options.connections = Connections::Fixed(count);
            }
            "--out" | "-o" => options.out = PathBuf::from(value),
            "--limit" => options.limit = Some(value.parse().map_err(|_| usage())?),
            _ => return Err(usage()),
        }
    }
    Ok(options)
}

fn usage() -> String {
    "usage: hizir get <url> [--connections adaptive|N] [--out DIR] [--limit BYTES_PER_SEC]".into()
}

/// Forwards terminal events to `main`; progress is drawn on one line.
struct Console {
    events: mpsc::UnboundedSender<LifecycleEvent>,
}

impl EventSink for Console {
    fn is_active(&self) -> bool {
        true
    }

    fn progress(&self, patches: &[ProgressPatch]) {
        if let Some(patch) = patches.first() {
            let mib = |bytes: Option<u64>| {
                bytes.map_or(String::from("-"), |b| {
                    format!("{:.1}", b as f64 / 1_048_576.0)
                })
            };
            eprint!(
                "\r{} MiB  {} MiB/s  {} conn   ",
                mib(patch.downloaded),
                mib(patch.speed),
                patch
                    .connections
                    .map_or(String::from("-"), |c| c.to_string())
            );
        }
    }

    fn lifecycle(&self, event: &LifecycleEvent) {
        let _ = self.events.send(event.clone());
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse(&arguments) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(options).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("\nerror: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(options: Options) -> Result<(), String> {
    let (sender, mut events) = mpsc::unbounded_channel();
    let fetcher = HttpFetcher::new(&HttpConfig::default()).map_err(|error| error.to_string())?;
    let deps = EngineDeps {
        fetchers: FetcherRegistry::default().register(Arc::new(fetcher)),
        storage: Arc::new(LocalStorage),
        store: Arc::new(SqliteStore::in_memory().map_err(|error| error.to_string())?),
        credentials: Arc::new(MemoryCredentialStore::default()),
        events: Arc::new(Console { events: sender }),
        clock: Arc::new(SystemClock),
        limiters: Arc::new(TokenBucketFactory),
        digests: Arc::new(StandardDigests),
        system_language: Language::En,
    };
    let settings = Settings {
        download_dir: options.out,
        categorize: false,
        connections: options.connections,
        max_connections: 32,
        max_per_host: 64,
        ..Settings::default()
    };
    let engine = Engine::start(deps, settings)
        .await
        .map_err(|error| error.to_string())?;
    let started = Instant::now();
    let id = engine
        .add(NewDownload {
            sources: vec![options.url],
            speed_limit: options.limit,
            ..NewDownload::default()
        })
        .await
        .map_err(|error| error.to_string())?;
    while let Some(event) = events.recv().await {
        let LifecycleEvent::Upserted(view) = event else {
            continue;
        };
        if view.id != id {
            continue;
        }
        match view.state {
            DownloadState::Completed => {
                let seconds = started.elapsed().as_secs_f64();
                let mib = view.downloaded as f64 / 1_048_576.0;
                println!(
                    "\n{} {mib:.1} MiB in {seconds:.2} s = {:.1} MiB/s",
                    view.file_name.unwrap_or_default(),
                    mib / seconds
                );
                return Ok(());
            }
            DownloadState::Failed => return Err(format!("{:?}", view.error)),
            _ => {}
        }
    }
    Err("engine stopped".into())
}
