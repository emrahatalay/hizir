//! Site grabber (IDM's "site grabber"): which pages to follow and which links to keep.
//! Pure: the crawl itself lives in `app::grabber`, the HTTP side behind `ports::PageSource`.

use serde::{Deserialize, Serialize};
use url::Url;

pub const MAX_DEPTH: u8 = 5;
pub const MAX_PAGES: u16 = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GrabOptions {
    pub url: String,
    /// 0 = only the start page; 1 = also the pages it links to, and so on.
    pub depth: u8,
    /// Follow pages on the start page's site only (files may come from anywhere).
    pub same_site: bool,
    /// Space or comma separated extensions to keep (`zip pdf`); empty keeps every file.
    pub extensions: String,
    pub max_pages: u16,
}

impl Default for GrabOptions {
    fn default() -> Self {
        Self {
            url: String::new(),
            depth: 1,
            same_site: true,
            extensions: String::new(),
            max_pages: 50,
        }
    }
}

impl GrabOptions {
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.depth = self.depth.min(MAX_DEPTH);
        self.max_pages = self.max_pages.clamp(1, MAX_PAGES);
        self
    }

    fn extension_list(&self) -> Vec<String> {
        self.extensions
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|ext| !ext.is_empty())
            .collect()
    }

    /// Whether a link is a file the user wants (pages are not files).
    pub fn wants_file(&self, url: &Url) -> bool {
        let Some(ext) = extension(url) else {
            return false;
        };
        if is_page_extension(&ext) {
            return false;
        }
        let wanted = self.extension_list();
        wanted.is_empty() || wanted.contains(&ext)
    }

    /// Whether a link should be crawled as a page.
    pub fn follows(&self, start: &Url, url: &Url) -> bool {
        looks_like_page(url) && (!self.same_site || same_site(start, url))
    }
}

/// Live crawl counters sent to the UI while the site grabber runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GrabProgress {
    pub pages: u16,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub files: usize,
}

/// A link found on a crawled page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLink {
    pub url: Url,
    pub text: String,
}

fn extension(url: &Url) -> Option<String> {
    let last = url.path_segments()?.next_back()?;
    let (_, ext) = last.rsplit_once('.')?;
    (!ext.is_empty() && ext.len() <= 8).then(|| ext.to_ascii_lowercase())
}

fn is_page_extension(ext: &str) -> bool {
    matches!(
        ext,
        "html" | "htm" | "xhtml" | "php" | "asp" | "aspx" | "jsp" | "cgi" | "shtml"
    )
}

/// A web page rather than a file: no extension, or a page extension.
pub fn looks_like_page(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && extension(url).is_none_or(|ext| is_page_extension(&ext))
}

fn same_site(start: &Url, url: &Url) -> bool {
    let strip = |host: &str| host.trim_start_matches("www.").to_ascii_lowercase();
    match (start.host_str(), url.host_str()) {
        (Some(a), Some(b)) => strip(a) == strip(b),
        _ => false,
    }
}

/// `href` and `src` attribute values of an HTML page, resolved against the page (or its
/// `<base href>`), web URLs only, without fragments, each once. The text is the anchor's
/// text when it is plain.
pub fn extract_links(page: &Url, html: &str) -> Vec<FoundLink> {
    let lower = html.to_ascii_lowercase();
    let base = attribute_after(&lower, html, "<base", "href")
        .and_then(|href| page.join(&decode_entities(&href)).ok())
        .unwrap_or_else(|| page.clone());
    let mut seen = std::collections::HashSet::new();
    let mut links = Vec::new();
    let mut at = 0;
    while let Some(offset) = lower[at..].find('<') {
        let start = at + offset;
        let end = lower[start..].find('>').map_or(lower.len(), |i| start + i);
        let tag = &html[start..end];
        let tag_lower = &lower[start..end];
        at = end.max(start + 1);
        let skip = ["<base", "<link", "<script", "<meta", "<!--"];
        if skip.iter().any(|prefix| tag_lower.starts_with(prefix)) {
            continue;
        }
        for name in ["href", "src"] {
            let Some(value) = attribute(tag_lower, tag, name) else {
                continue;
            };
            let Ok(mut url) = base.join(decode_entities(&value).trim()) else {
                continue;
            };
            if !matches!(url.scheme(), "http" | "https") {
                continue;
            }
            url.set_fragment(None);
            if !seen.insert(url.to_string()) {
                continue;
            }
            let text = if tag_lower.starts_with("<a") {
                anchor_text(&html[at..])
            } else {
                String::new()
            };
            links.push(FoundLink { url, text });
        }
    }
    links
}

