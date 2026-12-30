//! The Inline queue (`KARAT_JOBS_BACKEND=inline`, the default until the S10 switch `658f1a7`, now an option and the
//! queue of DB tests; M5-D9 g): counterpart of `frappe.enqueue` (`utils/background_jobs.py:enqueue`) that runs the job
//! **in-process after the commit**, before the response, in a new transaction per job. This is the current DEV-29
//! behaviour (the M3-D4 after-commit runner) for callers of `ctx.enqueue`:
//!
//! - steps 1-13 go through [`karat_core::jobs::run_enqueue`] (dedup, `create_job_id`, `now`, `_check_queue_size`,
//!   `enqueue_after_commit`), same as the S10 Redis queue;
//! - every job becomes one `AfterCommit::Job` in the caller's transaction: the `karat-http` runner
//!   (`after_commit::run_ready`) runs it after the commit, FIFO, with a bridged `Ctx` made by the runner and turned
//!   into a job `Ctx` (`after_commit_jobs::as_job_ctx`: without a request, `frappe.local.job`); commit on success,
//!   rollback and log on failure; the after-commit queue of the job `Ctx` (realtime, nested enqueues) is appended to
//!   the runner's queue, so the order is the same as upstream's FIFO worker. Dropped on rollback;
//! - a direct enqueue is tied to the commit too (DEV-29: upstream pushes to Redis before the commit and the job still
//!   runs even if the request rolls back) and marks the request `flags.commit` so that GET/QUERY does not drop it
//!   (precedent `update_last_synced_on`, `karat-desk/src/nav/widgets.rs`); its result is still `Some(job_id)`;
//! - job status: a direct enqueue is `queued` from the enqueue until it is run (ids waiting for the commit are recorded
//!   in the caller's `Ctx`, because upstream has already put them in Redis), `started` while it runs.
//!   `enqueue_after_commit` is not `queued` before the commit (upstream `frappe.db.after_commit.add(enqueue_call)`: not
//!   in Redis yet, so the dedup `get_job` does not see it). The "waiting for commit" record is tied to its
//!   `AfterCommit::Job` item (G1C-1 of review G1, K-M5-20): it is released when the item is dropped by a rollback
//!   (`database.py:rollback` -> `after_commit.reset()`) and when the job starts to run, so that a dedup after a
//!   rollback or after the job has finished in the same `Ctx` is accepted as upstream (`background_jobs.py:enqueue`
//!   164-180: only a job that is `queued`/`started` in Redis blocks; a finished job is deleted and then enqueued
//!   again). A finished/failed job is dropped from the store right away: its only readers (the dedup of `enqueue`,
//!   `is_job_enqueued`) treat `finished`/`failed` the same as a job that does not exist (`job.delete()` and then
//!   enqueue again). The remaining timing difference (same as the S10 Redis queue, with the runner at the end of the
//!   request): an `enqueue_after_commit` job that was committed in the middle of the handler is not visible as `queued`
//!   until the runner pushes it at the end of the request. The RQ Job list is empty with this queue;
//! - an envelope that is pushed directly through `JobQueue::push` (not through `run_enqueue`) is stored and run by
//!   `after_push` ([`InlineQueue::drain_site`]);
//! - a failed job is only logged with `tracing::error!` like the current DEV-29 runner; the `background_job` Error Log
//!   (extended DEV-37), deadlock retries, timeouts, and the at-least-once worker belong to S9/S10.

use karat_core::after_commit::{AfterCommit, Job};
use karat_core::ctx::GUEST;
use karat_core::jobs::{
    EnqueueRequest, JobEnvelope, JobId, JobQueue, JobStatus, QueueName, run_enqueue,
};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_http::pipeline::check_hook_app_installed;
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// One job in the Inline store.
#[derive(Debug)]
struct Entry {
    /// The envelope for a job that was pushed directly (`push`); `None` for a `run_enqueue` job (carried by
    /// `AfterCommit::Job`).
    env: Option<JobEnvelope>,
    queue: QueueName,
    status: JobStatus,
}

/// The store per site (key = the site name `frappe.local.site`).
#[derive(Debug, Default)]
struct SiteJobs {
    /// The queue order of directly pushed jobs (`at_front` in front).
    queue: VecDeque<JobId>,
    /// Job `queued`/`started`.
    jobs: HashMap<JobId, Entry>,
    /// A `push` drain is running for this site (in this process).
    draining: bool,
    /// The number of jobs that have been run (read by [`crate::testing::drain`]).
    executed: usize,
}

type State = Arc<Mutex<HashMap<String, SiteJobs>>>;

