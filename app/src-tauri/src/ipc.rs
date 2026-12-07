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
    app::{Engine, MediaService},
    domain::{Header, MediaKind, MediaQuery, NewDownload},
};
use hizir_native_host::{
    discovery::{self, Endpoint},
    install,
    protocol::{BrowserDownload, Envelope, LinkBatch, MediaRequest, Request, Response},
};
use tauri::{AppHandle, Manager};

use crate::flow::{LinkOffer, OfferedLink};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use url::Url;

const MAX_LINE: u64 = 64 * 1024;
/// Long enough for yt-dlp to resolve a video page.
const TIMEOUT: Duration = Duration::from_secs(60);

/// What to clean up on exit.
static PUBLISHED: Mutex<Option<(PathBuf, Endpoint)>> = Mutex::new(None);

/// What the endpoint serves.
#[derive(Clone, Debug)]
struct Bridge {
    engine: Engine,
    media: MediaService,
    /// Opens the information and progress windows; absent in tests.
    app: Option<AppHandle>,
}

pub fn serve(app: &AppHandle, engine: Engine, media: MediaService) {
    let Ok(dir) = app.path().app_data_dir() else {
        tracing::warn!("no app data directory; browser integration disabled");
        return;
    };
    if engine.settings().capture_browser {
        register_native_host();
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let bridge = Bridge {
            engine,
            media,
            app: Some(app),
        };
        if let Err(error) = run(&dir, bridge).await {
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

async fn run(dir: &Path, bridge: Bridge) -> std::io::Result<()> {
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
        let bridge = bridge.clone();
        let token = token.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tokio::time::timeout(TIMEOUT, handle(stream, &bridge, &token)).await;
        });
    }
}

async fn handle(stream: TcpStream, bridge: &Bridge, token: &str) -> std::io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut line = String::new();
    BufReader::new(reader.take(MAX_LINE))
        .read_line(&mut line)
        .await?;
    let response = match serde_json::from_str::<Envelope>(&line) {
        Ok(envelope) if constant_time_eq(envelope.token.as_bytes(), token.as_bytes()) => {
            respond(bridge, envelope.request).await
        }
        Ok(_) => Response::error("unauthorized"),
        Err(error) => Response::error(format!("invalid request: {error}")),
    };
    let mut reply = serde_json::to_vec(&response).map_err(std::io::Error::other)?;
    reply.push(b'\n');
    writer.write_all(&reply).await
}

async fn respond(bridge: &Bridge, request: Request) -> Response {
    let engine = &bridge.engine;
    let capture = engine.settings().capture_browser;
    match request {
        Request::Ping => Response::ok(capture),
        Request::Show => {
            if let Some(app) = &bridge.app {
                crate::window::show_main(app);
            }
            Response::ok(capture)
        }
        // The media button is an explicit click, so it works even with capture turned off.
        Request::Inspect(request) => match to_media_query(&request) {
            Ok(query) => match bridge.media.inspect(&query).await {
                Ok(info) => Response {
                    media: serde_json::to_value(info).ok(),
                    ..Response::ok(capture)
                },
                Err(error) => Response::error(error.to_string()),
            },
            Err(message) => Response::error(message),
        },
        Request::Grab(request) => {
            let Some(choice) = request.choice.clone() else {
                return Response::error("no choice given");
            };
            match to_media_query(&request) {
                Ok(query) => match bridge.media.grab(&query, &choice).await {
                    Ok(ids) => {
                        if let (Some(app), Some(first)) = (&bridge.app, ids.first()) {
                            crate::flow::started(app, *first);
                        }
                        Response::ok(capture)
                    }
                    Err(error) => Response::error(error.to_string()),
                },
                Err(message) => Response::error(message),
            }
        }
        // An explicit menu click, like the media button: works with capture turned off.
        Request::Links(batch) => {
            let Some(app) = &bridge.app else {
                return Response::error("no window to show the links in");
            };
            match to_link_offer(batch) {
                Ok(offer) => {
                    crate::flow::links(app, offer);
                    Response::ok(capture)
                }
                Err(message) => Response::error(message),
            }
        }
        Request::Download(_) if !capture => Response::error("browser capture is turned off"),
        Request::Download(download) => {
            let new = match to_new_download(download) {
                Ok(new) => new,
                Err(message) => return Response::error(message),
            };
            // With the app running for real, the information dialog may come first.
            let added = match &bridge.app {
                Some(app) => crate::flow::incoming(app, new).await,
                None => engine
                    .add(new)
                    .await
                    .map(drop)
                    .map_err(|error| error.to_string()),
            };
            match added {
                Ok(()) => Response::ok(true),
                Err(message) => Response::error(message),
            }
        }
    }
}

fn to_new_download(download: BrowserDownload) -> Result<NewDownload, String> {
    Ok(NewDownload {
        sources: vec![web_url(&download.url)?],
        file_name: download.file_name.filter(|name| !name.trim().is_empty()),
        headers: browser_headers(download.cookies, download.referrer, download.user_agent),
        ..NewDownload::default()
    })
}

/// Most links a picker accepts; a page with more is cut, not refused.
pub const MAX_LINKS: usize = 5000;

