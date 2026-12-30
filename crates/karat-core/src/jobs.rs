//! Background job queue (FR-JOB-1, M5-D1 a, M5-D9): the equivalent of `frappe.enqueue`
//! (`utils/background_jobs.py:enqueue` 42-176) and `frappe.local.job` (`execute_job` 179-261).
//!
//! M5 skeleton (S1): contract types and the bridge trait [`JobQueue`] (the `RealtimeSink` pattern: `karat-core` does
//! not depend on Redis or on the `karat-http` job registry). The bodies (`Ctx::enqueue` steps 1-13 of jobs.md 2.1, the
//! Inline queue for `KARAT_JOBS_BACKEND=inline`, the Redis queue S10) belong to S5/S10. Signatures are pinned in
//! `docs/m5/interfaces.md`.
//!
//! Without a [`JobQueue`] installed in `ctx.ext` (tests, a `Ctx` outside the pipeline) [`crate::Ctx::enqueue`] fails
//! with a typed composition error ([`queue_missing`]), not fail-open: upstream is never silent either when the queue's
//! Redis is unreachable (`get_queue` -> `ConnectionError`, jobs.md 2.1 step 6).
//!
//! Body J0 (S5, M5-D9 b): steps 1-13 of `enqueue` are in [`run_enqueue`], one place for all queue providers. A provider
//! ([`JobQueue`]: the Inline queue of `karat-jobs` S5, the Redis queue S10) only fills in the storage primitives
//! (`job_status`, `delete_job`, `queue_len`, `call_now`, `push`, `push_now`, `defer_after_commit`) and then calls
//! [`run_enqueue`] from `JobQueue::enqueue`, so that dedup, `create_job_id`, `now`, `_check_queue_size`, and
//! `enqueue_after_commit` are exactly the same for every backend.

use crate::BoxFuture;
use crate::after_commit::AfterCommit;
use crate::config::SiteConfig;
use crate::ctx::Ctx;
use crate::error::{ExcType, FrappeError, FrappeResult};
use crate::messages::MsgPrint;
use crate::site::Site;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// `RQ_JOB_FAILURE_TTL` (`utils/background_jobs.py` 36): 7 days; `conf.rq_job_failure_ttl` overrides it.
pub const RQ_JOB_FAILURE_TTL: u64 = 7 * 24 * 60 * 60;
/// `RQ_FAILED_JOBS_LIMIT` (37): the failed registry is trimmed to this number (`truncate_failed_registry`).
pub const RQ_FAILED_JOBS_LIMIT: u64 = 1000;
/// `RQ_RESULTS_TTL` (38): the result of a finished job is kept for 10 minutes; `conf.rq_results_ttl` overrides it.
pub const RQ_RESULTS_TTL: u64 = 10 * 60;
/// `MAX_QUEUED_JOBS` (43): `enqueue` starts to fail with `QueueOverloaded` at this number (plus 50 per site).
pub const MAX_QUEUED_JOBS: i64 = 500;
/// `QUEUE_STARVATION_THRESHOLD` (46): `at_front_when_starved` switches to LIFO if the queue is longer than this.
pub const QUEUE_STARVATION_THRESHOLD: u64 = 16;
/// Start of the error message of a queue provider whose Redis is unreachable, like the name of the Python class.
pub const CONNECTION_ERROR: &str = "redis.exceptions.ConnectionError: ";

/// Queue name (`validate_queue`, `background_jobs.py` 616-621; `get_queues_timeout` 524-541: `short` 300,
/// `default` 300, `long` 1500). Custom queues from `conf.workers` are not supported (oracle: empty).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueName {
    Short,
    Default,
    Long,
}

impl QueueName {
    /// Order of `get_queues_timeout()` (also the default order of `karat worker`).
    pub const ALL: [QueueName; 3] = [QueueName::Short, QueueName::Default, QueueName::Long];

    pub fn as_str(self) -> &'static str {
        match self {
            QueueName::Short => "short",
            QueueName::Default => "default",
            QueueName::Long => "long",
        }
    }

    /// Inverse of [`QueueName::as_str`]; `None` for a name that `validate_queue` rejects.
    pub fn parse(name: &str) -> Option<QueueName> {
        QueueName::ALL.into_iter().find(|q| q.as_str() == name)
    }

    /// Default timeout `get_queues_timeout()[queue]` (seconds).
    pub fn default_timeout(self) -> u64 {
        match self {
            QueueName::Short | QueueName::Default => 300,
            QueueName::Long => 1500,
        }
    }
}

impl fmt::Display for QueueName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Job id made by `create_job_id` (`background_jobs.py` 728-735): `"<site>||<job_id with ':' -> '|'>"` or
/// `"<site>||<uuid4>"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub String);

impl JobId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `create_job_id(job_id)` (`utils/background_jobs.py` 728-740): an empty/`None` `job_id` -> `uuid4()`, otherwise `:`
/// is replaced with `|`; result `"<site>||<job_id>"` (`frappe.local.site` = site name). Example from the oracle:
/// `create_job_id("chart-last-synced:oracle.localhost:abc")` =
/// `oracle.localhost||chart-last-synced|oracle.localhost|abc` (jobs.md 2.1 step 3).
pub fn create_job_id(site: &str, job_id: Option<&str>) -> FrappeResult<JobId> {
    let raw = match job_id.filter(|j| !j.is_empty()) {
        Some(j) => j.replace(':', "|"),
        None => uuid4()?,
    };
    Ok(JobId(format!("{site}||{raw}")))
}

