use serde::{Deserialize, Serialize};
use url::Url;

/// Extra request header (cookie, referer, authorization...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// Describes a request to one source.
#[derive(Debug, Clone)]
pub struct SourceRequest {
    pub url: Url,
    pub headers: Vec<Header>,
}

/// Server validators that tell whether the source changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Validator {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Validator {
    pub fn is_empty(&self) -> bool {
        self.etag.is_none() && self.last_modified.is_none()
    }

    /// Compares the strong validator (`ETag`) if both have one, else `Last-Modified`.
    /// With nothing in common they count as matching; size is checked separately.
    pub fn matches(&self, other: &Self) -> bool {
        match (&self.etag, &other.etag) {
            (Some(a), Some(b)) => a == b,
            _ => match (&self.last_modified, &other.last_modified) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            },
        }
    }
}

/// What `probe` learned about a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteMeta {
    pub size: Option<u64>,
    pub accepts_ranges: bool,
    pub validator: Validator,
    pub file_name: Option<String>,
    /// Final address after redirects; later requests go here.
    pub effective_url: Url,
}

impl RemoteMeta {
    /// Do both sources serve the same file (mirror check)?
    pub fn same_content(&self, other: &Self) -> bool {
        self.size == other.size && self.validator.matches(&other.validator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validator(etag: Option<&str>, modified: Option<&str>) -> Validator {
        Validator {
            etag: etag.map(Into::into),
            last_modified: modified.map(Into::into),
        }
    }

    #[test]
    fn etag_wins_over_last_modified() {
        assert!(!validator(Some("a"), Some("x")).matches(&validator(Some("b"), Some("x"))));
        assert!(validator(Some("a"), Some("x")).matches(&validator(Some("a"), Some("y"))));
    }

    #[test]
    fn falls_back_to_last_modified() {
        assert!(!validator(None, Some("x")).matches(&validator(Some("a"), Some("y"))));
        assert!(validator(None, None).matches(&validator(Some("a"), None)));
    }
}
