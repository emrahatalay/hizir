//! Picks a fetcher by URL scheme. A new protocol is a new `Fetcher` plus `register`.

use std::sync::Arc;

use url::Url;

use crate::ports::Fetcher;

#[derive(Default, Clone)]
pub struct FetcherRegistry {
    fetchers: Vec<Arc<dyn Fetcher>>,
}

impl std::fmt::Debug for FetcherRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FetcherRegistry")
            .field("count", &self.fetchers.len())
            .finish()
    }
}

impl FetcherRegistry {
    #[must_use]
    pub fn register(mut self, fetcher: Arc<dyn Fetcher>) -> Self {
        self.fetchers.push(fetcher);
        self
    }

    /// First match wins, so register more specific fetchers first.
    pub fn find(&self, url: &Url) -> Option<Arc<dyn Fetcher>> {
        self.fetchers
            .iter()
            .find(|fetcher| fetcher.supports(url))
            .cloned()
    }
}
