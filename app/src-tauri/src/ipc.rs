//! Local endpoint for the browser extension's native host.
//!
//! Listens on an ephemeral `127.0.0.1` port and publishes `{port, token}` in `ipc.json` in the
//! app data folder. Every line must carry the token, so only processes that can read that
//! owner-only file (the native host, run as the same user) can add downloads.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use hizir_core::{
    app::Engine,
    domain::{Header, NewDownload},
};
use hizir_native_host::{
    discovery::{self, Endpoint},
    install,
    protocol::{BrowserDownload, Envelope, Request, Response},
};
use tauri::{AppHandle, Manager};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use url::Url;

const MAX_LINE: u64 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// What to clean up on exit.
static PUBLISHED: Mutex<Option<(PathBuf, Endpoint)>> = Mutex::new(None);

pub fn serve(app: &AppHandle, engine: Engine) {
    let Ok(dir) = app.path().app_data_dir() else {
        tracing::warn!("no app data directory; browser integration disabled");
        return;
    };
    if engine.settings().capture_browser {
        register_native_host();
    }
    tauri::async_runtime::spawn(async move {
        if let Err(error) = run(&dir, engine).await {
            tracing::warn!(%error, "browser integration endpoint failed");
        }
    });
}

/// Removes `ipc.json` so the native host does not try a dead port.
pub fn shutdown() {
    let published = PUBLISHED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some((dir, endpoint)) = published {
        discovery::remove(&dir, &endpoint);
    }
}

async fn run(dir: &Path, engine: Engine) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let endpoint = Endpoint {
        port: listener.local_addr()?.port(),
        token: new_token()?,
    };
    discovery::write(dir, &endpoint)?;
    let token = endpoint.token.clone();
    *PUBLISHED.lock().unwrap_or_else(PoisonError::into_inner) = Some((dir.to_path_buf(), endpoint));
    loop {
        let (stream, _) = listener.accept().await?;
        let engine = engine.clone();
        let token = token.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tokio::time::timeout(TIMEOUT, handle(stream, &engine, &token)).await;
        });
    }
}

async fn handle(stream: TcpStream, engine: &Engine, token: &str) -> std::io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut line = String::new();
    BufReader::new(reader.take(MAX_LINE))
        .read_line(&mut line)
        .await?;
    let response = match serde_json::from_str::<Envelope>(&line) {
        Ok(envelope) if constant_time_eq(envelope.token.as_bytes(), token.as_bytes()) => {
            respond(engine, envelope.request).await
        }
        Ok(_) => Response::error("unauthorized"),
        Err(error) => Response::error(format!("invalid request: {error}")),
    };
    let mut reply = serde_json::to_vec(&response).map_err(std::io::Error::other)?;
    reply.push(b'\n');
    writer.write_all(&reply).await
}

async fn respond(engine: &Engine, request: Request) -> Response {
    let capture = engine.settings().capture_browser;
    match request {
        Request::Ping => Response::ok(capture),
        Request::Download(_) if !capture => Response {
            ok: false,
            capture: false,
            error: Some("browser capture is turned off".into()),
        },
        Request::Download(download) => match to_new_download(download) {
            Ok(new) => match engine.add(new).await {
                Ok(_) => Response::ok(true),
                Err(error) => Response::error(error.to_string()),
            },
            Err(message) => Response::error(message),
        },
    }
}

fn to_new_download(download: BrowserDownload) -> Result<NewDownload, String> {
    let url = Url::parse(&download.url).map_err(|error| error.to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("unsupported scheme: {}", url.scheme()));
    }
    let headers = [
        ("Cookie", download.cookies),
        ("Referer", download.referrer),
        ("User-Agent", download.user_agent),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        // Line breaks would let a value smuggle extra headers.
        let value = value?.replace(['\r', '\n'], "");
        (!value.is_empty()).then(|| Header {
            name: name.into(),
            value,
        })
    })
    .collect();
    Ok(NewDownload {
        sources: vec![url],
        file_name: download.file_name.filter(|name| !name.trim().is_empty()),
        headers,
        ..NewDownload::default()
    })
}

/// Writes the browser manifests when the native host ships next to the app binary.
fn register_native_host() {
    let host = std::env::current_exe().map(|exe| {
        exe.with_file_name(if cfg!(windows) {
            "hizir-native-host.exe"
        } else {
            "hizir-native-host"
        })
    });
    let Ok(host) = host else { return };
    if !host.exists() {
        tracing::info!("native host not bundled; skipping browser registration");
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = install::install(&host) {
            tracing::warn!(%error, "could not register the native messaging host");
        }
    });
}

