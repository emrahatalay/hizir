//! Site grabber crawl: breadth first from the start page, up to the chosen depth and page
//! count, fetching pages concurrently with live progress and instant cancellation.

use std::{
    collections::{HashSet, VecDeque},
    future::{Future, poll_fn},
    pin::Pin,
    task::Poll,
};

use tokio_util::sync::CancellationToken;
use url::Url;

use crate::{
    domain::{FetchError, FoundLink, GrabOptions, GrabProgress, Header},
    ports::PageSource,
};

const CRAWL_CONCURRENCY: usize = 4;

#[derive(Debug, Default)]
pub struct GrabResult {
    pub pages: u16,
    pub files: Vec<FoundLink>,
    pub cancelled: bool,
}

type PageOutcome = Result<Option<(Url, String)>, FetchError>;
type PageTask<'a> = Pin<Box<dyn Future<Output = PageOutcome> + Send + 'a>>;

struct InFlight<'a> {
    depth: u8,
    is_start: bool,
    state: Slot<'a>,
}

enum Slot<'a> {
    Pending(PageTask<'a>),
    Ready(PageOutcome),
}

/// Crawls the site without cancellation or progress callbacks.
pub async fn grab(
    source: &dyn PageSource,
    options: &GrabOptions,
    headers: impl Fn(&Url) -> Vec<Header>,
) -> Result<GrabResult, String> {
    let cancel = CancellationToken::new();
    grab_with_control(source, options, headers, &cancel, |_| {}).await
}

/// Crawls the site with bounded concurrency, cancellation and live progress notifications.
/// Pages that fail are skipped; only a failing start page is an error.
pub async fn grab_with_control(
    source: &dyn PageSource,
    options: &GrabOptions,
    headers: impl Fn(&Url) -> Vec<Header>,
    cancel: &CancellationToken,
    mut on_progress: impl FnMut(GrabProgress),
) -> Result<GrabResult, String> {
    let start = Url::parse(options.url.trim()).map_err(|error| error.to_string())?;
    if !matches!(start.scheme(), "http" | "https") {
        return Err("only web pages can be grabbed".into());
    }
    let mut queue = VecDeque::from([(start.clone(), 0u8, true)]);
    let mut inflight: VecDeque<InFlight<'_>> = VecDeque::new();
    let mut visited = HashSet::from([start.to_string()]);
    let mut kept = HashSet::new();
    let mut result = GrabResult::default();

    loop {
        if cancel.is_cancelled() {
            result.cancelled = true;
            return Ok(result);
        }
        let budget = usize::from(options.max_pages.saturating_sub(result.pages));
        let limit = CRAWL_CONCURRENCY.min(budget);
        while inflight.len() < limit
            && let Some((url, depth, is_start)) = queue.pop_front()
        {
            let request_headers = headers(&url);
            inflight.push_back(InFlight {
                depth,
                is_start,
                state: Slot::Pending(Box::pin(async move {
                    source.page(&url, &request_headers).await
                })),
            });
        }
        if inflight.is_empty() {
            break;
        }
        let front_ready = tokio::select! {
            () = cancel.cancelled() => {
                result.cancelled = true;
                return Ok(result);
            }
            outcome = wait_front(&mut inflight) => outcome,
        };
        let (depth, is_start, outcome) = front_ready;
        let page = match outcome {
            Ok(Some(page)) => page,
            Ok(None) if is_start => {
                return Err("the start address is not a web page".into());
            }
            Err(error) if is_start => return Err(error.to_string()),
            Ok(None) | Err(_) => continue,
        };
        result.pages += 1;
        let (page_url, html) = page;
        for link in crate::domain::extract_links(&page_url, &html) {
            if options.wants_file(&link.url) {
                if kept.insert(link.url.to_string()) {
                    result.files.push(link);
                }
            } else if depth < options.depth
                && options.follows(&start, &link.url)
                && visited.insert(link.url.to_string())
            {
                queue.push_back((link.url, depth + 1, false));
            }
        }
        on_progress(GrabProgress {
            pages: result.pages,
            files: result.files.len(),
        });
        if result.pages >= options.max_pages {
            break;
        }
    }
    Ok(result)
}