/// The ids of jobs that were enqueued directly by this `Ctx` and still wait for the commit or the runner (dedup within
/// one request), in `ctx.ext`, with the number of items per id. Every record is owned by one [`PendingMark`] that its
/// `AfterCommit::Job` item carries (G1C-1): item dropped by a rollback = record released; job starts to run = record
/// released.
#[derive(Debug, Default, Clone)]
pub(crate) struct InlinePending(Arc<Mutex<HashMap<JobId, usize>>>);

impl InlinePending {
    fn contains(&self, id: &JobId) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .is_some_and(|n| *n > 0)
    }
}

/// One "waiting for commit" record of [`InlinePending`]; released on drop (the `AfterCommit::Job` item is dropped by a
/// rollback, or the job starts to run in [`run_job`]).
struct PendingMark {
    set: InlinePending,
    id: JobId,
}

impl Drop for PendingMark {
    fn drop(&mut self) {
        let mut set = self
            .set
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = set.get_mut(&self.id) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                set.remove(&self.id);
            }
        }
    }
}

/// The in-process job queue (see the module docs). One instance per process, installed by the composition through
/// `Registry::job_queue` ([`crate::install`]).
#[derive(Debug)]
pub struct InlineQueue {
    specs: HashMap<String, Arc<JobSpec>>,
    site_count: usize,
    state: State,
}

fn lock(state: &State) -> MutexGuard<'_, HashMap<String, SiteJobs>> {
    // Every mutation completes under one lock, so the content stays consistent even if another thread panics.
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Mark a job as `started` (created if it does not exist yet: a `run_enqueue` job is only recorded when it starts).
fn mark_started(state: &State, site: &str, id: &JobId, queue: QueueName) {
    let mut sites = lock(state);
    let s = sites.entry(site.to_owned()).or_default();
    match s.jobs.get_mut(id) {
        Some(e) => e.status = JobStatus::Started,
        None => {
            s.jobs.insert(
                id.clone(),
                Entry {
                    env: None,
                    queue,
                    status: JobStatus::Started,
                },
            );
        }
    }
}

/// Job finished/failed: dropped from the store (see the module docs), the count goes up.
fn mark_done(state: &State, site: &str, id: &JobId) {
    let mut sites = lock(state);
    let s = sites.entry(site.to_owned()).or_default();
    s.jobs.remove(id);
    s.executed += 1;
}