fn new_token() -> std::io::Result<String> {
    use std::fmt::Write as _;
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        }))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_download_becomes_new_download_with_headers() {
        let new = to_new_download(BrowserDownload {
            url: "https://a.test/f.zip".into(),
            file_name: Some("f.zip".into()),
            referrer: Some("https://a.test/".into()),
            cookies: Some("s=1\r\nX-Evil: 1".into()),
            user_agent: None,
        })
        .unwrap();
        assert_eq!(new.file_name.as_deref(), Some("f.zip"));
        assert_eq!(new.headers.len(), 2);
        assert_eq!(new.headers[0].value, "s=1X-Evil: 1");
    }

    #[test]
    fn non_http_urls_are_rejected() {
        let result = to_new_download(BrowserDownload {
            url: "file:///etc/passwd".into(),
            ..BrowserDownload::default()
        });
        assert!(result.is_err());
    }

    mod endpoint {
        use std::sync::Arc;

        use hizir_core::{
            app::{Engine, EngineDeps, FetcherRegistry},
            domain::{DownloadState, Language, LifecycleEvent, ProgressPatch, Settings},
            ports::EventSink,
        };
        use hizir_infra::{
            HttpConfig, HttpFetcher, LocalStorage, SqliteStore, StandardDigests, SystemClock,
            TokenBucketFactory,
        };
        use hizir_native_host::{
            discovery,
            protocol::{BrowserDownload, Envelope, Request, Response},
        };
        use hizir_testkit::TestServer;
        use tokio::{
            io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
            net::TcpStream,
            sync::broadcast,
        };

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

        async fn call(port: u16, envelope: &Envelope) -> Response {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let mut line = serde_json::to_vec(envelope).unwrap();
            line.push(b'\n');
            stream.write_all(&line).await.unwrap();
            let mut reply = String::new();
            BufReader::new(stream).read_line(&mut reply).await.unwrap();
            serde_json::from_str(&reply).unwrap()
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn native_host_requests_are_authenticated_and_added() {
            let server = TestServer::start().await.unwrap();
            let dir = tempfile::tempdir().unwrap();
            let (sender, mut events) = broadcast::channel(256);
            let engine = Engine::start(
                EngineDeps {
                    fetchers: FetcherRegistry::default()
                        .register(Arc::new(HttpFetcher::new(&HttpConfig::default()).unwrap())),
                    storage: Arc::new(LocalStorage),
                    store: Arc::new(SqliteStore::open(&dir.path().join("db.sqlite")).unwrap()),
                    events: Arc::new(Events(sender)),
                    clock: Arc::new(SystemClock),
                    limiters: Arc::new(TokenBucketFactory),
                    digests: Arc::new(StandardDigests),
                    system_language: Language::En,
                },
                Settings {
                    download_dir: dir.path().to_path_buf(),
                    categorize: false,
                    ..Settings::default()
                },
            )
            .await
            .unwrap();
            let data = dir.path().to_path_buf();
            tokio::spawn({
                let engine = engine.clone();
                async move { super::run(&data, engine).await }
            });
            let endpoint = loop {
                if let Ok(endpoint) = discovery::read(dir.path()) {
                    break endpoint;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            };

            let wrong = call(
                endpoint.port,
                &Envelope {
                    token: "nope".into(),
                    request: Request::Ping,
                },
            )
            .await;
            assert_eq!(wrong.error.as_deref(), Some("unauthorized"));

            let ping = call(
                endpoint.port,
                &Envelope {
                    token: endpoint.token.clone(),
                    request: Request::Ping,
                },
            )
            .await;
            assert!(ping.ok && ping.capture);

            let url = server.url(256 * 1024, "from-browser.bin", "");
            let added = call(
                endpoint.port,
                &Envelope {
                    token: endpoint.token.clone(),
                    request: Request::Download(BrowserDownload {
                        url: url.to_string(),
                        cookies: Some("session=1".into()),
                        ..BrowserDownload::default()
                    }),
                },
            )
            .await;
            assert!(added.ok, "{added:?}");
            let done = tokio::time::timeout(std::time::Duration::from_secs(30), async {
                loop {
                    if let Ok(LifecycleEvent::Upserted(view)) = events.recv().await
                        && view.state == DownloadState::Completed
                    {
                        return view;
                    }
                }
            })
            .await
            .unwrap();
            assert_eq!(done.file_name.as_deref(), Some("from-browser.bin"));
            assert_eq!(done.downloaded, 256 * 1024);
        }
    }

    #[test]
    fn token_comparison() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
