use serde::{Deserialize, Serialize};

/// End marker of a stream whose size was not announced.
pub const UNBOUNDED: u64 = u64::MAX;

/// Half-open byte range `[start, end)`. `end == UNBOUNDED` means the end is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ByteRange {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
}

impl ByteRange {
    /// `start > end` yields an empty range (`start..start`) rather than panicking.
    pub const fn new(start: u64, end: u64) -> Self {
        if start > end {
            Self { start, end: start }
        } else {
            Self { start, end }
        }
    }

    pub const fn len(self) -> u64 {
        self.end - self.start
    }

    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }

    pub const fn is_bounded(self) -> bool {
        self.end != UNBOUNDED
    }

    /// HTTP `Range` header value. HTTP ranges are inclusive, hence `end - 1`.
    pub fn to_http_header(self) -> String {
        if self.is_bounded() {
            format!("bytes={}-{}", self.start, self.end - 1)
        } else {
            format!("bytes={}-", self.start)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_uses_inclusive_end() {
        assert_eq!(ByteRange::new(0, 100).to_http_header(), "bytes=0-99");
        assert_eq!(ByteRange::new(50, UNBOUNDED).to_http_header(), "bytes=50-");
    }

    #[test]
    fn inverted_range_is_empty() {
        let range = ByteRange::new(10, 5);
        assert!(range.is_empty());
        assert_eq!(range.len(), 0);
    }
}