/// `str(uuid.uuid4())`: 36 lower-case characters `xxxxxxxx-xxxx-4xxx-[89ab]xxx-xxxxxxxxxxxx` from the OS CSPRNG.
pub fn uuid4() -> FrappeResult<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| FrappeError::internal(format!("uuid4: {e}")))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Job status (`rq.job.JobStatus`) read by `enqueue` (dedup) and `is_job_enqueued`; the string values equal those of RQ
/// (used by the virtual DocType RQ Job and the hashes of the Redis queue S10, jobs.md 7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Started,
    Finished,
    Failed,
    Deferred,
    Scheduled,
    Stopped,
    Canceled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Started => "started",
            JobStatus::Finished => "finished",
            JobStatus::Failed => "failed",
            JobStatus::Deferred => "deferred",
            JobStatus::Scheduled => "scheduled",
            JobStatus::Stopped => "stopped",
            JobStatus::Canceled => "canceled",
        }
    }

    /// Inverse of [`JobStatus::as_str`].
    pub fn parse(s: &str) -> Option<JobStatus> {
        [
            JobStatus::Queued,
            JobStatus::Started,
            JobStatus::Finished,
            JobStatus::Failed,
            JobStatus::Deferred,
            JobStatus::Scheduled,
            JobStatus::Stopped,
            JobStatus::Canceled,
        ]
        .into_iter()
        .find(|st| st.as_str() == s)
    }

    /// `is_job_enqueued`: `status in (JobStatus.QUEUED, JobStatus.STARTED)` (also the dedup condition of `enqueue`).
    pub fn is_enqueued(self) -> bool {
        matches!(self, JobStatus::Queued | JobStatus::Started)
    }
}

/// `validate_queue(queue)` (`utils/background_jobs.py` 626-644) for a queue name from outside (method argument, CLI): a
/// name not in `get_queues_timeout()` -> `frappe.throw(_("Queue should be one of {0}"))` (`ValidationError`, pending
/// red message). Custom queues from `conf.workers` are not supported (oracle: empty, jobs.md 2.1).
pub fn validate_queue(name: &str) -> FrappeResult<QueueName> {
    QueueName::parse(name).ok_or_else(|| {
        let names: Vec<&str> = QueueName::ALL.iter().map(|q| q.as_str()).collect();
        FrappeError::throw(
            ExcType::ValidationError,
            format!("Queue should be one of {}", names.join(", ")),
        )
    })
}

/// Limit of `_check_queue_size` (`utils/background_jobs.py` 796-814): `cint(frappe.conf.max_queued_jobs) or
/// MAX_QUEUED_JOBS`, plus `_site_count() * 50`.
pub fn max_queued_jobs(conf: &SiteConfig, site_count: usize) -> i64 {
    let base = match conf.int("max_queued_jobs") {
        Some(n) if n != 0 => n,
        _ => MAX_QUEUED_JOBS,
    };
    let sites = i64::try_from(site_count).unwrap_or(i64::MAX);
    base.saturating_add(sites.saturating_mul(50))
}

/// Arguments of `frappe.enqueue(method, queue="default", timeout=None, event=None, is_async=True, job_name=None,
/// now=False, enqueue_after_commit=False, *, on_success=None, on_failure=None, at_front=False, job_id=None,
/// deduplicate=False, at_front_when_starved=False, **kwargs)`. No M5 path uses `on_success`/`on_failure`
/// (the queue provider replicates the default `truncate_failed_registry`).
#[derive(Debug, Clone, PartialEq)]
pub struct EnqueueRequest {
    /// Dotted path of the method (a `method` string; for a callable: `"<module>.<qualname>"`), the key for
    /// `Registry::get_job`.
    pub method: Cow<'static, str>,
    pub queue: QueueName,
    /// `timeout`; `None` -> `get_queues_timeout()[queue] or 300`.
    pub timeout: Option<u64>,
    pub event: Option<String>,
    pub is_async: bool,
    pub job_name: Option<String>,
    pub now: bool,
    pub enqueue_after_commit: bool,
    pub at_front: bool,
    /// Raw `job_id` (before `create_job_id`).
    pub job_id: Option<String>,
    pub deduplicate: bool,
    pub at_front_when_starved: bool,
    /// [`JobEnvelope::max_attempts`].
    pub max_attempts: Option<u64>,
    /// `**kwargs` passed on to the method (insertion order).
    pub kwargs: Map<String, Json>,
}

impl EnqueueRequest {
    /// Default values of the `enqueue` signature for `method`.
    pub fn new(method: impl Into<Cow<'static, str>>) -> Self {
        Self {
            method: method.into(),
            queue: QueueName::Default,
            timeout: None,
            event: None,
            is_async: true,
            job_name: None,
            now: false,
            enqueue_after_commit: false,
            at_front: false,
            job_id: None,
            deduplicate: false,
            at_front_when_starved: false,
            max_attempts: None,
            kwargs: Map::new(),
        }
    }
}

/// Content of a job that is validated and ready to be pushed to the queue (the equivalent of `queue_args` + the options
/// of `enqueue_call`, jobs.md 2.1 steps 10-12). Serialised into the hash `<db>|karat:jobs:job:<id>`, field `envelope`
/// (jobs.md 7.2), and carried by [`crate::after_commit::AfterCommit::Enqueue`] for `enqueue_after_commit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobEnvelope {
    pub id: JobId,
    /// `frappe.local.site` (site name, not DB name).
    pub site: String,
    pub method: String,
    pub queue: QueueName,
    /// Seconds (the queue default is already filled in).
    pub timeout: u64,
    pub event: Option<String>,
    pub job_name: Option<String>,
    pub is_async: bool,
    pub at_front: bool,
    /// `frappe.session.user` at enqueue time; the job runs as this user.
    pub user: String,
    /// Maximum number of attempts of this job if lower than the site's `job_max_attempts` (DEV-47). 1 for a job whose
    /// result changes when it is run again from the start: a worker that dies halfway makes the job `failed`, as in RQ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<u64>,
    pub kwargs: Map<String, Json>,
}