fn attribute_after(lower: &str, html: &str, tag: &str, name: &str) -> Option<String> {
    let start = lower.find(tag)?;
    let end = lower[start..].find('>').map_or(lower.len(), |i| start + i);
    attribute(&lower[start..end], &html[start..end], name)
}

/// The value of `name=` inside one tag (quoted or bare).
fn attribute(tag_lower: &str, tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(offset) = tag_lower[from..].find(name) {
        let index = from + offset;
        from = index + name.len();
        let before = tag_lower[..index].chars().next_back();
        if !before.is_some_and(char::is_whitespace) {
            continue;
        }
        let rest = tag_lower[from..].trim_start();
        if !rest.starts_with('=') {
            continue;
        }
        let value_start = tag.len() - rest.len() + 1;
        let value = tag[value_start..].trim_start();
        return Some(match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split(quote).next()?.to_owned(),
            _ => value
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()?
                .to_owned(),
        });
    }
    None
}

/// Visible text up to `</a>`, tags removed, at most 200 characters.
fn anchor_text(after: &str) -> String {
    let end = after.to_ascii_lowercase().find("</a").unwrap_or(0);
    let mut text = String::new();
    let mut in_tag = false;
    for c in after[..end].chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

fn decode_entities(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn extracts_links_relative_to_the_page() {
        let html = r#"<html><head><link href="/style.css"><script src="/app.js"></script></head>
            <body><a class="x" href="files/a.zip">Arşiv <b>A</b></a>
            <A HREF='/b.pdf?x=1&amp;y=2#top'>B</A> <a href=c.html>C</a>
            <img data-src="no.png" src="//cdn.example.org/i.png"> <a href="mailto:x@y">m</a>
            <a href="files/a.zip">again</a></body></html>"#;
        let links = extract_links(&url("https://example.com/dir/index.html"), html);
        let urls: Vec<_> = links.iter().map(|l| l.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://example.com/dir/files/a.zip",
                "https://example.com/b.pdf?x=1&y=2",
                "https://example.com/dir/c.html",
                "https://cdn.example.org/i.png",
            ]
        );
        assert_eq!(links[0].text, "Arşiv A");
    }

    #[test]
    fn base_href_changes_the_root() {
        let html = r#"<base href="https://mirror.example.net/pub/"><a href="x.iso">x</a>"#;
        let links = extract_links(&url("https://example.com/"), html);
        assert_eq!(
            links[0].url.as_str(),
            "https://mirror.example.net/pub/x.iso"
        );
    }

    #[test]
    fn filters_files_and_pages() {
        let options = GrabOptions {
            extensions: "zip, .PDF".into(),
            ..GrabOptions::default()
        };
        assert!(options.wants_file(&url("https://a.com/x.ZIP")));
        assert!(!options.wants_file(&url("https://a.com/x.mp3")));
        assert!(!options.wants_file(&url("https://a.com/page.html")));
        assert!(GrabOptions::default().wants_file(&url("https://a.com/x.mp3")));
        let start = url("https://www.a.com/");
        assert!(options.follows(&start, &url("https://a.com/docs/")));
        assert!(!options.follows(&start, &url("https://b.com/docs/")));
        assert!(!options.follows(&start, &url("https://a.com/x.zip")));
    }
}