impl InlineQueue {
    /// A queue with a copy of the jobs registered in `reg` (`Registry::jobs`; called after all feature crates have
    /// registered) and `site_count` for the `_check_queue_size` limit (`_site_count`).
    pub fn from_registry(reg: &Registry, site_count: usize) -> Self {
        Self {
            specs: reg.jobs().map(|s| (s.method.clone(), s.clone())).collect(),
            site_count,
            state: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// The number of `queued` jobs of the site `site` (in the queue `queue`, or all queues) that are recorded in the
    /// store (`q.count`).
    pub fn queued(&self, site: &str, queue: Option<QueueName>) -> usize {
        lock(&self.state).get(site).map_or(0, |s| {
            s.jobs
                .values()
                .filter(|e| e.status == JobStatus::Queued)
                .filter(|e| queue.is_none_or(|q| e.queue == q))
                .count()
        })
    }

    /// The number of jobs of the site `site` that this queue has run.
    pub fn executed(&self, site: &str) -> usize {
        lock(&self.state).get(site).map_or(0, |s| s.executed)
    }

    fn mark_pending(ctx: &mut Ctx, id: &JobId) -> PendingMark {
        let set = match ctx.ext.get::<InlinePending>() {
            Some(p) => p.clone(),
            None => {
                let p = InlinePending::default();
                ctx.ext.insert(p.clone());
                p
            }
        };
        *set.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(id.clone())
            .or_default() += 1;
        PendingMark {
            set,
            id: id.clone(),
        }
    }

    /// One `AfterCommit::Job` per job (see the module docs); the item carries `mark` (direct enqueue) so that the
    /// "waiting for commit" record is released together with the item.
    fn defer(&self, ctx: &mut Ctx, env: JobEnvelope, mark: Option<PendingMark>) {
        let state = self.state.clone();
        let spec = self.specs.get(&env.method).cloned();
        let method = env.method.clone();
        let user = env.user.clone();
        ctx.db.after_commit(AfterCommit::Job(Job::new(
            method,
            user,
            move |jctx: &mut Ctx| Box::pin(run_job(jctx, state, spec, env, mark)),
        )));
    }

    /// Start a `push` drain of the site if none is running.
    fn try_begin(&self, site: &str) -> bool {
        let mut sites = lock(&self.state);
        let s = sites.entry(site.to_owned()).or_default();
        if s.draining {
            return false;
        }
        s.draining = true;
        true
    }

    /// Finish the drain; `true` if the queue is empty. Checked under the same lock, so that a push that saw
    /// `draining` just before it was released is not left behind.
    fn end(&self, site: &str) -> bool {
        let mut sites = lock(&self.state);
        match sites.get_mut(site) {
            Some(s) => {
                s.draining = false;
                s.queue.is_empty()
            }
            None => true,
        }
    }

    /// Take the next queued `push` job and mark it `started`.
    fn next(&self, site: &str) -> Option<JobEnvelope> {
        let mut sites = lock(&self.state);
        let s = sites.get_mut(site)?;
        while let Some(id) = s.queue.pop_front() {
            if let Some(e) = s.jobs.get_mut(&id)
                && e.status == JobStatus::Queued
                && let Some(env) = e.env.clone()
            {
                e.status = JobStatus::Started;
                return Some(env);
            }
        }
        None
    }

    /// Run all jobs that were pushed directly through [`JobQueue::push`] for the site of `parent` until the queue is
    /// empty, with `parent` as the parent of the job `Ctx` (`after_commit_jobs::job_ctx_for`, bridges are inherited). A
    /// nested drain and a concurrent drain of another request for the same site do not start a second round: the
    /// running round takes their new jobs. Returns the number of jobs that were run.
    pub async fn drain_site(&self, parent: &mut Ctx) -> usize {
        let site = parent.site.name.clone();
        let mut ran = 0usize;
        loop {
            if !self.try_begin(&site) {
                break;
            }
            let mut guard = DrainGuard {
                queue: self,
                site: &site,
                active: true,
            };
            while let Some(env) = self.next(&site) {
                self.execute(parent, env).await;
                ran += 1;
            }
            guard.active = false;
            if self.end(&site) {
                break;
            }
        }
        ran
    }

    /// One `push` job (port of the parts of `execute_job` that matter for Inline): a `Ctx` without a request as the
    /// enqueuer, the registered handler, commit on success, rollback and log on failure, then the after-commit queue of
    /// the job `Ctx`.
    async fn execute(&self, parent: &mut Ctx, env: JobEnvelope) {
        let mut jctx = karat_http::after_commit_jobs::job_ctx_for(parent, &env);
        if jctx.user_type.is_none() && jctx.user != GUEST {
            fill_user_type(&mut jctx).await;
        }
        let spec = self.specs.get(&env.method).cloned();
        let result = call(spec, &mut jctx, &env.method, env.kwargs.clone()).await;
        mark_done(&self.state, &env.site, &env.id);
        match result {
            Ok(()) => {
                if let Err(e) = jctx.db.commit_and_chain().await {
                    tracing::error!(method = %env.method, job_id = %env.id, error = %e, "inline job commit failed");
                }
            }
            Err(err) => {
                tracing::error!(
                    method = %env.method,
                    job_id = %env.id,
                    exc_type = err.exc.name(),
                    error = %err,
                    "inline job failed"
                );
                if let Err(e) = jctx.db.rollback_and_chain().await {
                    tracing::error!(method = %env.method, error = %e, "inline job rollback failed");
                }
            }
        }
        karat_http::after_commit::run_ready(&mut jctx, &job_ctx_maker).await;
    }
}

/// The `Ctx` builder for the `AfterCommit::Job` items of a job `Ctx` (runner `after_commit::run_ready`): the runner's
/// job `Ctx` (`after_commit::job_ctx`) with the parent's bridges inherited.
pub(crate) fn job_ctx_maker(parent: &Ctx, user: &str) -> Ctx {
    let mut j = karat_http::after_commit::job_ctx(parent, user);
    karat_http::after_commit_jobs::inherit_bridges(parent, &mut j);
    j
}

/// The registered job handler on `jctx` (`frappe.call(method, **kwargs)` in `execute_job`); the return value is dropped
/// (Inline does not store the RQ result).
async fn call(
    spec: Option<Arc<JobSpec>>,
    jctx: &mut Ctx,
    method: &str,
    kwargs: Map<String, Json>,
) -> FrappeResult<()> {
    check_hook_app_installed(jctx, method).await?;
    match spec {
        Some(spec) => (spec.handler)(jctx, kwargs).await.map(|_| ()),
        None => Err(unknown_job(method)),
    }
}

/// The body of the `AfterCommit::Job` of one `run_enqueue` job: the runner's `Ctx` becomes a job `Ctx`, status
/// `started` (the "waiting for commit" record `mark` is released: from here on the shared store records it), the
/// handler, then it is dropped from the store. Commit/rollback and the error log are done by the runner (DEV-29).
async fn run_job(
    jctx: &mut Ctx,
    state: State,
    spec: Option<Arc<JobSpec>>,
    env: JobEnvelope,
    mark: Option<PendingMark>,
) -> FrappeResult<()> {
    karat_http::after_commit_jobs::as_job_ctx(jctx, &env);
    if jctx.user_type.is_none() && jctx.user != GUEST {
        fill_user_type(jctx).await;
    }
    mark_started(&state, &env.site, &env.id, env.queue);
    drop(mark);
    let result = call(spec, jctx, &env.method, env.kwargs).await;
    mark_done(&state, &env.site, &env.id);
    if result.is_ok() {
        tracing::info!(method = %env.method, job_id = %env.id, "inline job finished");
    }
    result
}

/// Release the `draining` marker if the drain round stops without going through [`InlineQueue::end`] (panic in a
/// handler).
struct DrainGuard<'a> {
    queue: &'a InlineQueue,
    site: &'a str,
    active: bool,
}

impl Drop for DrainGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            self.queue.end(self.site);
        }
    }
}