/// `frappe.local.job` in the `Ctx` of a job (`execute_job`: `frappe.local.job = frappe._dict(site=..., method=...,
/// job_name=..., kwargs=..., user=..., after_job=...)`), installed by the job executor in `ctx.ext`; read through
/// [`crate::Ctx::job`].
#[derive(Debug, Clone, PartialEq)]
pub struct JobInfo {
    pub id: JobId,
    pub site: String,
    pub method: String,
    pub job_name: Option<String>,
    pub queue: QueueName,
    pub kwargs: Map<String, Json>,
    pub user: String,
}

/// Marker that the worker of this job has been asked to stop (SIGTERM), installed in the job's `ctx.ext`; read through
/// [`crate::Ctx::job_stopping`]. A long job that commits per part uses it to stop at a part boundary and
/// enqueue the rest before `--grace` runs out.
#[derive(Debug, Clone, Default)]
pub struct JobStop(Arc<AtomicBool>);

impl JobStop {
    pub fn request(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn requested(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// One worker process that serves the site (`frappe.get_all("RQ Worker")`, `core/doctype/rq_worker/rq_worker.py`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorkerInfo {
    pub name: String,
    /// `queue_type`: queue names separated by commas.
    pub queues: String,
    /// `failed_job_count` since the worker started.
    pub failed_jobs: u64,
    /// `utilization_percent` (`compute_utilization`): working time divided by the age of the worker, percent.
    pub utilization: f64,
    pub pid: u64,
    /// Start and last heartbeat, ms epoch; 0 when the worker does not report it.
    pub birth_ms: u64,
    pub seen_ms: u64,
    /// `successful_job_count` since the worker started.
    pub finished_jobs: u64,
    /// `total_working_time`, in ms.
    pub busy_ms: u64,
    /// `get_state()`: `busy` or `idle`.
    pub busy: bool,
    /// `get_current_job_id()`: the job of this site that has been running longest (a worker runs several at a time).
    pub current_job: Option<JobId>,
}

/// One job as the DocType RQ Job reads it (`rq.job.Job`, `core/doctype/rq_job/rq_job.py:serialize_job`). Times are ms
/// epoch.
#[derive(Debug, Clone, PartialEq)]
pub struct JobView {
    pub envelope: JobEnvelope,
    pub status: JobStatus,
    pub created_ms: u64,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub exc_info: Option<String>,
}

/// Queue bridge per site (the `RealtimeSink` pattern): installed in `ctx.ext` as `Arc<dyn JobQueue>` by the composition
/// in `karat-http`/`karat-cli`. A provider may add methods with a default body; changes to existing methods go through
/// ORCH (`docs/m5/interfaces.md`).
pub trait JobQueue: Send + Sync + 'static {
    /// `frappe.enqueue` steps 1-13 (jobs.md 2.1): dedup, `create_job_id`, `now`/`call_directly` (synchronous in the
    /// caller's transaction), `_check_queue_size` (`QueueOverloaded` 503), `enqueue_after_commit` (push
    /// [`crate::after_commit::AfterCommit::Enqueue`] and then `Ok(None)`), otherwise push at once. `Ok(None)` also for
    /// a dedup job that is already queued.
    ///
    /// A provider implements it with `Box::pin(run_enqueue(self, ctx, req))` ([`run_enqueue`]) and the primitives
    /// below.
    fn enqueue<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, FrappeResult<Option<JobId>>>;

    /// Push an envelope that was validated when `enqueue` was called, without another check (`enqueue_after_commit`
    /// after commit; the same `job_id` overwrites the hash, V1).
    fn push<'a>(&'a self, site: &'a Site, env: JobEnvelope) -> BoxFuture<'a, FrappeResult<()>>;

    // --- Primitives of [`run_enqueue`] (S5, additive; default = a typed composition error, so that a provider that
    // forgets to implement one is never fail-open) ---

    /// `get_job(job_id).get_status(refresh=False)` (`background_jobs.py` 747-760) for an id from
    /// [`create_job_id`]; `None` if the job does not exist (`NoSuchJobError`).
    fn job_status<'a>(
        &'a self,
        _ctx: &'a Ctx,
        _id: &'a JobId,
    ) -> BoxFuture<'a, FrappeResult<Option<JobStatus>>> {
        Box::pin(async { Err(primitive_missing("job_status")) })
    }

    /// `job.delete()`: delete a job that is finished/failed before it is enqueued again (dedup, rq#793).
    fn delete_job<'a>(&'a self, _ctx: &'a Ctx, _id: &'a JobId) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Err(primitive_missing("delete_job")) })
    }

    /// `q.count`: number of jobs waiting in `queue` (the basis of `_check_queue_size` and `at_front_when_starved`).
    fn queue_len<'a>(
        &'a self,
        _ctx: &'a Ctx,
        _queue: QueueName,
    ) -> BoxFuture<'a, FrappeResult<u64>> {
        Box::pin(async { Err(primitive_missing("queue_len")) })
    }

    /// Live workers that serve this site. Empty if the provider does not use worker processes.
    fn workers<'a>(&'a self, _ctx: &'a Ctx) -> BoxFuture<'a, FrappeResult<Vec<WorkerInfo>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `fetch_job_ids(queue, status)` (`rq_job.py`): the ids of the jobs of this site in the registry of `status`.
    /// Empty if the provider keeps no jobs (`inline`).
    fn job_ids<'a>(
        &'a self,
        _ctx: &'a Ctx,
        _queue: QueueName,
        _status: JobStatus,
    ) -> BoxFuture<'a, FrappeResult<Vec<JobId>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `Job.fetch_many(ids)`: in the order of `ids`, without the jobs that no longer exist.
    fn fetch_jobs<'a>(
        &'a self,
        _ctx: &'a Ctx,
        _ids: &'a [JobId],
    ) -> BoxFuture<'a, FrappeResult<Vec<JobView>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `send_stop_job_command(job_id)`: the job becomes `stopped` and its worker drops it. `false` if it is not running
    /// (`InvalidJobOperation`).
    fn stop_job<'a>(&'a self, _ctx: &'a Ctx, _id: &'a JobId) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async { Ok(false) })
    }

    /// `is_schduler_process_running()` (`utils/scheduler.py` 62-76).
    fn scheduler_running<'a>(&'a self, _ctx: &'a Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async { Ok(false) })
    }

    /// `_site_count()` (`background_jobs.py` 817-818, `len(get_sites())`, `site_cache(ttl=600)`): number of sites of
    /// the bench.
    fn site_count(&self) -> usize {
        1
    }

    /// `frappe.call(method, **kwargs)` in the caller's process and transaction (`now=True`, or `is_async=False`;
    /// step 5). The return value of the method.
    fn call_now<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        method: &'a str,
        _kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move { Err(queue_missing(method)) })
    }

    /// Direct `enqueue_call()` (step 12, without `enqueue_after_commit`): default [`JobQueue::push`] to the site of
    /// `ctx` at once, before the caller's transaction ends (upstream: the job is already in Redis even if the request
    /// then rolls back, jobs.md 2.1 step 13).
    fn push_now<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        env: JobEnvelope,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        let site = ctx.site.clone();
        Box::pin(async move { self.push(&site, env).await })
    }

    /// `frappe.db.after_commit.add(enqueue_call)` (step 13): default [`AfterCommit::Enqueue`] (pushed by the
    /// `karat-http` runner through `after_commit_jobs::push_after_commit` after commit; dropped on rollback).
    fn defer_after_commit(&self, ctx: &mut Ctx, env: JobEnvelope) {
        ctx.db.after_commit(AfterCommit::Enqueue(env));
    }

    /// Called by the after-commit runner after [`JobQueue::push`] of `enqueue_after_commit` items
    /// (`after_commit_jobs::push_after_commit`). No-op by default (Redis queue: a worker runs them); the Inline queue
    /// runs the site's jobs in-process here (DEV-29, `KARAT_JOBS_BACKEND=inline`).
    fn after_push<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// Composition error for a [`JobQueue`] primitive that the provider does not implement (not upstream behaviour).
