//! Turns for large sanitises (K-M6-36, K-M6-40, DEV-82). Sanitising is called from synchronous code (`msgprint`, saving
//! a document), its cost is linear in the number of nodes, and at [`crate::limits::HTML_NODES`] it reaches about one
//! second and 180 MB. Large ones run without holding up a tokio worker, and the number of nodes of all running ones is
//! limited.

use super::SanitizeError;
use crate::busy::in_place;
use crate::ctx::THREAD_STACK;
use crate::limits::{HTML_NODES_IN_FLIGHT, HTML_WAIT, HTML_WAITERS};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The allowance of one process.
pub(super) static TURN: Turn = Turn::new(HTML_NODES_IN_FLIGHT, HTML_WAITERS, HTML_WAIT);

pub(super) struct Turn {
    max: usize,
    max_waiting: usize,
    wait: Duration,
    state: Mutex<InUse>,
    freed: Condvar,
}

struct InUse {
    nodes: usize,
    waiting: usize,
}

struct Permit<'a> {
    turn: &'a Turn,
    nodes: usize,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.turn.lock().nodes -= self.nodes;
        self.turn.freed.notify_all();
    }
}

impl Turn {
    const fn new(max: usize, max_waiting: usize, wait: Duration) -> Self {
        Self {
            max,
            max_waiting,
            wait,
            state: Mutex::new(InUse {
                nodes: 0,
                waiting: 0,
            }),
            freed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, InUse> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `f` once `nodes` nodes fit in the allowance, and hold that share until `f` finishes. `f` must not
    /// ask for another turn. `waited`: microseconds that this request has already spent waiting.
    pub(super) fn run<T: Send>(
        &self,
        nodes: usize,
        waited: &AtomicU64,
        f: impl FnOnce() -> T + Send,
    ) -> Result<T, SanitizeError> {
        in_place(true, || {
            let _permit = self.take(nodes, waited)?;
            on_own_thread(f)
        })
    }

    /// Blocks this thread until its turn comes. Waiters are limited, both in number and in time, because every
    /// waiter uses one tokio blocking thread.
    fn take(&self, nodes: usize, waited: &AtomicU64) -> Result<Permit<'_>, SanitizeError> {
        let nodes = nodes.min(self.max);
        let mut state = self.lock();
        if state.nodes + nodes > self.max {
            if state.waiting >= self.max_waiting {
                return Err(SanitizeError::Busy);
            }
            state.waiting += 1;
            let left = self
                .wait
                .saturating_sub(Duration::from_micros(waited.load(Relaxed)));
            let started = Instant::now();
            let full = |s: &mut InUse| s.nodes + nodes > self.max;
            let (after, timeout) = self
                .freed
                .wait_timeout_while(state, left, full)
                .unwrap_or_else(PoisonError::into_inner);
            state = after;
            state.waiting -= 1;
            let micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            waited.fetch_add(micros, Relaxed);
            if timeout.timed_out() {
                return Err(SanitizeError::Busy);
            }
        }
        state.nodes += nodes;
        Ok(Permit { turn: self, nodes })
    }
}

/// Run `f` on a new thread and wait for its result. glibc keeps freed memory in the arena of the thread that
/// used it, so if `f` ran directly on the request thread, every thread that has ever sanitised a large document
/// would hold on to the size of one tree. The arena of a finished thread is reused by the next thread. Its stack is as
/// large as the stack of a request thread.
fn on_own_thread<T: Send>(f: impl FnOnce() -> T + Send) -> Result<T, SanitizeError> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("karat-html".to_owned())
            .stack_size(THREAD_STACK)
            .spawn_scoped(scope, f)
            .map_err(|_| SanitizeError::Busy)?
            .join()
            .or_else(|panic| std::panic::resume_unwind(panic))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::sync::mpsc;

    /// Nodes in use and number of waiters.
    fn in_use(turn: &Turn) -> (usize, usize) {
        let state = turn.lock();
        (state.nodes, state.waiting)
    }

    /// A request that has never waited.
    fn fresh() -> AtomicU64 {
        AtomicU64::new(0)
    }