/// The enqueuer's `User.user_type` for the job `Ctx` (`frappe.set_user(user)`; `is_system_user` reads
/// `get_cached_value("User", user, "user_type")`). If it cannot be read: it stays `None` and is logged.
async fn fill_user_type(jctx: &mut Ctx) {
    let user = jctx.user.clone();
    let res = match jctx.db.conn().await {
        Ok(conn) => {
            sqlx::query_scalar::<_, Option<String>>(
                "select user_type from `tabUser` where name = ?",
            )
            .bind(&user)
            .fetch_optional(conn)
            .await
        }
        Err(e) => Err(e),
    };
    match res {
        Ok(t) => jctx.user_type = t.flatten(),
        Err(e) => tracing::warn!(user = %user, error = %e, "job user_type cannot be read"),
    }
}

/// `frappe.get_attr(method)` for a method that was not registered through `Registry::job` (composition error: every
/// caller of `ctx.enqueue` registers its handler).
fn unknown_job(method: &str) -> FrappeError {
    FrappeError::new(
        ExcType::ImportError,
        format!("Karat: job {method} is not registered (Registry::job)"),
    )
}

impl JobQueue for InlineQueue {
    fn enqueue<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, FrappeResult<Option<JobId>>> {
        Box::pin(run_enqueue(self, ctx, req))
    }

    /// Store an envelope as `queued` (`at_front` in front) for [`InlineQueue::drain_site`]. A `job_id` that is already
    /// queued is overwritten without a second queue entry (V1: the RQ hash is overwritten).
    fn push<'a>(&'a self, site: &'a Site, env: JobEnvelope) -> BoxFuture<'a, FrappeResult<()>> {
        {
            let mut sites = lock(&self.state);
            let s = sites.entry(site.name.clone()).or_default();
            let id = env.id.clone();
            let at_front = env.at_front;
            let already = s
                .jobs
                .get(&id)
                .is_some_and(|e| e.status == JobStatus::Queued && e.env.is_some());
            s.jobs.insert(
                id.clone(),
                Entry {
                    queue: env.queue,
                    env: Some(env),
                    status: JobStatus::Queued,
                },
            );
            if !already {
                if at_front {
                    s.queue.push_front(id);
                } else {
                    s.queue.push_back(id);
                }
            }
        }
        Box::pin(async { Ok(()) })
    }

