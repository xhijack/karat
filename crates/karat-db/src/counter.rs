//! NFR-4: number of queries per request for the `tracing` span.
//!
//! Not every query goes through the request transaction ([`crate::Tx`]): a cold cache is read before `Ctx` exists
//! (`singles::get_detached`), `Session.update` is written after the response through a detached connection
//! ([`crate::execute_conn`]), and the Socket.IO identity lookup runs outside the Frappe cycle. So the span's query
//! count is kept here, not in [`crate::Tx`]: [`QueryCounter`] is installed as a task-local by the owner of the span
//! (`karat_http::trace_request`, work after the response, Socket.IO CONNECT), and every query helper of this crate
//! (`sql`, `execute`, `sql_conn`, `execute_conn`) increments it. A spawned task does not inherit the task-local; a
//! caller that moves request work to another task uses [`QueryCounter::current`] and then
//! [`QueryCounter::scope`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

tokio::task_local! {
    static COUNTER: QueryCounter;
}

/// Shared query counter for one span.
#[derive(Debug, Clone, Default)]
pub struct QueryCounter(Arc<AtomicU64>);

impl QueryCounter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of queries since the counter was created.
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// The counter active in this task, if any.
    pub fn current() -> Option<QueryCounter> {
        COUNTER.try_with(Clone::clone).ok()
    }

    /// Run `fut` with this counter active.
    pub fn scope<F: Future>(self, fut: F) -> impl Future<Output = F::Output> {
        COUNTER.scope(self, fut)
    }
}

/// Add one query to the active counter (without a counter: no-op, e.g. tests or CLI commands).
pub(crate) fn note_query() {
    let _ = COUNTER.try_with(|c| c.0.fetch_add(1, Ordering::Relaxed));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn queries_counted_in_scope_and_rescoped_child_tasks() {
        let counter = QueryCounter::new();
        counter
            .clone()
            .scope(async {
                note_query();
                note_query();
                let inner = QueryCounter::current();
                assert!(inner.is_some());
                // A new task does not inherit the task-local; the caller installs the same counter again.
                let handle = tokio::spawn(async move {
                    note_query();
                    if let Some(c) = inner {
                        c.scope(async { note_query() }).await;
                    }
                });
                assert!(handle.await.is_ok());
            })
            .await;
        assert_eq!(counter.get(), 3);
        // Outside a scope: no counter, no-op.
        note_query();
        assert!(QueryCounter::current().is_none());
        assert_eq!(counter.get(), 3);
    }
}
