//! Test helpers for the Inline queue, for all stages (docs/m5/interfaces.md part 1, M5-D1 a): other stages can
//! enqueue from wave 1 on and run their jobs in tests without a worker.
//!
//! A job runs in a new `Ctx` with a new transaction (another connection, like the upstream worker), so the data a job
//! reads must already be committed by the test `Ctx`; a job enqueued from a transaction that is not committed yet stays
//! pending (or is dropped on rollback). Tests that do not want to commit use `EnqueueRequest { now: true, .. }`
//! (directly in the caller's transaction).

use crate::inline::{InlineQueue, job_ctx_maker};
use karat_core::jobs::{JobQueue, queue_missing};
use karat_core::{Ctx, FrappeResult};
use karat_http::registry::Registry;
use std::sync::Arc;

/// Install an [`InlineQueue`] holding the jobs registered in `reg` into `ctx.ext` (replaces `bridge::install` for a
/// test `Ctx` outside the pipeline), as `Arc<dyn JobQueue>` and as `Arc<InlineQueue>` (read by [`drain`] to count
/// jobs). Returns the queue for inspection (`InlineQueue::queued`, `InlineQueue::executed`).
pub fn install(ctx: &mut Ctx, reg: &Registry) -> Arc<InlineQueue> {
    let q = Arc::new(InlineQueue::from_registry(reg, 1));
    ctx.ext.insert::<Arc<dyn JobQueue>>(q.clone());
    ctx.ext.insert(q.clone());
    q
}

fn executed(ctx: &Ctx) -> usize {
    ctx.ext
        .get::<Arc<InlineQueue>>()
        .map_or(0, |q| q.executed(&ctx.site.name))
}

/// Run all Inline queue jobs of the `ctx` site until the queue is empty; return the number of jobs run.
///
/// The order is the same as the request runner of `karat-http`: after-commit items that are ready in `ctx.db` (after
/// `commit_and_chain`/`rollback_and_chain`) run first (`karat_http::after_commit::run_ready`: `Enqueue` is pushed and
/// then run, also `Realtime`/`Invalidate`/`Job`), then the remaining queued jobs of the site (e.g. those pushed
/// directly through `JobQueue::push`). Nested jobs (enqueued from inside a job) run too. Without an installed
/// `JobQueue`: the composition error `queue_missing`. The number of jobs is counted through the queue that [`install`]
/// set up (with a queue from `bridge::install` only: jobs still run, the result is 0); a queue other than Inline (Redis
/// S10) runs nothing here. The "waiting for commit" dedup record of `ctx` is not touched here: its life cycle is tied
/// to its after-commit item (G1C-1 review G1; `drain` used to clear it and hid records left behind after a rollback).
pub async fn drain(ctx: &mut Ctx) -> FrappeResult<usize> {
    let Some(queue) = ctx.ext.get::<Arc<dyn JobQueue>>().cloned() else {
        return Err(queue_missing("karat_jobs::testing::drain"));
    };
    let before = executed(ctx);
    karat_http::after_commit::run_ready(ctx, &job_ctx_maker).await;
    queue.after_push(ctx).await;
    Ok(executed(ctx).saturating_sub(before))
}
