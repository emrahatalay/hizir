//! Per-host connection limit: every download going to the same server shares one pool.
//! Tokio's semaphore is FIFO, so waiters are served fairly, in order.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Debug)]
pub struct HostLimiter {
    per_host: usize,
    hosts: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl HostLimiter {
    pub fn new(per_host: usize) -> Self {
        Self {
            per_host: per_host.max(1),
            hosts: Mutex::new(HashMap::new()),
        }
    }

    pub async fn acquire(&self, host: &str) -> OwnedSemaphorePermit {
        let semaphore = {
            let mut hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(
                hosts
                    .entry(host.to_owned())
                    .or_insert_with(|| Arc::new(Semaphore::new(self.per_host))),
            )
        };
        loop {
            // The semaphore is never closed so this cannot fail; retry instead of panicking.
            if let Ok(permit) = Arc::clone(&semaphore).acquire_owned().await {
                return permit;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn limits_connections_per_host() {
        let limiter = HostLimiter::new(2);
        let _a = limiter.acquire("example.com").await;
        let _b = limiter.acquire("example.com").await;
        let _other = limiter.acquire("other.com").await;
        let third = tokio::time::timeout(Duration::from_millis(20), limiter.acquire("example.com"));
        assert!(third.await.is_err());
    }
}
