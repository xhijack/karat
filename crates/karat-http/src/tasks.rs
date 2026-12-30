//! Tasks that are detached from the connection but must finish before the process stops (NFR-3, review finding RF2-4).
//!
//! Upstream is a WSGI application under gunicorn: the request cycle (`app.py:application`) and the callbacks of
//! `request.after_response` (`app.py:after_response_wrapper` -> `run_after_response_callbacks`, e.g. `Session.update`
//! from `sync_database`) run in the request's `ClosingIterator`, and gunicorn's graceful shutdown waits until the
//! worker has finished that request (`graceful_timeout`, default 30 seconds; the oracle does not change it). Karat runs
//! both in separate tokio tasks (request cycle: [`crate::pipeline::handle`], RF2-2; after-response:
//! [`crate::spawn_after_response`]), so those tasks are registered here and [`crate::serve`] waits for them after all
//! connections are done, before the runtime is dropped.
//!
//! The tracker is per process (one `karat serve` per process); tests that run several servers in one binary also
//! wait for the tasks of the other servers, limited by [`DRAIN_TIMEOUT`].

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

/// gunicorn's `graceful_timeout` (default 30 seconds): after that the worker is stopped by force.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);

static PENDING: AtomicUsize = AtomicUsize::new(0);
static IDLE: Notify = Notify::const_new();

/// Lowers the count when the task finishes, panics, or is dropped.
struct Pending;

impl Drop for Pending {
    fn drop(&mut self) {
        if PENDING.fetch_sub(1, Ordering::AcqRel) == 1 {
            IDLE.notify_waiters();
        }
    }
}

/// A `tokio::spawn` that [`drain`] waits for.
pub fn spawn<F>(fut: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    PENDING.fetch_add(1, Ordering::AcqRel);
    let guard = Pending;
    tokio::spawn(async move {
        let _guard = guard;
        fut.await
    })
}

/// The number of registered tasks that have not finished.
pub fn pending() -> usize {
    PENDING.load(Ordering::Acquire)
}

/// Wait until all registered tasks have finished, at most `timeout`. `false` if the timeout passes (the remaining tasks
/// stop with the runtime, like gunicorn workers that are stopped by force).
pub async fn drain(timeout: Duration) -> bool {
    let wait = async {
        loop {
            let idle = IDLE.notified();
            tokio::pin!(idle);
            idle.as_mut().enable();
            if pending() == 0 {
                return;
            }
            idle.await;
        }
    };
    tokio::time::timeout(timeout, wait).await.is_ok()
}

/// Synchronous CPU-heavy work (decoding/encoding images, review G2 C-1) on a tokio blocking thread, so that the async
/// workers that serve other requests are not held up. A panic inside becomes an internal error (500), not an abort.
pub async fn blocking<T, F>(f: F) -> karat_core::FrappeResult<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(karat_core::FrappeError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    #[tokio::test]
    async fn drain_waits_for_registered_tasks() {
        let done = Arc::new(AtomicBool::new(false));
        let d = done.clone();
        spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            d.store(true, Ordering::SeqCst);
        });
        assert!(drain(Duration::from_secs(5)).await);
        assert!(done.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn drain_stops_at_timeout() {
        let h = spawn(std::future::pending::<()>());
        assert!(!drain(Duration::from_millis(50)).await);
        h.abort();
        let _ = h.await;
        assert!(drain(Duration::from_secs(5)).await);
    }
}