/// Keeps web links once each (first text wins); every link gets its own site's cookies.
fn to_link_offer(batch: LinkBatch) -> Result<LinkOffer, String> {
    let referrer = Some(batch.page_url.clone()).filter(|url| !url.is_empty());
    let mut seen = std::collections::HashSet::new();
    let links: Vec<OfferedLink> = batch
        .links
        .into_iter()
        .filter_map(|link| {
            let mut url = web_url(&link.url).ok()?;
            url.set_fragment(None);
            if !seen.insert(url.to_string()) {
                return None;
            }
            Some(OfferedLink {
                url: url.to_string(),
                text: link
                    .text
                    .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default(),
                download: NewDownload {
                    sources: vec![url],
                    headers: browser_headers(
                        link.cookies,
                        referrer.clone(),
                        batch.user_agent.clone(),
                    ),
                    ..NewDownload::default()
                },
            })
        })
        .take(MAX_LINKS)
        .collect();
    if links.is_empty() {
        return Err("no downloadable links".into());
    }
    Ok(LinkOffer {
        title: batch
            .title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| batch.page_url.clone()),
        page_url: batch.page_url,
        links,
    })
}

fn to_media_query(request: &MediaRequest) -> Result<MediaQuery, String> {
    let kind = match request.kind.as_str() {
        "file" => MediaKind::File,
        "hls" => MediaKind::Hls,
        "dash" => MediaKind::Dash,
        "page" => MediaKind::Page,
        other => return Err(format!("unknown media kind: {other}")),
    };
    Ok(MediaQuery {
        kind,
        url: web_url(&request.url)?,
        title: request
            .title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_string),
        headers: browser_headers(
            request.cookies.clone(),
            request.referrer.clone(),
            request.user_agent.clone(),
        ),
    })
}

fn web_url(text: &str) -> Result<Url, String> {
    let url = Url::parse(text).map_err(|error| error.to_string())?;
    if matches!(url.scheme(), "http" | "https") {
        Ok(url)
    } else {
        Err(format!("unsupported scheme: {}", url.scheme()))
    }
}

fn browser_headers(
    cookies: Option<String>,
    referrer: Option<String>,
    user_agent: Option<String>,
) -> Vec<Header> {
    [
        ("Cookie", cookies),
        ("Referer", referrer),
        ("User-Agent", user_agent),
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
    .collect()
}

/// Writes the browser manifests when the native host ships next to the app binary. Called at
/// start and when capture is turned on. Turning capture off keeps them: the extension still
/// needs the host for the media button, and `Ping` tells it not to capture.
pub fn register_native_host() {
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

    #[test]
    fn link_batches_keep_web_links_once_with_their_cookies() {
        use hizir_native_host::protocol::PageLink;
        let link = |url: &str, text: &str, cookies: Option<&str>| PageLink {
            url: url.into(),
            text: Some(text.into()),
            cookies: cookies.map(Into::into),
        };
        let offer = to_link_offer(LinkBatch {
            page_url: "https://a.test/page".into(),
            title: None,
            user_agent: Some("UA".into()),
            links: vec![
                link("https://a.test/x.zip", "  The   X ", Some("s=1")),
                link("https://a.test/x.zip#again", "dupe", None),
                link("javascript:alert(1)", "bad", None),
                link("https://b.test/y.pdf", "Y", None),
            ],
        })
        .unwrap();
        assert_eq!(offer.title, "https://a.test/page", "no title: the address");
        let urls: Vec<&str> = offer.links.iter().map(|link| link.url.as_str()).collect();
        assert_eq!(urls, ["https://a.test/x.zip", "https://b.test/y.pdf"]);
        assert_eq!(offer.links[0].text, "The X");
        let names: Vec<&str> = offer.links[0]
            .download
            .headers
            .iter()
            .map(|header| header.name.as_str())
            .collect();
        assert_eq!(names, ["Cookie", "Referer", "User-Agent"]);
        assert!(to_link_offer(LinkBatch::default()).is_err());
    }

    mod endpoint {
        use std::sync::Arc;

        use hizir_core::{
            app::{Engine, EngineDeps, FetcherRegistry, MediaDeps, MediaService},
            domain::{DownloadState, Language, LifecycleEvent, ProgressPatch, Settings},
            ports::EventSink,
        };
        use hizir_infra::{
            FfmpegMuxer, HttpConfig, HttpFetcher, LocalStorage, MemoryCredentialStore, SqliteStore,
            StandardDigests, SystemClock, TokenBucketFactory, ToolFinder,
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
            let store = Arc::new(SqliteStore::open(&dir.path().join("db.sqlite")).unwrap());
            let engine = Engine::start(
                EngineDeps {
                    fetchers: FetcherRegistry::default()
                        .register(Arc::new(HttpFetcher::new(&HttpConfig::default()).unwrap())),
                    storage: Arc::new(LocalStorage),
                    store: store.clone(),
                    credentials: Arc::new(MemoryCredentialStore::default()),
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
            let (_finished_tx, finished) = tokio::sync::mpsc::unbounded_channel();
            let media = MediaService::start(
                engine.clone(),
                MediaDeps {
                    resolvers: Vec::new(),
                    muxer: Arc::new(FfmpegMuxer::new(ToolFinder::in_dirs(Vec::new()))),
                    jobs: store,
                    on_failure: Arc::new(|_, _| {}),
                },
                finished,
            );
            let data = dir.path().to_path_buf();
            tokio::spawn({
                let bridge = super::Bridge {
                    engine: engine.clone(),
                    media,
                    app: None,
                };
                async move { super::run(&data, bridge).await }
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