fn primitive_missing(what: &str) -> FrappeError {
    FrappeError::internal(format!(
        "JobQueue::{what} is not provided by the queue provider (docs/m5/interfaces.md section 1)"
    ))
}

/// `frappe.enqueue(...)` steps 1-13 (`utils/background_jobs.py:enqueue` 121-255, jobs.md 2.1; M5-D9 b), called by the
/// provider from `JobQueue::enqueue`:
///
/// 1. `is_async = kwargs.pop("async", is_async)` (Python truthiness).
/// 2. `deduplicate`: without `job_id` -> `frappe.throw("`job_id` paramater is required for deduplication.")`; job
///    `queued`/`started` -> log an error and then `Ok(None)`; a job in another status is deleted, then continue.
/// 3. [`create_job_id`].
/// 4. `job_name`: only a deprecation warning.
/// 5. `now` or `not is_async` (Karat has no `frappe.in_test`): `frappe.call` directly in the caller's transaction
///    ([`JobQueue::call_now`]), `enqueue_after_commit` is ignored; the return value of the method is dropped
///    (`Ctx::enqueue` returns a job id), so `Ok(None)`.
/// 6. `get_queue`: queue names are already typed ([`validate_queue`] for names from outside); a provider primitive that
///    fails (Redis unreachable) raises an error, it is never fail-open. During `in_migrate` the method runs in
///    place as in step 5 (201-209), because migrate only requires `redis_cache`.
/// 7. `_check_queue_size`: `q.count >= max_jobs` -> `QueueOverloaded` 503 "Too many queued background jobs (N). Please
///    retry after some time." with the title "Queue Overloaded". Checked at call time, also for `enqueue_after_commit`
///    (V1). The `primary_action` "Monitor System Health" (only if the user may read System Health Report) is added by
///    the Redis queue provider (`karat_jobs::queue::enqueue_redis`, S10 `dd4fb9d`), because this function has no path
///    to `karat-perm`; the Inline queue has no button (its limit is unreachable: the `queue_len` of Inline only counts
///    the envelopes of that request).
/// 8. `timeout = timeout or get_queues_timeout()[queue] or 300`.
/// 9. `method_name` = dotted path of the method (Karat only accepts strings).
/// 10. `queue_args`: `site`, `user` (= `frappe.session.user`), `method`, `event`, `job_name or method_name`,
///     `is_async`, `kwargs`.
/// 11. `at_front_when_starved and q.count > QUEUE_STARVATION_THRESHOLD` -> `at_front`.
/// 12. `enqueue_after_commit` -> [`JobQueue::defer_after_commit`] and then `Ok(None)` (dropped on rollback);
///     otherwise [`JobQueue::push_now`] and then `Ok(Some(id))`. `defer_enqueue_after_commit` (`setup_wizard`, M6)
///     is not ported.
pub async fn run_enqueue(
    q: &dyn JobQueue,
    ctx: &mut Ctx,
    req: EnqueueRequest,
) -> FrappeResult<Option<JobId>> {
    let EnqueueRequest {
        method,
        queue,
        timeout,
        event,
        mut is_async,
        job_name,
        now,
        enqueue_after_commit,
        mut at_front,
        job_id,
        deduplicate,
        at_front_when_starved,
        max_attempts,
        mut kwargs,
    } = req;
    // 1.
    if let Some(v) = kwargs.shift_remove("async") {
        is_async = crate::pystr::truthy(&v);
    }
    let site_name = ctx.site.name.clone();
    // 2.
    if deduplicate {
        let Some(raw) = job_id.as_deref().filter(|j| !j.is_empty()) else {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "`job_id` paramater is required for deduplication.",
            ));
        };
        let id = create_job_id(&site_name, Some(raw))?;
        match q.job_status(ctx, &id).await? {
            Some(status) if status.is_enqueued() => {
                tracing::error!(
                    job_id = %id,
                    "Not queueing job {id} because it is in queue already"
                );
                return Ok(None);
            }
            Some(_) => q.delete_job(ctx, &id).await?,
            None => {}
        }
    }
    // 3.
    let id = create_job_id(&site_name, job_id.as_deref())?;
    // 4.
    if job_name.is_some() {
        tracing::warn!(
            method = %method,
            "Using enqueue with `job_name` is deprecated, use `job_id` instead."
        );
    }
    // 5.
    if now || !is_async {
        if !now {
            tracing::warn!(
                method = %method,
                "Using enqueue with is_async=False outside of tests is not recommended, use now=True instead."
            );
        }
        q.call_now(ctx, &method, kwargs).await?;
        return Ok(None);
    }
    // 6-7.
    let count = match q.queue_len(ctx, queue).await {
        Ok(count) => count,
        Err(e) if ctx.flags.in_migrate && e.message.starts_with(CONNECTION_ERROR) => {
            println!("Redis queue is unreachable: Executing {method} synchronously");
            q.call_now(ctx, &method, kwargs).await?;
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let max_jobs = max_queued_jobs(&ctx.site.config, q.site_count());
    if i64::try_from(count).unwrap_or(i64::MAX) >= max_jobs {
        return Err(ctx.throw_with(
            MsgPrint::new(format!(
                "Too many queued background jobs ({max_jobs}). Please retry after some time."
            ))
            .title("Queue Overloaded")
            .indicator("red")
            .raise(ExcType::QueueOverloaded),
        ));
    }
    // 8.
    let timeout = match timeout {
        Some(t) if t != 0 => t,
        _ => queue.default_timeout(),
    };
    // 11.
    if at_front_when_starved && count > QUEUE_STARVATION_THRESHOLD {
        at_front = true;
    }
    // 9-10.
    let method = method.into_owned();
    let env = JobEnvelope {
        id: id.clone(),
        site: site_name,
        job_name: Some(job_name.unwrap_or_else(|| method.clone())),
        method,
        queue,
        timeout,
        event,
        is_async,
        at_front,
        user: ctx.user.clone(),
        max_attempts,
        kwargs,
    };
    // 12-13.
    if enqueue_after_commit {
        q.defer_after_commit(ctx, env);
        return Ok(None);
    }
    q.push_now(ctx, env).await?;
    Ok(Some(id))
}

/// Error if the `Ctx` has no [`JobQueue`] installed (a composition error, not upstream behaviour; not reachable from
/// `karat serve` since S5 installs the default queue).
pub fn queue_missing(method: &str) -> FrappeError {
    FrappeError::internal(format!(
        "frappe.enqueue {method}: JobQueue is not installed in Ctx (karat-http/karat-cli composition)"
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn upstream_queue_names() {
        assert_eq!(QueueName::parse("long"), Some(QueueName::Long));
        assert_eq!(QueueName::parse("Long"), None);
        assert_eq!(QueueName::Default.default_timeout(), 300);
        assert_eq!(QueueName::Long.default_timeout(), 1500);
        assert_eq!(
            serde_json::to_value(QueueName::Short).unwrap(),
            Json::from("short")
        );
    }

    #[test]
    fn enqueue_signature_defaults() {
        let r = EnqueueRequest::new("frappe.x.y");
        assert_eq!(r.queue, QueueName::Default);
        assert!(r.is_async && !r.now && !r.enqueue_after_commit && !r.deduplicate);
        assert!(r.timeout.is_none() && r.job_id.is_none() && r.kwargs.is_empty());
    }

    #[test]
    fn envelope_json_round_trip() {
        let env = JobEnvelope {
            id: JobId("karat.localhost||abc".into()),
            site: "karat.localhost".into(),
            method: "frappe.x.y".into(),
            queue: QueueName::Long,
            timeout: 1500,
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs: Map::new(),
        };
        let s = serde_json::to_string(&env).unwrap();
        assert!(s.contains("\"id\":\"karat.localhost||abc\""), "{s}");
        // An envelope without its own limit is written exactly as before the field existed, and old envelopes can still
        // be read.
        assert!(!s.contains("max_attempts"), "{s}");
        let back: JobEnvelope = serde_json::from_str(&s).unwrap();
        assert_eq!(back, env);
        let once = JobEnvelope {
            max_attempts: Some(1),
            ..env
        };
        let s = serde_json::to_string(&once).unwrap();
        assert!(s.contains("\"max_attempts\":1"), "{s}");
        assert_eq!(serde_json::from_str::<JobEnvelope>(&s).unwrap(), once);
    }

    // --- J0 (S5): steps 1-13 of `run_enqueue` against a fake queue ---

    use crate::after_commit::AfterCommit;
    use crate::request::RequestHead;
    use std::sync::{Arc, Mutex};

    /// `karat-core` without a tokio runtime: the fake queue and a `Tx` without an open transaction finish at once, so
    /// it is enough to poll the future with an empty waker (the `cache.rs` pattern).
    fn block<F: std::future::Future>(f: F) -> F::Output {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut f = std::pin::pin!(f);
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("the test future does not complete immediately"),
        }
    }

    /// Fake queue: the test sets the job status and queue length; push/delete/`call_now` are recorded.
    #[derive(Default)]
    struct FakeQueue {
        status: Mutex<Option<JobStatus>>,
        len: Mutex<u64>,
        /// Error of `queue_len`.
        down: Mutex<Option<String>>,
        pushed: Mutex<Vec<JobEnvelope>>,
        deleted: Mutex<Vec<JobId>>,
        called: Mutex<Vec<(String, Map<String, Json>)>>,
    }

    impl JobQueue for FakeQueue {
        fn enqueue<'a>(
            &'a self,
            ctx: &'a mut Ctx,
            req: EnqueueRequest,
        ) -> BoxFuture<'a, FrappeResult<Option<JobId>>> {
            Box::pin(run_enqueue(self, ctx, req))
        }

        fn push<'a>(
            &'a self,
            _site: &'a Site,
            env: JobEnvelope,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            self.pushed.lock().unwrap().push(env);
            Box::pin(async { Ok(()) })
        }

        fn job_status<'a>(
            &'a self,
            _ctx: &'a Ctx,
            _id: &'a JobId,
        ) -> BoxFuture<'a, FrappeResult<Option<JobStatus>>> {
            let s = *self.status.lock().unwrap();
            Box::pin(async move { Ok(s) })
        }

        fn delete_job<'a>(
            &'a self,
            _ctx: &'a Ctx,
            id: &'a JobId,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            self.deleted.lock().unwrap().push(id.clone());
            Box::pin(async { Ok(()) })
        }

        fn queue_len<'a>(
            &'a self,
            _ctx: &'a Ctx,
            _q: QueueName,
        ) -> BoxFuture<'a, FrappeResult<u64>> {
            let n = match self.down.lock().unwrap().clone() {
                Some(e) => Err(FrappeError::internal(e)),
                None => Ok(*self.len.lock().unwrap()),
            };
            Box::pin(async move { n })
        }

        fn call_now<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            method: &'a str,
            kwargs: Map<String, Json>,
        ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
            self.called
                .lock()
                .unwrap()
                .push((method.to_owned(), kwargs));
            Box::pin(async { Ok(Some(Json::from("result"))) })
        }
    }

    /// Test `Ctx`: a lazy pool that never connects (commit/rollback without an open transaction does not touch the DB).
    fn ctx_with(conf: serde_json::Value, q: Option<Arc<FakeQueue>>) -> Ctx {
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        // Without idle_timeout/max_lifetime sqlx does not start its maintenance task (which needs a tokio runtime).
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_lazy_with(opts);
        let config = match conf {
            Json::Object(m) => SiteConfig(m),
            _ => SiteConfig::default(),
        };
        let site = Arc::new(Site::with_memory_cache("jobs.localhost", config, pool));
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(crate::clock::SystemClock),
            Arc::new(crate::settings::SingleDoc::new("System Settings")),
        );
        ctx.set_user("user_limited@example.com", Some("System User".into()));
        if let Some(q) = q {
            ctx.ext.insert::<Arc<dyn JobQueue>>(q);
        }
        ctx
    }

    fn req(method: &'static str) -> EnqueueRequest {
        EnqueueRequest::new(method)
    }

    #[test]
    fn create_job_id_like_oracle() {
        let id = create_job_id(
            "oracle.localhost",
            Some("chart-last-synced:oracle.localhost:abc"),
        )
        .unwrap();
        assert_eq!(
            id.as_str(),
            "oracle.localhost||chart-last-synced|oracle.localhost|abc"
        );
        for raw in [None, Some("")] {
            let id = create_job_id("s.localhost", raw).unwrap();
            let u = id.as_str().strip_prefix("s.localhost||").unwrap();
            assert_eq!(u.len(), 36, "{u}");
            let parts: Vec<&str> = u.split('-').collect();
            assert_eq!(
                parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
                [8, 4, 4, 4, 12]
            );
            assert!(parts[2].starts_with('4'), "{u}");
            assert!(matches!(&parts[3][..1], "8" | "9" | "a" | "b"), "{u}");
            assert!(
                u.chars()
                    .all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_lowercase())
            );
        }
        assert_ne!(uuid4().unwrap(), uuid4().unwrap());
    }

    #[test]
    fn validate_queue_and_status() {
        assert_eq!(validate_queue("short").unwrap(), QueueName::Short);
        let e = validate_queue("high").unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        assert_eq!(e.message, "Queue should be one of short, default, long");
        assert!(e.pending_message.is_some());
        assert_eq!(JobStatus::parse("started"), Some(JobStatus::Started));
        assert!(JobStatus::Queued.is_enqueued() && JobStatus::Started.is_enqueued());
        assert!(!JobStatus::Finished.is_enqueued() && !JobStatus::Failed.is_enqueued());
        assert_eq!(
            serde_json::to_value(JobStatus::Canceled).unwrap(),
            Json::from("canceled")
        );
    }

    #[test]
    fn queue_limit_from_conf_and_sites() {
        let conf = |v: serde_json::Value| match v {
            Json::Object(m) => SiteConfig(m),
            _ => SiteConfig::default(),
        };
        assert_eq!(max_queued_jobs(&conf(serde_json::json!({})), 1), 550);
        assert_eq!(
            max_queued_jobs(&conf(serde_json::json!({"max_queued_jobs": 10})), 3),
            160
        );
        // `cint("x") or 500`; zero falls back to the default too.
        assert_eq!(
            max_queued_jobs(&conf(serde_json::json!({"max_queued_jobs": "x"})), 0),
            500
        );
        assert_eq!(
            max_queued_jobs(&conf(serde_json::json!({"max_queued_jobs": 0})), 0),
            500
        );
        assert_eq!(
            max_queued_jobs(&conf(serde_json::json!({"max_queued_jobs": "7"})), 0),
            7
        );
    }

    /// Without an installed `JobQueue`, `Ctx::enqueue` fails with a typed error (not fail-open).
    #[test]
    fn no_queue_is_composition_error() {
        block(async {
            let mut ctx = ctx_with(serde_json::json!({}), None);
            let e = ctx.enqueue(req("frappe.x.y")).await.unwrap_err();
            assert_eq!(e.exc, ExcType::Exception);
            assert!(
                e.message.contains("JobQueue is not installed"),
                "{}",
                e.message
            );
        });
    }

    /// Steps 3, 8-12: a direct enqueue is pushed at once with an id that contains the site, the queue's default
    /// timeout, the session user, `job_name or method_name`; `Ok(Some(id))`.
    #[test]
    fn direct_enqueue_envelope() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            let mut r = req("frappe.desk.reportview.delete_bulk");
            r.kwargs.insert("doctype".into(), Json::from("KT Simple"));
            let id = ctx.enqueue(r).await.unwrap().unwrap();
            assert!(id.as_str().starts_with("jobs.localhost||"));
            let pushed = q.pushed.lock().unwrap().clone();
            assert_eq!(pushed.len(), 1);
            let env = &pushed[0];
            assert_eq!(env.id, id);
            assert_eq!(env.site, "jobs.localhost");
            assert_eq!(env.method, "frappe.desk.reportview.delete_bulk");
            assert_eq!(
                env.job_name.as_deref(),
                Some("frappe.desk.reportview.delete_bulk")
            );
            assert_eq!(env.queue, QueueName::Default);
            assert_eq!(env.timeout, 300);
            assert_eq!(env.user, "user_limited@example.com");
            assert!(env.is_async && !env.at_front);
            assert_eq!(env.kwargs["doctype"], "KT Simple");
            assert_eq!(ctx.db.after_commit_queue().pending_len(), 0);

            let mut r = req("frappe.desk.doctype.bulk_update.bulk_update._bulk_action");
            r.queue = QueueName::Long;
            r.job_name = Some("nama".into());
            r.job_id = Some("bulk:x".into());
            ctx.enqueue(r).await.unwrap();
            let mut r = req("frappe.x.short");
            r.queue = QueueName::Short;
            r.timeout = Some(1000);
            ctx.enqueue(r).await.unwrap();
            let mut r = req("frappe.x.nol");
            r.timeout = Some(0);
            ctx.enqueue(r).await.unwrap();
            let pushed = q.pushed.lock().unwrap().clone();
            assert_eq!(pushed[1].timeout, 1500);
            assert_eq!(pushed[1].job_name.as_deref(), Some("nama"));
            assert_eq!(pushed[1].id.as_str(), "jobs.localhost||bulk|x");
            assert_eq!(pushed[2].timeout, 1000);
            assert_eq!(pushed[3].timeout, 300, "timeout 0 = queue default");
        });
    }

    /// Step 2: dedup is checked at call time; without `job_id` -> ValidationError with the original spelling; a
    /// `queued`/`started` job is skipped (`Ok(None)`, no push); a finished/failed job is deleted and then enqueued
    /// again.
    #[test]
    fn dedup_job_id() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            let mut r = req("frappe.utils.dashboard.update_last_synced_on");
            r.deduplicate = true;
            let e = ctx.enqueue(r.clone()).await.unwrap_err();
            assert_eq!(e.exc, ExcType::ValidationError);
            assert_eq!(
                e.message,
                "`job_id` paramater is required for deduplication."
            );
            assert_eq!(ctx.message_log.len(), 1);
            assert_eq!(ctx.message_log[0].indicator.as_deref(), Some("red"));

            r.job_id = Some("chart-last-synced:jobs.localhost:c".into());
            for st in [JobStatus::Queued, JobStatus::Started] {
                *q.status.lock().unwrap() = Some(st);
                assert_eq!(ctx.enqueue(r.clone()).await.unwrap(), None, "{st:?}");
            }
            assert!(q.pushed.lock().unwrap().is_empty());
            assert!(q.deleted.lock().unwrap().is_empty());

            *q.status.lock().unwrap() = Some(JobStatus::Finished);
            let id = ctx.enqueue(r.clone()).await.unwrap().unwrap();
            assert_eq!(
                id.as_str(),
                "jobs.localhost||chart-last-synced|jobs.localhost|c"
            );
            assert_eq!(*q.deleted.lock().unwrap(), std::slice::from_ref(&id));
            *q.status.lock().unwrap() = None;
            ctx.enqueue(r).await.unwrap();
            assert_eq!(
                q.deleted.lock().unwrap().len(),
                1,
                "job does not exist: no delete"
            );
            assert_eq!(q.pushed.lock().unwrap().len(), 2);
        });
    }

    /// Steps 1 and 5: `now=True` (also `async=False` through the old kwargs) calls the method in the caller's
    /// transaction and ignores `enqueue_after_commit` and the queue; `async` is removed from the kwargs.
    #[test]
    fn now_and_async_false_run_directly() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            *q.len.lock().unwrap() = 10_000;
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            let mut r = req("frappe.x.now");
            r.now = true;
            r.enqueue_after_commit = true;
            r.kwargs.insert("a".into(), Json::from(1));
            assert_eq!(ctx.enqueue(r).await.unwrap(), None);
            let mut r = req("frappe.x.sync");
            r.kwargs.insert("async".into(), Json::Bool(false));
            r.kwargs.insert("b".into(), Json::from(2));
            assert_eq!(ctx.enqueue(r).await.unwrap(), None);
            let called = q.called.lock().unwrap().clone();
            assert_eq!(called.len(), 2);
            assert_eq!(called[0].0, "frappe.x.now");
            assert_eq!(called[0].1["a"], 1);
            assert_eq!(called[1].0, "frappe.x.sync");
            assert!(!called[1].1.contains_key("async"));
            assert!(q.pushed.lock().unwrap().is_empty());
            assert_eq!(ctx.db.after_commit_queue().pending_len(), 0);
        });
    }

    /// Step 6: an unreachable queue is an error, except during migrate: the method runs in place, also
    /// for `enqueue_after_commit`. Other queue errors are still passed on.
    #[test]
    fn dead_queue_during_migrate_runs_in_place() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            let queue_down = format!("{CONNECTION_ERROR}refused");
            *q.down.lock().unwrap() = Some(queue_down.clone());
            let e = ctx.enqueue(req("frappe.x.y")).await.unwrap_err();
            assert_eq!(e.message, queue_down);
            assert!(q.called.lock().unwrap().is_empty());

            ctx.flags.in_migrate = true;
            for after in [false, true] {
                let mut r = req("frappe.x.y");
                r.enqueue_after_commit = after;
                r.kwargs.insert("a".into(), Json::from(1));
                assert_eq!(ctx.enqueue(r).await.unwrap(), None);
            }
            let called = q.called.lock().unwrap().clone();
            assert_eq!(called.len(), 2);
            assert_eq!(called[1].0, "frappe.x.y");
            assert_eq!(called[1].1["a"], 1);
            assert_eq!(ctx.db.after_commit_queue().pending_len(), 0);

            *q.down.lock().unwrap() = Some("redis.exceptions.ResponseError: OOM".into());
            let e = ctx.enqueue(req("frappe.x.y")).await.unwrap_err();
            assert_eq!(e.message, "redis.exceptions.ResponseError: OOM");
            assert_eq!(q.called.lock().unwrap().len(), 2);
            assert!(q.pushed.lock().unwrap().is_empty());
        });
    }

    /// Step 7: `QueueOverloaded` 503 when `q.count >= max_jobs`, also for `enqueue_after_commit`; below the limit
    /// it passes.
    #[test]
    fn queue_overloaded() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({"max_queued_jobs": 10}), Some(q.clone()));
            *q.len.lock().unwrap() = 60;
            for after in [false, true] {
                let mut r = req("frappe.x.y");
                r.enqueue_after_commit = after;
                let e = ctx.enqueue(r).await.unwrap_err();
                assert_eq!(e.exc, ExcType::QueueOverloaded);
                assert_eq!(e.http_status_code(), 503);
                assert_eq!(
                    e.message,
                    "Too many queued background jobs (60). Please retry after some time."
                );
            }
            let last = ctx.message_log.last().unwrap();
            assert_eq!(last.title, "Queue Overloaded");
            assert_eq!(ctx.db.after_commit_queue().pending_len(), 0);
            *q.len.lock().unwrap() = 59;
            assert!(ctx.enqueue(req("frappe.x.y")).await.unwrap().is_some());
        });
    }

    /// Step 11: `at_front_when_starved` only if `q.count > 16`; an explicit `at_front` always.
    #[test]
    fn at_front_when_starved() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            for (len, starved, explicit, expected) in [
                (16, true, false, false),
                (17, true, false, true),
                (100, false, false, false),
                (0, false, true, true),
            ] {
                *q.len.lock().unwrap() = len;
                let mut r = req("frappe.x.y");
                r.at_front_when_starved = starved;
                r.at_front = explicit;
                ctx.enqueue(r).await.unwrap();
                assert_eq!(
                    q.pushed.lock().unwrap().last().unwrap().at_front,
                    expected,
                    "len {len}"
                );
            }
        });
    }

    /// Step 13: `enqueue_after_commit` -> `AfterCommit::Enqueue` pending and `Ok(None)`; dropped on rollback,
    /// ready after commit; not pushed directly.
    #[test]
    fn enqueue_after_commit_rollback_and_commit() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            let mut r = req("frappe.contacts.doctype.contact.contact.create_contact");
            r.enqueue_after_commit = true;
            r.job_id = Some("c:1".into());
            assert_eq!(ctx.enqueue(r.clone()).await.unwrap(), None);
            assert_eq!(ctx.db.after_commit_queue().pending_len(), 1);
            ctx.db.rollback_and_chain().await.unwrap();
            assert!(ctx.db.take_ready().is_empty(), "dropped on rollback");

            assert_eq!(ctx.enqueue(r).await.unwrap(), None);
            ctx.db.commit_and_chain().await.unwrap();
            let ready = ctx.db.take_ready();
            assert_eq!(ready.len(), 1);
            match &ready[0] {
                AfterCommit::Enqueue(env) => {
                    assert_eq!(env.id.as_str(), "jobs.localhost||c|1");
                    assert_eq!(env.user, "user_limited@example.com");
                }
                other => panic!("{other:?}"),
            }
            assert!(q.pushed.lock().unwrap().is_empty());
        });
    }

    /// A primitive that the provider does not implement gives a composition error (not fail-open).
    #[test]
    fn default_primitives_are_errors() {
        block(async {
            struct Bare;
            impl JobQueue for Bare {
                fn enqueue<'a>(
                    &'a self,
                    ctx: &'a mut Ctx,
                    req: EnqueueRequest,
                ) -> BoxFuture<'a, FrappeResult<Option<JobId>>> {
                    Box::pin(run_enqueue(self, ctx, req))
                }
                fn push<'a>(
                    &'a self,
                    _s: &'a Site,
                    _e: JobEnvelope,
                ) -> BoxFuture<'a, FrappeResult<()>> {
                    Box::pin(async { Ok(()) })
                }
            }
            let mut ctx = ctx_with(serde_json::json!({}), None);
            ctx.ext.insert::<Arc<dyn JobQueue>>(Arc::new(Bare));
            let e = ctx.enqueue(req("frappe.x.y")).await.unwrap_err();
            assert!(e.message.contains("JobQueue::queue_len"), "{}", e.message);
        });
    }
}
