//! Fixed-size write buffers recycled between the workers and the writer of one download.
//!
//! Without reuse every flush allocated a fresh, variably sized block (a `BytesMut` grown past
//! its capacity), and the system allocator kept the freed blocks fragmented: at 14 connections
//! about half the process memory was free-but-unreturned heap. With a pool every buffer has the
//! same size and lives for the whole download, so the count is bounded by
//! `workers + writer queue + 1` and nothing is churned.

use std::sync::{Mutex, PoisonError};

pub(crate) struct BufferPool {
    size: usize,
    free: Mutex<Vec<Vec<u8>>>,
}

impl BufferPool {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            free: Mutex::new(Vec::new()),
        }
    }

    pub const fn buffer_size(&self) -> usize {
        self.size
    }

    /// An empty buffer with exactly `size` capacity.
    pub fn take(&self) -> Vec<u8> {
        self.free
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop()
            .unwrap_or_else(|| Vec::with_capacity(self.size))
    }

    /// Returns a buffer for reuse; foreign-sized buffers are simply dropped.
    pub fn give(&self, mut buffer: Vec<u8>) {
        if buffer.capacity() != self.size {
            return;
        }
        buffer.clear();
        self.free
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(buffer);
    }

    #[cfg(test)]
    pub fn idle(&self) -> usize {
        self.free
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffers_are_reused_and_keep_their_size() {
        let pool = BufferPool::new(1024);
        let mut first = pool.take();
        assert_eq!(first.capacity(), 1024);
        first.extend_from_slice(&[1; 1024]);
        let address = first.as_ptr();
        pool.give(first);
        assert_eq!(pool.idle(), 1);
        let again = pool.take();
        assert_eq!(again.len(), 0);
        assert_eq!(again.as_ptr(), address, "the same allocation comes back");
        pool.give(Vec::with_capacity(10));
        assert_eq!(pool.idle(), 0, "foreign sizes are not kept");
    }
}