    const SHORT: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn budget_and_waiters_are_limited() {
        let turn = Turn::new(100, 1, SHORT);
        let first = turn.take(60, &fresh()).unwrap();
        // Does not fit: wait, then give up.
        let started = Instant::now();
        assert_eq!(turn.take(41, &fresh()).err(), Some(SanitizeError::Busy));
        assert!(started.elapsed() >= SHORT);
        // What fits does not wait, and its share is returned when it finishes, also on a panic.
        assert_eq!(turn.run(40, &fresh(), || 7), Ok(7));
        let fail = || -> usize { panic!("panic in a test") };
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            turn.run(40, &fresh(), fail)
        }));
        assert!(caught.is_err());
        assert_eq!(turn.lock().nodes, 60);
        drop(first);
        // Larger than the whole allowance is still served, alone.
        let whole = turn.take(1000, &fresh()).unwrap();
        assert_eq!(turn.lock().nodes, 100);
        assert_eq!(turn.take(1, &fresh()).err(), Some(SanitizeError::Busy));
        drop(whole);
        assert_eq!(in_use(&turn), (0, 0));
    }

    /// Waiting time adds up: once it is used up, the next text of the same request no longer waits, but one that
    /// fits is still served.
    #[test]
    fn wait_time_is_summed() {
        let turn = Turn::new(100, 1, LONG);
        let first = turn.take(60, &fresh()).unwrap();
        let waited = AtomicU64::new(u64::try_from((LONG - SHORT).as_micros()).unwrap());
        for _ in 0..2 {
            let started = Instant::now();
            assert_eq!(turn.run(41, &waited, || 7), Err(SanitizeError::Busy));
            assert!(started.elapsed() < LONG / 2);
            assert!(Duration::from_micros(waited.load(Relaxed)) >= LONG);
        }
        assert_eq!(turn.run(40, &waited, || 7), Ok(7));
        drop(first);
    }

    #[test]
    fn waiters_served_and_excess_rejected() {
        let turn = Turn::new(100, 1, LONG);
        let first = turn.take(100, &fresh()).unwrap();
        std::thread::scope(|s| {
            let waiter = s.spawn(|| turn.run(100, &fresh(), || 7));
            while turn.lock().waiting == 0 {
                std::thread::yield_now();
            }
            let started = Instant::now();
            assert_eq!(turn.run(1, &fresh(), || 7), Err(SanitizeError::Busy));
            assert!(started.elapsed() < LONG / 2);
            drop(first);
            assert_eq!(waiter.join().unwrap(), Ok(7));
        });
        assert_eq!(in_use(&turn), (0, 0));
    }

    fn multi_thread(workers: usize) -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(workers)
            .build()
            .unwrap()
    }

    #[test]
    fn on_every_runtime() {
        let turn: &'static Turn = Box::leak(Box::new(Turn::new(100, 1, SHORT)));
        let check = || {
            let caller = std::thread::current().id();
            let (used, worker) = turn
                .run(60, &fresh(), || {
                    (turn.lock().nodes, std::thread::current().id())
                })
                .unwrap();
            assert_eq!(used, 60);
            assert_ne!(
                worker, caller,
                "tree memory does not stay in the arena of the request thread"
            );
        };
        check();
        let current = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        current.block_on(async { check() });
        let multi = multi_thread(1);
        multi.block_on(async { check() });
        multi.block_on(async {
            tokio::spawn(async move { check() }).await.unwrap();
            tokio::task::spawn_blocking(check).await.unwrap();
        });
        assert_eq!(turn.lock().nodes, 0);
    }

    /// With one worker, another task still runs while large work or a waiter for a turn blocks its thread.
    #[test]
    fn worker_keeps_serving() {
        let turn: &'static Turn = Box::leak(Box::new(Turn::new(100, 1, LONG)));
        let (tx, rx) = mpsc::channel::<()>();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        multi_thread(1).block_on(async move {
            let heavy = tokio::spawn(async move {
                turn.run(100, &fresh(), move || {
                    started_tx.send(()).unwrap();
                    rx.recv_timeout(LONG).is_ok()
                })
            });
            started_rx.await.unwrap();
            let waiter = tokio::spawn(async move { turn.run(100, &fresh(), || 7) });
            // This task is spawned, so it needs a free worker.
            let free = tokio::spawn(async move {
                while turn.lock().waiting == 0 {
                    tokio::task::yield_now().await;
                }
                tx.send(()).unwrap();
            });
            assert_eq!(heavy.await.unwrap(), Ok(true));
            free.await.unwrap();
            assert_eq!(waiter.await.unwrap(), Ok(7));
        });
    }
}
