//! Messages exchanged between extension, native host and app (JSON, camelCase).

use serde::{Deserialize, Serialize};

/// What the extension asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Request {
    /// Is the app reachable, and does it want browser downloads?
    Ping,
    /// Open or focus the main window of an already running instance.
    Show,
    /// Hand a download over to the app.
    Download(BrowserDownload),
    /// List the qualities of a media stream or video page (answer in `Response::media`).
    Inspect(MediaRequest),
    /// Start the quality `MediaRequest::choice`.
    Grab(MediaRequest),
    /// Links of a page ("download all") or of the selection, for the user to pick from.
    Links(LinkBatch),
}

/// Links collected from a page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LinkBatch {
    pub page_url: String,
    pub title: Option<String>,
    pub user_agent: Option<String>,
    pub links: Vec<PageLink>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageLink {
    pub url: String,
    /// The link's text or an image's alt text.
    pub text: Option<String>,
    /// `Cookie` header for the link's site.
    pub cookies: Option<String>,
}

/// A media element the extension found on a page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaRequest {
    /// `file`, `hls`, `dash` or `page`.
    pub kind: String,
    pub url: String,
    /// Page title, used as the file name.
    pub title: Option<String>,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
    /// Choice id from the `inspect` answer (only for `grab`).
    pub choice: Option<String>,
}

/// A download captured in the browser, with what is needed to repeat the request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserDownload {
    pub url: String,
    pub file_name: Option<String>,
    pub referrer: Option<String>,
    /// `Cookie` header value for the URL, read by the extension.
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
}

/// The answer to every request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub ok: bool,
    /// Whether the user wants browser downloads captured (settings → browser integration).
    #[serde(default)]
    pub capture: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The quality list of an `inspect` request (`{title, choices}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<serde_json::Value>,
}

impl Response {
    pub const fn ok(capture: bool) -> Self {
        Self {
            ok: true,
            capture,
            error: None,
            media: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            capture: false,
            error: Some(message.into()),
            media: None,
        }
    }
}

/// One line from the native host to the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub token: String,
    pub request: Request,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_request_uses_extension_field_names() {
        let json = r#"{"type":"download","url":"https://a.test/f.zip","fileName":"f.zip","cookies":"a=1"}"#;
        let request: Request = serde_json::from_str(json).unwrap();
        assert_eq!(
            request,
            Request::Download(BrowserDownload {
                url: "https://a.test/f.zip".into(),
                file_name: Some("f.zip".into()),
                cookies: Some("a=1".into()),
                ..BrowserDownload::default()
            })
        );
        let ping: Request = serde_json::from_str(r#"{"type":"ping"}"#).unwrap();
        assert_eq!(ping, Request::Ping);
    }

    #[test]
    fn link_batches() {
        let json = r#"{"type":"links","pageUrl":"https://a.test/","title":"A","links":[{"url":"https://a.test/x.zip","text":"X"}]}"#;
        let request: Request = serde_json::from_str(json).unwrap();
        let Request::Links(batch) = request else {
            panic!("not a link batch");
        };
        assert_eq!(batch.page_url, "https://a.test/");
        assert_eq!(batch.links[0].text.as_deref(), Some("X"));
        assert_eq!(batch.links[0].cookies, None);
    }

    #[test]
    fn media_requests() {
        let json = r#"{"type":"grab","kind":"hls","url":"https://a.test/m.m3u8","title":"T","userAgent":"UA","choice":"hls-0"}"#;
        let request: Request = serde_json::from_str(json).unwrap();
        assert_eq!(
            request,
            Request::Grab(MediaRequest {
                kind: "hls".into(),
                url: "https://a.test/m.m3u8".into(),
                title: Some("T".into()),
                user_agent: Some("UA".into()),
                choice: Some("hls-0".into()),
                ..MediaRequest::default()
            })
        );
    }

    #[test]
    fn error_response_omits_nothing_needed() {
        let text = serde_json::to_string(&Response::error("x")).unwrap();
        assert_eq!(text, r#"{"ok":false,"capture":false,"error":"x"}"#);
    }
}