    fn job_status<'a>(
        &'a self,
        ctx: &'a Ctx,
        id: &'a JobId,
    ) -> BoxFuture<'a, FrappeResult<Option<JobStatus>>> {
        let stored = lock(&self.state)
            .get(&ctx.site.name)
            .and_then(|s| s.jobs.get(id))
            .map(|e| e.status);
        let pending = ctx
            .ext
            .get::<InlinePending>()
            .is_some_and(|p| p.contains(id));
        let status = stored.or(pending.then_some(JobStatus::Queued));
        Box::pin(async move { Ok(status) })
    }

    fn delete_job<'a>(&'a self, ctx: &'a Ctx, id: &'a JobId) -> BoxFuture<'a, FrappeResult<()>> {
        if let Some(s) = lock(&self.state).get_mut(&ctx.site.name) {
            s.jobs.remove(id);
            s.queue.retain(|q| q != id);
        }
        Box::pin(async { Ok(()) })
    }

    fn queue_len<'a>(&'a self, ctx: &'a Ctx, queue: QueueName) -> BoxFuture<'a, FrappeResult<u64>> {
        let n = u64::try_from(self.queued(&ctx.site.name, Some(queue))).unwrap_or(u64::MAX);
        Box::pin(async move { Ok(n) })
    }

    fn site_count(&self) -> usize {
        self.site_count
    }

    fn call_now<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        method: &'a str,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            check_hook_app_installed(ctx, method).await?;
            match self.specs.get(method).cloned() {
                Some(spec) => (spec.handler)(ctx, kwargs).await,
                None => Err(unknown_job(method)),
            }
        })
    }

    /// A direct enqueue is tied to the commit (DEV-29, see the module docs) and the request is marked `flags.commit`;
    /// the id is recorded as "waiting for commit" for the dedup (upstream already has it in Redis), released together
    /// with its `AfterCommit::Job` item.
    fn push_now<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        env: JobEnvelope,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        let mark = Self::mark_pending(ctx, &env.id);
        self.defer(ctx, env, Some(mark));
        ctx.flags.commit = true;
        Box::pin(async { Ok(()) })
    }

    /// `enqueue_after_commit`: one `AfterCommit::Job` without a "waiting for commit" record (G1C-1: upstream's
    /// `frappe.db.after_commit.add(enqueue_call)` has not put the job in Redis yet, so a dedup before the commit does
    /// not see it and a rollback drops it).
    fn defer_after_commit(&self, ctx: &mut Ctx, env: JobEnvelope) {
        self.defer(ctx, env, None);
    }

    fn after_push<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.drain_site(ctx).await;
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::testing;
    use karat_core::RequestHead;
    use std::sync::LazyLock;

    /// The execution record of the tests: (tag, event). Every test uses its own tag (tests run in parallel).
    static LOG: LazyLock<Mutex<Vec<(String, String)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

    fn log(tag: &str, what: String) {
        LOG.lock().unwrap().push((tag.to_owned(), what));
    }

    fn seen(tag: &str) -> Vec<String> {
        LOG.lock()
            .unwrap()
            .iter()
            .filter(|(t, _)| t == tag)
            .map(|(_, w)| w.clone())
            .collect()
    }

    fn tag_of(kwargs: &Map<String, Json>) -> String {
        kwargs
            .get("tag")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    /// Records the user, the request, and `frappe.local.job`.
    fn record<'a>(
        ctx: &'a mut Ctx,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            let job = ctx.job().map(|j| j.method.clone()).unwrap_or_default();
            log(
                &tag_of(&kwargs),
                format!(
                    "record n={} user={} none={} job={job}",
                    kwargs.get("n").cloned().unwrap_or(Json::Null),
                    ctx.user,
                    ctx.request.is_none()
                ),
            );
            Ok(Some(Json::from("ok")))
        })
    }

    /// Fails with ValidationError.
    fn fail<'a>(
        _ctx: &'a mut Ctx,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            log(&tag_of(&kwargs), "fail".into());
            Err(FrappeError::new(ExcType::ValidationError, "failed"))
        })
    }

    /// Enqueues the job `record` from inside a job (nested enqueue).
    fn nested<'a>(
        ctx: &'a mut Ctx,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            log(&tag_of(&kwargs), "nested".into());
            let mut r = EnqueueRequest::new("karat.test.record");
            r.kwargs.insert("tag".into(), Json::from(tag_of(&kwargs)));
            r.kwargs.insert("n".into(), Json::from(99));
            ctx.enqueue(r).await?;
            Ok(None)
        })
    }

    fn registry() -> Registry {
        let mut reg = Registry::default();
        reg.job(JobSpec::new("karat.test.record", record));
        reg.job(JobSpec::new("karat.test.fail", fail));
        reg.job(JobSpec::new("karat.test.nested", nested));
        reg
    }

    /// [`bare_ctx`] with the app `karat`, which owns the test jobs, installed.
    fn ctx(method: &str) -> Ctx {
        let c = bare_ctx(method);
        karat_db::globals::prime_installed_apps(&c.site, vec!["frappe".into(), "karat".into()]);
        c
    }

    fn bare_ctx(method: &str) -> Ctx {
        // A lazy pool that never connects: the test handlers do not touch the DB, and a commit without an open
        // transaction does not open a connection.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(Site::with_memory_cache(
            "inline.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        let mut c = Ctx::new(
            site,
            RequestHead::for_test(method, "/api/method/x", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        );
        c.set_user("Administrator", Some("System User".into()));
        c
    }

    fn req(method: &'static str, tag: &str, n: i64) -> EnqueueRequest {
        let mut r = EnqueueRequest::new(method);
        r.kwargs.insert("tag".into(), Json::from(tag));
        r.kwargs.insert("n".into(), Json::from(n));
        r
    }

    /// `frappe/__init__.py:get_attr` (1143-1147) before the handler: an app that is not installed on this site is
    /// rejected, also for a path without a handler, except during `in_install`/`in_uninstall`. A path `frappe.*` does
    /// not read `installed_apps` (in [`bare_ctx`] that read fails because there is no DB).
    #[tokio::test]
    async fn job_app_must_be_installed() {
        let mut reg = registry();
        reg.job(JobSpec::new("app_lain.tasks.record_job", record));
        reg.job(JobSpec::new("frappe.uji.record_job", record));
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &reg);
        let kwargs = |tag: &str| req("x", tag, 1).kwargs;
        for method in ["app_lain.tasks.record_job", "app_lain.tasks.tidak_ada"] {
            let e = q.call_now(&mut c, method, kwargs("app")).await.unwrap_err();
            assert_eq!(e.exc, ExcType::AppNotInstalledError, "{method}: {e:?}");
            assert_eq!(e.message, "App app_lain is not installed");
        }
        c.enqueue(req("app_lain.tasks.record_job", "app", 2))
            .await
            .unwrap();
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert!(seen("app").is_empty());

        c.flags.in_install = Some("app_lain".into());
        q.call_now(&mut c, "app_lain.tasks.record_job", kwargs("app"))
            .await
            .unwrap();
        c.flags.in_install = None;
        c.flags.in_uninstall = true;
        q.call_now(&mut c, "app_lain.tasks.record_job", kwargs("app"))
            .await
            .unwrap();
        assert_eq!(seen("app").len(), 2);

        let mut c = bare_ctx("POST");
        let q = testing::install(&mut c, &reg);
        q.call_now(&mut c, "frappe.uji.record_job", kwargs("app-frappe"))
            .await
            .unwrap();
        assert_eq!(seen("app-frappe").len(), 1);
    }

    /// A direct enqueue and `enqueue_after_commit` are deferred until the commit (DEV-29), then run once with
    /// a `Ctx` without a request as the enqueuer; a direct enqueue marks `flags.commit` and returns the job id.
    #[tokio::test]
    async fn job_runs_after_commit() {
        let mut c = ctx("GET");
        let q = testing::install(&mut c, &registry());
        let id = c
            .enqueue(req("karat.test.record", "commit", 1))
            .await
            .unwrap();
        assert!(id.is_some());
        assert!(
            c.flags.commit,
            "GET is marked for commit so that the job is not dropped"
        );
        let mut r = req("karat.test.record", "commit", 2);
        r.enqueue_after_commit = true;
        assert_eq!(c.enqueue(r).await.unwrap(), None);
        assert!(seen("commit").is_empty());
        assert_eq!(
            testing::drain(&mut c).await.unwrap(),
            0,
            "not committed yet"
        );
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 2);
        assert_eq!(
            seen("commit"),
            [
                "record n=1 user=Administrator none=true job=karat.test.record",
                "record n=2 user=Administrator none=true job=karat.test.record"
            ]
        );
        assert_eq!(q.queued("inline.localhost", None), 0);
        assert_eq!(testing::drain(&mut c).await.unwrap(), 0);
    }

    /// A rollback drops the job (DEV-29, `enqueue_after_commit`; `database.py:rollback` -> `after_commit.reset()`).
    #[tokio::test]
    async fn rollback_discards_job() {
        let mut c = ctx("POST");
        testing::install(&mut c, &registry());
        let mut r = req("karat.test.record", "rollback", 1);
        r.enqueue_after_commit = true;
        c.enqueue(r).await.unwrap();
        c.db.rollback_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 0);
        assert!(seen("rollback").is_empty());
    }

    const DEDUP_ID: &str = "dedup-g1c1:inline.localhost:x";

    fn dedup_req(tag: &str, n: i64, after_commit: bool) -> EnqueueRequest {
        let mut r = req("karat.test.record", tag, n);
        r.job_id = Some(DEDUP_ID.into());
        r.deduplicate = true;
        r.enqueue_after_commit = after_commit;
        r
    }

    async fn status(c: &Ctx, q: &InlineQueue) -> Option<JobStatus> {
        let id = karat_core::jobs::create_job_id("inline.localhost", Some(DEDUP_ID)).unwrap();
        q.job_status(c, &id).await.unwrap()
    }

    /// G1C-1 (review G1, K-M5-20), `enqueue_after_commit` + dedup: not `queued` before the commit (upstream
    /// `background_jobs.py:enqueue` 250-253 defers `enqueue_call` to `frappe.db.after_commit`, so `get_job` does not
    /// see it yet), a rollback drops it, and a dedup enqueue after the rollback is accepted and runs once after the
    /// commit.
    #[tokio::test]
    async fn dedup_after_rollback_accepted_after_commit() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        assert_eq!(c.enqueue(dedup_req("g1c1-a", 1, true)).await.unwrap(), None);
        assert_eq!(status(&c, &q).await, None, "not queued before the commit");
        c.db.rollback_and_chain().await.unwrap();
        assert_eq!(status(&c, &q).await, None);
        c.enqueue(dedup_req("g1c1-a", 2, true)).await.unwrap();
        assert_eq!(c.db.after_commit_queue().pending_len(), 1, "diterima");
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert_eq!(
            seen("g1c1-a"),
            ["record n=2 user=Administrator none=true job=karat.test.record"]
        );
        assert_eq!(status(&c, &q).await, None);
    }

    /// G1C-1, direct enqueue + dedup: `queued` until it is run (upstream already has it in Redis); a rollback drops the
    /// job (DEV-29) and its "waiting for commit" record, so a dedup enqueue after that is accepted and the job runs
    /// once (upstream: the first job stays in Redis and runs once, the second is blocked by the dedup; the number of
    /// executions is the same).
    #[tokio::test]
    async fn dedup_after_rollback_accepted_immediately() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        assert!(
            c.enqueue(dedup_req("g1c1-b", 1, false))
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(status(&c, &q).await, Some(JobStatus::Queued));
        assert_eq!(
            c.enqueue(dedup_req("g1c1-b", 9, false)).await.unwrap(),
            None,
            "dedup within the request"
        );
        c.db.rollback_and_chain().await.unwrap();
        assert_eq!(
            status(&c, &q).await,
            None,
            "the record is released on rollback"
        );
        assert!(
            c.enqueue(dedup_req("g1c1-b", 2, false))
                .await
                .unwrap()
                .is_some()
        );
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert_eq!(
            seen("g1c1-b"),
            ["record n=2 user=Administrator none=true job=karat.test.record"]
        );
    }

    /// G1C-1: after the job has finished, the same `job_id` can be enqueued again in the same `Ctx` (upstream
    /// `background_jobs.py:enqueue` 176-178: a finished/failed job is deleted and then enqueued again); also for a
    /// failed job.
    #[tokio::test]
    async fn same_job_id_allowed_again_after_finish() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        assert!(
            c.enqueue(dedup_req("g1c1-c", 1, false))
                .await
                .unwrap()
                .is_some()
        );
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert_eq!(status(&c, &q).await, None, "finished = not queued");
        assert!(
            c.enqueue(dedup_req("g1c1-c", 2, false))
                .await
                .unwrap()
                .is_some()
        );
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        // A failed job does not block the next dedup either.
        let mut f = req("karat.test.fail", "g1c1-c", 0);
        f.job_id = Some(DEDUP_ID.into());
        f.deduplicate = true;
        assert!(c.enqueue(f).await.unwrap().is_some());
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert!(
            c.enqueue(dedup_req("g1c1-c", 3, true))
                .await
                .unwrap()
                .is_none()
        );
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert_eq!(
            seen("g1c1-c"),
            [
                "record n=1 user=Administrator none=true job=karat.test.record",
                "record n=2 user=Administrator none=true job=karat.test.record",
                "fail",
                "record n=3 user=Administrator none=true job=karat.test.record"
            ]
        );
    }

    /// G1C-1: two `enqueue_after_commit` + dedup with the same `job_id` in one transaction are both deferred (the dedup
    /// before the commit does not see the first one), then both run after the commit: upstream calls
    /// `enqueue_call` twice (RQ's `enqueue_job` pushes the id twice; whether the RQ worker runs it twice is
    /// verified by S10 in the OE, K-M5-22).
    #[tokio::test]
    async fn two_after_commit_in_one_transaction_both_deferred() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        c.enqueue(dedup_req("g1c1-d", 1, true)).await.unwrap();
        c.enqueue(dedup_req("g1c1-d", 2, true)).await.unwrap();
        assert_eq!(c.db.after_commit_queue().pending_len(), 2);
        assert_eq!(status(&c, &q).await, None);
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 2);
        assert_eq!(seen("g1c1-d").len(), 2);
    }

    /// Dedup within one request: the same job_id waiting for the commit counts as `queued` (upstream already has it in
    /// Redis).
    #[tokio::test]
    async fn dedup_within_request() {
        let mut c = ctx("POST");
        testing::install(&mut c, &registry());
        for n in [1, 2] {
            let mut r = req("karat.test.record", "dedup", n);
            r.job_id = Some("chart-last-synced:inline.localhost:x".into());
            r.deduplicate = true;
            let got = c.enqueue(r).await.unwrap();
            assert_eq!(got.is_some(), n == 1, "n={n}");
        }
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        assert_eq!(seen("dedup").len(), 1);
        // After it has run the job is no longer queued: the next dedup enqueue is accepted.
        let mut r = req("karat.test.record", "dedup", 3);
        r.job_id = Some("chart-last-synced:inline.localhost:x".into());
        r.deduplicate = true;
        assert!(c.enqueue(r).await.unwrap().is_some());
    }

    /// A failed job is only logged and does not stop the next job; an unregistered method = a recorded failure;
    /// a nested enqueue from inside a job is run in the same drain.
    #[tokio::test]
    async fn failed_nested_and_unregistered() {
        let mut c = ctx("POST");
        testing::install(&mut c, &registry());
        c.enqueue(req("karat.test.fail", "mix", 0)).await.unwrap();
        c.enqueue(req("karat.test.tidak_ada", "mix", 0))
            .await
            .unwrap();
        c.enqueue(req("karat.test.nested", "mix", 0)).await.unwrap();
        c.enqueue(req("karat.test.record", "mix", 1)).await.unwrap();
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 5);
        assert_eq!(
            seen("mix"),
            [
                "fail",
                "nested",
                "record n=1 user=Administrator none=true job=karat.test.record",
                "record n=99 user=Administrator none=true job=karat.test.record"
            ]
        );
    }

    /// `at_front` puts the job at the front of the queue; a `push` with the same id does not duplicate the entry (V1).
    #[tokio::test]
    async fn at_front_and_push_same_id() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        let site = c.site.clone();
        let mk = |n: i64, front: bool, id: &str| JobEnvelope {
            id: JobId(format!("inline.localhost||{id}")),
            site: "inline.localhost".into(),
            method: "karat.test.record".into(),
            queue: QueueName::Default,
            timeout: 300,
            event: None,
            job_name: None,
            is_async: true,
            at_front: front,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs: req("karat.test.record", "front", n).kwargs,
        };
        q.push(&site, mk(1, false, "a")).await.unwrap();
        q.push(&site, mk(2, true, "b")).await.unwrap();
        q.push(&site, mk(3, false, "a")).await.unwrap();
        assert_eq!(q.queued("inline.localhost", Some(QueueName::Default)), 2);
        assert_eq!(q.queued("inline.localhost", Some(QueueName::Long)), 0);
        let mut probe = req("karat.test.record", "front", 0);
        probe.queue = QueueName::Default;
        probe.deduplicate = true;
        probe.job_id = Some("a".into());
        assert_eq!(
            c.enqueue(probe).await.unwrap(),
            None,
            "job a is queued: dedup"
        );
        assert_eq!(testing::drain(&mut c).await.unwrap(), 2);
        let s = seen("front");
        assert_eq!(s.len(), 2);
        assert!(s[0].starts_with("record n=2"), "{s:?}");
        assert!(
            s[1].starts_with("record n=3"),
            "envelope overwritten: {s:?}"
        );
    }

    /// `now=True`: the handler runs in the caller's `Ctx` (the request is still there), without a queue.
    #[tokio::test]
    async fn now_in_caller_ctx() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        let mut r = req("karat.test.record", "now", 7);
        r.now = true;
        assert_eq!(c.enqueue(r).await.unwrap(), None);
        assert_eq!(
            seen("now"),
            ["record n=7 user=Administrator none=false job="]
        );
        assert_eq!(q.queued("inline.localhost", None), 0);
        assert_eq!(c.db.after_commit_queue().pending_len(), 0);
        let mut r = req("karat.test.tidak_ada", "now", 0);
        r.now = true;
        let e = c.enqueue(r).await.unwrap_err();
        assert_eq!(e.exc, ExcType::ImportError);
    }

    /// Without an installed queue `drain` fails with a typed error.
    #[tokio::test]
    async fn drain_without_queue() {
        let mut c = ctx("POST");
        assert!(testing::drain(&mut c).await.is_err());
    }
}