/// Polls all in-flight page requests concurrently so background fetches progress in parallel,
/// returning the front task as soon as it finishes to preserve deterministic BFS order.
async fn wait_front(inflight: &mut VecDeque<InFlight<'_>>) -> (u8, bool, PageOutcome) {
    poll_fn(|context| {
        for task in inflight.iter_mut() {
            if let Slot::Pending(future) = &mut task.state
                && let Poll::Ready(outcome) = future.as_mut().poll(context)
            {
                task.state = Slot::Ready(outcome);
            }
        }
        if matches!(inflight.front().map(|t| &t.state), Some(Slot::Ready(_)))
            && let Some(done) = inflight.pop_front()
            && let Slot::Ready(outcome) = done.state
        {
            return Poll::Ready((done.depth, done.is_start, outcome));
        }
        Poll::Pending
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use async_trait::async_trait;

    use super::*;
    use crate::domain::FetchError;

    struct Site(HashMap<&'static str, &'static str>);

    #[async_trait]
    impl PageSource for Site {
        async fn page(&self, url: &Url, _: &[Header]) -> Result<Option<(Url, String)>, FetchError> {
            Ok(self
                .0
                .get(url.as_str())
                .map(|html| (url.clone(), (*html).to_owned())))
        }
    }

    #[tokio::test]
    async fn follows_pages_to_the_chosen_depth() {
        let site = Site(HashMap::from([
            (
                "https://a.com/",
                r#"<a href="/one/">1</a><a href="https://b.com/">b</a><a href="/x.zip">x</a>"#,
            ),
            (
                "https://a.com/one/",
                r#"<a href="/two/">2</a><a href="y.pdf">y</a>"#,
            ),
            ("https://a.com/two/", r#"<a href="/z.zip">z</a>"#),
            ("https://b.com/", r#"<a href="/b.zip">b</a>"#),
        ]));
        let options = GrabOptions {
            url: "https://a.com/".into(),
            depth: 1,
            ..GrabOptions::default()
        };
        let result = grab(&site, &options, |_| Vec::new()).await.unwrap();
        let files: Vec<_> = result.files.iter().map(|f| f.url.as_str()).collect();
        assert_eq!(files, ["https://a.com/x.zip", "https://a.com/one/y.pdf"]);
        assert_eq!(result.pages, 2);

        let deeper = GrabOptions {
            depth: 2,
            extensions: "zip".into(),
            ..options
        };
        let result = grab(&site, &deeper, |_| Vec::new()).await.unwrap();
        let files: Vec<_> = result.files.iter().map(|f| f.url.as_str()).collect();
        assert_eq!(files, ["https://a.com/x.zip", "https://a.com/z.zip"]);
    }

    #[tokio::test]
    async fn cancellation_stops_the_crawl_and_reports_progress() {
        let site = Site(HashMap::from([
            (
                "https://a.com/",
                r#"<a href="/one/">1</a><a href="/x.zip">x</a>"#,
            ),
            ("https://a.com/one/", r#"<a href="/y.zip">y</a>"#),
        ]));
        let options = GrabOptions {
            url: "https://a.com/".into(),
            depth: 1,
            ..GrabOptions::default()
        };
        let cancel = CancellationToken::new();
        let mut updates = Vec::new();
        let result = grab_with_control(
            &site,
            &options,
            |_| Vec::new(),
            &cancel,
            |progress| {
                updates.push(progress);
                cancel.cancel();
            },
        )
        .await
        .unwrap();
        assert!(result.cancelled);
        assert_eq!(result.pages, 1);
        assert_eq!(updates, [GrabProgress { pages: 1, files: 1 }]);
    }
}
