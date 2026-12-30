//! Long CPU work that must not hold up other requests.
//!
//! A tokio worker that is busy without awaiting can hold up all connections, not only the tasks on that worker: one
//! worker owns the wait for I/O, and while it is busy no other worker is woken to take its place. Three ways:
//! - [`in_place`]: synchronous code over borrowed data;
//! - [`Pace`]: an async loop that almost never really waits;
//! - `karat_http::tasks::blocking`: synchronous code whose data can be moved.

use tokio::runtime::{Handle, RuntimeFlavor};

/// From this number of rows on, in-memory processing of results uses [`in_place`]; below it, it takes only a few
/// milliseconds.
pub const MANY_ROWS: usize = 1_000;

/// Run `f` on this thread; if `many`, its tokio worker is first handed over to another thread (`block_in_place`).
///
/// `block_in_place` panics in a single-threaded runtime (some tests), so there, and outside a runtime, `f` runs
/// directly. It also panics in a `LocalSet`, which Karat does not use.
pub fn in_place<T>(many: bool, f: impl FnOnce() -> T) -> T {
    let multi =
        || Handle::try_current().is_ok_and(|h| h.runtime_flavor() == RuntimeFlavor::MultiThread);
    if many && multi() {
        tokio::task::block_in_place(f)
    } else {
        f()
    }
}

/// Yields turns: the worker is released to other tasks every [`Pace::EVERY`] steps.
#[derive(Debug, Default)]
pub struct Pace(usize);

impl Pace {
    pub const EVERY: usize = 256;

    pub async fn step(&mut self) {
        self.0 += 1;
        if self.0.is_multiple_of(Self::EVERY) {
            tokio::task::yield_now().await;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// The task that holds the only worker waits for another task for at most `wait`; true if that task got to run.
    async fn other_task_runs(many: bool, wait: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        let (ready, waiting) = tokio::sync::oneshot::channel();
        let busy = tokio::spawn(async move {
            let _ = ready.send(());
            in_place(many, || rx.recv_timeout(wait).is_ok())
        });
        let other = tokio::spawn(async move {
            let _ = waiting.await;
            tx.send(()).is_ok()
        });
        let _ = other.await;
        busy.await.unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn in_place_does_not_block_other_tasks() {
        assert!(other_task_runs(true, Duration::from_secs(20)).await);
        // Comparison: without handing over the worker, another task only runs after `f` gives up.
        assert!(!other_task_runs(false, Duration::from_millis(200)).await);
    }

    #[tokio::test]
    async fn in_place_on_single_thread_runtime() {
        assert_eq!(in_place(true, || 7), 7);
    }

    #[test]
    fn in_place_outside_runtime() {
        assert_eq!(in_place(true, || 7), 7);
    }

    /// A loop that never waits still gives others a turn, and only at steps that are multiples of `EVERY`.
    #[tokio::test]
    async fn pace_yields_turns() {
        let (tx, rx) = mpsc::channel();
        let other = tokio::spawn(async move { tx.send(()).is_ok() });
        let mut pace = Pace::default();
        for _ in 1..Pace::EVERY {
            pace.step().await;
        }
        assert!(rx.try_recv().is_err());
        pace.step().await;
        assert!(rx.try_recv().is_ok());
        assert!(other.await.unwrap());
    }
}
