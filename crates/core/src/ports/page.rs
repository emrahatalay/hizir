use async_trait::async_trait;
use url::Url;

use crate::domain::{FetchError, Header};

/// Reads web pages for the site grabber.
#[async_trait]
pub trait PageSource: Send + Sync {
    /// The page's HTML and its final URL after redirects; `None` when it is not HTML.
    async fn page(
        &self,
        url: &Url,
        headers: &[Header],
    ) -> Result<Option<(Url, String)>, FetchError>;
}
