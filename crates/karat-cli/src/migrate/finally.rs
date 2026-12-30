//! `try: ... finally: self.tearDown()` in `frappe/migrate.py:SiteMigration.run`: a panic and Ctrl-C must not skip
//! `tearDown`.
//!
//! Upstream receives Ctrl-C as `KeyboardInterrupt`. The `except Exception` in `atomic` and `execute_patch` does not
//! catch it, so `tearDown` runs at once, the transaction is closed without a commit, and click prints `Aborted!`. Here
//! [`crate::signals`] prints it and exits, after the registered cleaners are done: migrate's cleaner asks the
//! work to stop ([`Stop`]) and waits for its `tearDown`.

use crate::signals::{Guard, guarded};
use karat_core::{BoxFuture, Ctx, FrappeError};
use std::convert::Infallible;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::{Arc, mpsc};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::Notify;

/// Time limit for `tearDown` after a signal, so that a stuck Redis or DB does not hold the process.
const TEAR_DOWN_LIMIT: Duration = Duration::from_secs(30);

/// Stop request from a process signal.
#[derive(Debug, Clone, Default)]
pub(super) struct Stop(Arc<Notify>);

impl Stop {
    /// `fut` to its end; `None` if asked to stop first.
    pub(super) async fn unless_requested<T>(&self, fut: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            () = self.0.notified() => None,
            out = fut => Some(out),
        }
    }
}

type Cleanup = Box<dyn FnOnce() + Send>;
type Registered = Result<((), Guard), Infallible>;

/// Runs `job`; meanwhile a process signal requests `stop` and then waits for `job` to finish before the process exits.
pub(super) async fn finish_before_exit<T>(stop: &Stop, job: impl Future<Output = T>) -> T {
    finish_with(|cleanup| guarded(|| Ok(()), cleanup), stop, job).await
}

async fn finish_with<T>(
    register: impl FnOnce(Cleanup) -> Registered,
    stop: &Stop,
    job: impl Future<Output = T>,
) -> T {
    let (done, finished) = mpsc::channel::<()>();
    let requested = stop.0.clone();
    let guard = register(Box::new(move || {
        requested.notify_one();
        // Dropping `done` ends this wait.
        let _ = finished.recv_timeout(TEAR_DOWN_LIMIT);
    }));
    let out = async move {
        let _done = done;
        job.await
    }
    .await;
    // After a signal this line waits until the process exits.
    drop(guard);
    out
}

/// A panic becomes an ordinary error (rollback, `--skip-failing`, `tearDown`), like any Python exception; without this
/// the process dies in the middle of a migrate and the next sites are not processed.
pub(crate) struct CatchUnwind<'a, T = (), E = FrappeError>(pub(crate) BoxFuture<'a, Result<T, E>>);

/// Closes save or delete levels above `depth` after [`CatchUnwind`]: a panic inside them skips `leave_nested`
/// (K-M6-32), and without this the next work would run out of levels. An ordinary error has already closed its own
/// level.
pub(crate) fn close_nested(ctx: &mut Ctx, depth: u32) {
    while ctx.nested_depth() > depth {
        ctx.leave_nested();
    }
}

impl<T, E: From<FrappeError>> Future for CatchUnwind<'_, T, E> {
    type Output = Result<T, E>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let inner = self.0.as_mut();
        catch_unwind(AssertUnwindSafe(|| inner.poll(cx))).unwrap_or_else(|panic| {
            let text = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Poll::Ready(Err(FrappeError::internal(format!("panic: {text}")).into()))
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::signals::{Registry, Sig, fire, guarded_in};
    use karat_core::FrappeResult;
    use std::sync::Mutex;

    #[tokio::test]
    async fn panic_becomes_error() {
        async fn meledak() -> FrappeResult<()> {
            panic!("column {}", "hilang")
        }
        let err = CatchUnwind(Box::pin(meledak())).await.unwrap_err();
        assert!(err.to_string().contains("panic: column hilang"), "{err}");
        let done = CatchUnwind::<(), FrappeError>(Box::pin(async { Ok(()) }));
        assert!(done.await.is_ok());
    }

    /// A signal stops the work and the process may only exit after `tearDown`; without a signal nothing
    /// waits.
    #[tokio::test]
    async fn signal_waits_for_tear_down() {
        let reg: &'static Mutex<Registry> = Box::leak(Box::new(Mutex::new(Registry::new())));
        let log = Arc::new(Mutex::new(Vec::<&str>::new()));
        let list = |cleanup: Cleanup| guarded_in(reg, || Ok(()), cleanup);
        let stop = Stop::default();
        let done = finish_with(list, &stop, stop.unless_requested(async { 7 })).await;
        assert_eq!(done, Some(7));
        assert_eq!(reg.lock().unwrap().counts(), (0, 0));

        let stop = Stop::default();
        let (start, started) = mpsc::channel();
        let signal = std::thread::spawn({
            let log = log.clone();
            move || {
                started.recv().unwrap();
                let held = fire(reg, Sig::Int);
                log.lock().unwrap().push("keluar");
                drop(held);
            }
        });
        let job = async {
            let work = async {
                start.send(()).unwrap();
                std::future::pending::<()>().await;
            };
            assert_eq!(stop.unless_requested(work).await, None);
            tokio::time::sleep(Duration::from_millis(50)).await;
            log.lock().unwrap().push("tearDown");
        };
        finish_with(list, &stop, job).await;
        signal.join().unwrap();
        assert_eq!(*log.lock().unwrap(), ["tearDown", "keluar"]);
    }
}
