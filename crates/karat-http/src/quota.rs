//! The allowance of one process for large bodies (DEV-82), split in two so that small requests do not wait behind large
//! ones: tokio's [`Semaphore`] serves waiters in order, so one large request at the head of the queue would hold
//! everything that arrives after it even if there is enough left for them.

use tokio::sync::{AcquireError, Semaphore, SemaphorePermit};

/// Requests up to `total / SMALL_SHARE` use the small share.
const SMALL_SHARE: usize = 32;

struct Part {
    permits: Semaphore,
    size: usize,
}

impl Part {
    const fn new(size: usize) -> Self {
        Self {
            permits: Semaphore::const_new(size),
            size,
        }
    }
}

pub struct Quota {
    small: Part,
    large: Part,
}

impl Quota {
    /// A quarter of `total` for small requests, the rest for large ones.
    pub const fn new(total: usize) -> Self {
        Self {
            small: Part::new(total / 4),
            large: Part::new(total - total / 4),
        }
    }

    /// `n` counts as a small request.
    pub const fn is_small(&self, n: usize) -> bool {
        n <= (self.small.size + self.large.size) / SMALL_SHARE
    }

    /// The share for `n`, and `n` clamped to that share so that even the largest request is certain to get a turn.
    fn part(&self, n: usize, large: bool) -> (&Semaphore, u32) {
        let small = !large && self.is_small(n);
        let part = if small { &self.small } else { &self.large };
        let n = u32::try_from(n.min(part.size)).unwrap_or(u32::MAX);
        (&part.permits, n)
    }

    /// Wait until `n` fits in its share.
    pub async fn take(&'static self, n: usize) -> Result<SemaphorePermit<'static>, AcquireError> {
        let (permits, n) = self.part(n, false);
        permits.acquire_many(n).await
    }

    /// [`Quota::take`] that always queues for the large share.
    pub async fn take_large(
        &'static self,
        n: usize,
    ) -> Result<SemaphorePermit<'static>, AcquireError> {
        let (permits, n) = self.part(n, true);
        permits.acquire_many(n).await
    }

    /// [`Quota::take`] without waiting: `None` if it does not fit yet.
    pub fn try_take(&'static self, n: usize) -> Option<SemaphorePermit<'static>> {
        let (permits, n) = self.part(n, false);
        permits.try_acquire_many(n).ok()
    }

    /// What is left of the small and the large share.
    #[cfg(test)]
    pub fn available(&self) -> [usize; 2] {
        [&self.small, &self.large].map(|part| part.permits.available_permits())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn small_does_not_queue_behind_large() {
        let quota: &'static Quota = Box::leak(Box::new(Quota::new(3200)));
        assert_eq!(quota.available(), [800, 2400]);
        // Clamped to the large share.
        let whole = quota.take(1_000_000).await.unwrap();
        assert_eq!(quota.available(), [800, 0]);
        let queued = tokio::spawn(quota.take(101));
        tokio::task::yield_now().await;
        let limit = Duration::from_secs(10);
        let small = tokio::time::timeout(limit, quota.take(100)).await;
        let small = small.unwrap().unwrap();
        assert_eq!(quota.available(), [700, 0]);
        assert!(!queued.is_finished());
        drop(whole);
        let queued = tokio::time::timeout(limit, queued).await.unwrap();
        assert_eq!(queued.unwrap().unwrap().num_permits(), 101);
        drop(small);
        assert_eq!(quota.available(), [800, 2400]);
    }

    #[tokio::test]
    async fn large_share_on_request_and_without_waiting() {
        let quota: &'static Quota = Box::leak(Box::new(Quota::new(3200)));
        assert!(quota.is_small(100) && !quota.is_small(101));
        let small = quota.take_large(100).await.unwrap();
        assert_eq!(quota.available(), [800, 2300]);
        let large = quota.try_take(2300).unwrap();
        assert!(quota.try_take(101).is_none());
        assert_eq!(quota.try_take(100).unwrap().num_permits(), 100);
        drop((small, large));
        assert_eq!(quota.available(), [800, 2400]);
    }
}
