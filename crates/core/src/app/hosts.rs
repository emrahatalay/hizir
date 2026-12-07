//! Per-host connection limit: every download going to the same server shares one pool, and
//! changes to `Settings::max_per_host` apply immediately without restarting the engine.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use tokio::sync::Notify;

#[derive(Debug)]
struct HostPool {
    active: Mutex<usize>,
    notify: Notify,
}

/// Guard releasing one per-host connection slot when dropped.
#[derive(Debug)]
pub struct HostPermit {
    pool: Arc<HostPool>,
}

impl Drop for HostPermit {
    fn drop(&mut self) {
        let mut active = self
            .pool
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *active = active.saturating_sub(1);
        drop(active);
        self.pool.notify.notify_one();
    }
}

#[derive(Debug)]
pub struct HostLimiter {
    per_host: AtomicUsize,
    hosts: Mutex<HashMap<String, Arc<HostPool>>>,
}

impl HostLimiter {
    pub fn new(per_host: usize) -> Self {
        Self {
            per_host: AtomicUsize::new(per_host.max(1)),
            hosts: Mutex::new(HashMap::new()),
        }
    }

    /// Updates the per-host limit at runtime; wakes waiting workers when the ceiling grows.
    pub fn set_limit(&self, per_host: usize) {
        let next = per_host.max(1);
        let previous = self.per_host.swap(next, Ordering::AcqRel);
        if next > previous {
            let pools: Vec<Arc<HostPool>> = self
                .hosts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .values()
                .cloned()
                .collect();
            for pool in pools {
                pool.notify.notify_waiters();
            }
        }
    }

    pub async fn acquire(&self, host: &str) -> HostPermit {
        let pool = {
            let mut hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(hosts.entry(host.to_owned()).or_insert_with(|| {
                Arc::new(HostPool {
                    active: Mutex::new(0),
                    notify: Notify::new(),
                })
            }))
        };
        loop {
            let notified = pool.notify.notified();
            tokio::pin!(notified);
            // Enable before inspecting `active` so a release between the check and `.await`
            // is never missed.
            notified.as_mut().enable();
            {
                let mut active = pool.active.lock().unwrap_or_else(PoisonError::into_inner);
                if *active < self.per_host.load(Ordering::Acquire) {
                    *active += 1;
                    return HostPermit {
                        pool: Arc::clone(&pool),
                    };
                }
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn limits_connections_per_host_and_adjusts_dynamically() {
        let limiter = Arc::new(HostLimiter::new(2));
        let a = limiter.acquire("example.com").await;
        let _b = limiter.acquire("example.com").await;
        let _other = limiter.acquire("other.com").await;
        let third = tokio::time::timeout(Duration::from_millis(20), limiter.acquire("example.com"));
        assert!(third.await.is_err());

        // Raising the limit at runtime immediately unblocks waiting connections.
        limiter.set_limit(3);
        let _c = tokio::time::timeout(Duration::from_millis(50), limiter.acquire("example.com"))
            .await
            .expect("limit increase should allow a third permit");

        // Lowering the limit keeps existing connections alive while blocking new ones until
        // active connections drop below the new ceiling.
        limiter.set_limit(1);
        drop(a);
        let blocked =
            tokio::time::timeout(Duration::from_millis(20), limiter.acquire("example.com"));
        assert!(blocked.await.is_err());
    }
}
