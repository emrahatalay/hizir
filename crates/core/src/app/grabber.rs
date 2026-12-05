//! Site grabber crawl: breadth first from the start page, up to the chosen depth and page
//! count, collecting the files the options want.

use std::collections::{HashSet, VecDeque};

use url::Url;

use crate::{
    domain::{FoundLink, GrabOptions, Header},
    ports::PageSource,
};

#[derive(Debug, Default)]
pub struct GrabResult {
    pub pages: u16,
    pub files: Vec<FoundLink>,
}

/// Crawls the site. Pages that fail are skipped; only a failing start page is an error.
/// `headers` gives the request headers for a URL (site logins).
pub async fn grab(
    source: &dyn PageSource,
    options: &GrabOptions,
    headers: impl Fn(&Url) -> Vec<Header>,
) -> Result<GrabResult, String> {
    let start = Url::parse(options.url.trim()).map_err(|error| error.to_string())?;
    if !matches!(start.scheme(), "http" | "https") {
        return Err("only web pages can be grabbed".into());
    }
    let mut queue = VecDeque::from([(start.clone(), 0u8)]);
    let mut visited = HashSet::from([start.to_string()]);
    let mut kept = HashSet::new();
    let mut result = GrabResult::default();
    while let Some((url, depth)) = queue.pop_front() {
        if result.pages >= options.max_pages {
            break;
        }
        let page = match source.page(&url, &headers(&url)).await {
            Ok(Some(page)) => page,
            Ok(None) if result.pages == 0 => {
                return Err("the start address is not a web page".into());
            }
            Err(error) if result.pages == 0 => return Err(error.to_string()),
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
                queue.push_back((link.url, depth + 1));
            }
        }
    }
    Ok(result)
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
}
