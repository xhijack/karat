//! Redis queue worker (FR-JOB-2, M5-D9 c; stage S10): the counterpart of `bench worker`
//! (`utils/background_jobs.py: start_worker` -> `rq.Worker.work`) for all sites in the sites directory, with the
//! at-least-once semantics required by the SPEC (DEV-47):
//!
//! - queues are tried in order (`--queue`, default `short,default,long`; order = priority like the multi-key LPOP
//!   of RQ), sites take turns (round-robin); concurrency is `--concurrency` (default 1 = one RQ worker);
//! - every job is held by a lease of `job_visibility_timeout` (site config, default 60 seconds) with a random token,
//!   extended by a heartbeat every lease/3; ack (`finish` with the token) comes after the job's commit and the
//!   after-commit queue of its last commit (G2A-1, K-M5-34: child `enqueue_after_commit`, invalidation, realtime, file
//!   callbacks), so a job that is interrupted before the ack (grace abort, dead process) is repeated by the reaper
//!   together with its side effects;
//! - the reaper (every second) requeues jobs whose lease has expired (worker dead or stuck) up to `job_max_attempts`
//!   (site config, default 3), then `failed` "AbandonedJobError" with an Error Log. Jobs that are not safe to repeat
//!   have their own limit (`JobEnvelope::max_attempts`);
//! - failed job: Error Log (`frappe.log_error(title=method_name)`) through [`JobErrorLog`], `failed` with TTL
//!   `failure_ttl`, then `truncate_failed_registry`;
//! - `--burst`: exit when all queues of all sites are empty and no job is running (`worker.work(burst=True)`);
//! - warm shutdown: stop taking jobs, wait for running jobs up to `grace` (default 30 seconds); interrupted jobs
//!   come back through the reaper (at-least-once);
//! - a site whose gate is closed (not migrated yet, FR-CLI-12, or not served, DEV-72) is skipped, including its reaper:
//!   a job taken there could fail and use up its attempts, so it is left in the queue until the site opens. The
//!   operator's own `maintenance_mode` does not hold back jobs, as upstream. A slow gate is computed in the background,
//!   so that a dead DB of one site does not hold back jobs of other sites;
//! - the worker registry (`<db>|karat:jobs:workers`) is refreshed every 5 seconds for the WARN of `karat serve` (M5-D9
//!   g).
//!
//! Every finished job writes one structured log line `job finished` (id, method, status, attempts) for attribution in
//! the harness (H5/H9) and for the black-box test of acceptance 3 (S20).

use crate::execute::{self, ExecOptions};
use crate::queue::{
    Dequeued, Lease, Outcome, RedisClients, SiteQueue, failed_jobs_limit, now_ms, redis_queue_url,
};
use karat_core::jobs::{QueueName, uuid4};
use karat_core::tx::HeldConnection;
use karat_core::{FrappeError, FrappeResult, Site};
use karat_http::jobs_bridge::{self, JobErrorLog};
use karat_http::{AppState, GateState, site_gate};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::{JoinHandle, JoinSet};

/// Longest time the worker loop waits for the gate of one site; after that the computation continues in the background.
const GATE_WAIT: Duration = Duration::from_secs(1);
/// A gate computation that takes longer than this is stopped and counts as failed.
const GATE_LIMIT: Duration = Duration::from_secs(60);
/// Largest interval between two failed gate computations.
const GATE_RETRY_MAX: Duration = Duration::from_secs(60);
/// Default of `job_visibility_timeout` (seconds, M5-D9 c).
pub const DEFAULT_VISIBILITY_TIMEOUT: u64 = 60;
/// Default of `job_max_attempts` (M5-D9 c, DEV-47).
pub const DEFAULT_MAX_ATTEMPTS: u64 = 3;
/// Default of `--grace` (seconds).
pub const DEFAULT_GRACE: Duration = Duration::from_secs(30);
/// Worker heartbeat window that `karat serve` checks (M5-D9 g).
pub const WORKER_SEEN_WINDOW: Duration = Duration::from_secs(30);

/// Worker options (`karat worker`).
#[derive(Debug, Clone)]
pub struct WorkerOptions {
    /// Worker name in the registry and the log (`karat-<pid>-<random>`).
    pub name: String,
    pub queues: Vec<QueueName>,
    pub concurrency: usize,
    pub burst: bool,
    pub grace: Duration,
    /// Polling pause when all queues are empty.
    pub poll: Duration,
    /// Interval of the reaper and of the worker registry heartbeat.
    pub reap_every: Duration,
    pub registry_every: Duration,
    pub exec: ExecOptions,
    /// `db_name` values that are never served ([`check_db`]).
    pub refused_dbs: &'static [&'static str],
}

impl WorkerOptions {
    /// Default for `queues` (empty = all queues, in `get_queues_timeout` order).
    pub fn new(queues: Vec<QueueName>) -> FrappeResult<Self> {
        let queues = if queues.is_empty() {
            QueueName::ALL.to_vec()
        } else {
            queues
        };
        let tag = uuid4()?;
        Ok(Self {
            name: format!("karat-{}-{}", std::process::id(), &tag[..8]),
            queues,
            concurrency: 1,
            burst: false,
            grace: DEFAULT_GRACE,
            poll: Duration::from_millis(100),
            reap_every: Duration::from_secs(1),
            registry_every: Duration::from_secs(5),
            exec: ExecOptions::default(),
            refused_dbs: &[],
        })
    }
}

/// Summary of a worker run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerStats {
    pub finished: u64,
    pub failed: u64,
    /// Acks rejected because the token was stale (the reaper took the lease or a repeated enqueue overwrote the job).
    pub lost: u64,
    pub requeued: u64,
    pub abandoned: u64,
}

/// `job_visibility_timeout` site (ms).
fn lease_ms(site: &Site) -> u64 {
    let secs = match site.config.int("job_visibility_timeout") {
        Some(n) if n > 0 => u64::try_from(n).unwrap_or(DEFAULT_VISIBILITY_TIMEOUT),
        _ => DEFAULT_VISIBILITY_TIMEOUT,
    };
    secs.saturating_mul(1000)
}

/// `job_max_attempts` site.
fn max_attempts(site: &Site) -> u64 {
    match site.config.int("job_max_attempts") {
        Some(n) if n > 0 => u64::try_from(n).unwrap_or(DEFAULT_MAX_ATTEMPTS),
        _ => DEFAULT_MAX_ATTEMPTS,
    }
}

/// Error when the `db_name` of `site` is in `refused`. Checked every time a site is opened, because the site config may
/// only become readable after the process has started.
pub(crate) fn check_db(site: Arc<Site>, refused: &[&str]) -> Result<Arc<Site>, String> {
    let db = site.cache.db_name();
    if refused.contains(&db) {
        return Err(format!("db_name {db} must not be served by this process"));
    }
    Ok(site)
}

/// Served sites with their queues.
#[derive(Default)]
struct SiteQueues {
    clients: RedisClients,
    refused_dbs: &'static [&'static str],
    /// Sites whose config cannot be read (broken, or gone after `karat drop-site`) and when they were last tried.
    unreadable: HashMap<String, Instant>,
}

impl SiteQueues {
    /// The latest `Site` (config reread through the `Sites` TTL) and its queue. A site that cannot be read is tried
    /// again at most once every `every`; only its first failure is logged, because the worker loop asks for it all the
    /// time.
    async fn get(
        &mut self,
        state: &AppState,
        name: &str,
        every: Duration,
    ) -> Option<(Arc<Site>, SiteQueue)> {
        let tried = self.unreadable.get(name);
        if tried.is_some_and(|tried| tried.elapsed() < every) {
            return None;
        }
        let site = state.sites.get(name).await.map_err(|e| e.to_string());
        match site.and_then(|site| check_db(site, self.refused_dbs)) {
            Ok(site) => {
                if self.unreadable.remove(name).is_some() {
                    tracing::info!(site = %name, "site can be read again; its jobs are processed");
                }
                let client = self.clients.get(redis_queue_url(&site));
                let q = SiteQueue::new(client, site.cache.db_name());
                Some((site, q))
            }
            Err(e) => {
                let before = self.unreadable.insert(name.to_owned(), Instant::now());
                if before.is_none() {
                    tracing::error!(site = %name, error = %e, "site cannot be read; its jobs are not processed until it can be read again");
                }
                None
            }
        }
    }
}

/// Site gate ([`site_gate`]) in its own task.
fn check_gate(state: &AppState, site: &Arc<Site>) -> JoinHandle<FrappeResult<GateState>> {
    let (state, site) = (state.clone(), site.clone());
    tokio::spawn(async move {
        tokio::time::timeout(GATE_LIMIT, site_gate(&state, &site))
            .await
            .unwrap_or_else(|_| Err(FrappeError::internal("site gate did not answer")))
    })
}

/// Sites whose gate is closed.
struct Closed {
    checked: Instant,
    /// Interval until the next computation.
    wait: Duration,
    /// Computations that have not answered within [`GATE_WAIT`].
    check: Option<JoinHandle<FrappeResult<GateState>>>,
}

/// Closed sites. A gate that failed or has not finished computing also counts as closed.
#[derive(Default)]
struct Gates(HashMap<String, Closed>);

impl Gates {
    /// A closed site is checked again at most once every `every`; when its gate fails to compute, the interval keeps
    /// doubling.
    async fn is_open(&mut self, state: &AppState, site: &Arc<Site>, every: Duration) -> bool {
        let mut check = match self.0.get_mut(&site.name) {
            None => check_gate(state, site),
            Some(closed) => match closed.check.take() {
                Some(check) if !check.is_finished() => {
                    closed.check = Some(check);
                    return false;
                }
                Some(check) => check,
                None if closed.checked.elapsed() < closed.wait => return false,
                None => check_gate(state, site),
            },
        };
        // `None` = no answer yet.
        let gate = match tokio::time::timeout(GATE_WAIT, &mut check).await {
            Ok(Ok(Ok(GateState::Open))) => {
                if self.0.remove(&site.name).is_some() {
                    tracing::info!(site = %site.name, "site is open again; its jobs are processed");
                }
                return true;
            }
            Ok(Ok(gate)) => Some(gate),
            Ok(Err(e)) => Some(Err(FrappeError::internal(e))),
            Err(_) => None,
        };
        let closed = match self.0.entry(site.name.clone()) {
            Entry::Occupied(closed) => closed.into_mut(),
            Entry::Vacant(open) => {
                tracing::warn!(site = %site.name, ?gate, "the site's jobs stay in the queue until the site opens");
                open.insert(Closed {
                    checked: Instant::now(),
                    wait: every,
                    check: None,
                })
            }
        };
        closed.checked = Instant::now();
        match gate {
            None => closed.check = Some(check),
            Some(Ok(_)) => closed.wait = every,
            Some(Err(_)) => closed.wait = (closed.wait * 2).min(GATE_RETRY_MAX),
        }
        false
    }

    /// Some gates have not answered yet, so their queues are not necessarily empty.
    fn checking(&self) -> bool {
        self.0.values().any(|closed| closed.check.is_some())
    }
}

/// Result of one job task.
enum TaskEnd {
    Finished,
    Failed,
    Lost,
}

/// Longest time between two heartbeats of a running job, and so the time until a stopped job is dropped.
const HEARTBEAT_MAX: Duration = Duration::from_secs(1);

/// Run one job whose lease is already held: heartbeat during execution and during the after-commit queue of the job's
/// `Ctx`, ack with the token, then `truncate_failed_registry` when it failed. A job that a user stopped is dropped where
/// it waits, and its DB connection is killed: without that sqlx keeps the connection, and MariaDB the row locks, until
/// the running query ends (RQ kills the work horse).
async fn run_job(
    state: AppState,
    site: Arc<Site>,
    sq: SiteQueue,
    job: Dequeued,
    token: String,
    log: Arc<dyn JobErrorLog>,
    exec: ExecOptions,
) -> TaskEnd {
    let lease = lease_ms(&site);
    let every = Duration::from_millis((lease / 3).max(100)).min(HEARTBEAT_MAX);
    let started = Instant::now();
    let id = job.env.id.clone();
    let connection = HeldConnection::default();
    let exec = ExecOptions {
        connection: connection.clone(),
        ..exec
    };
    let run = async {
        let mut executed =
            execute::execute(&state, site.clone(), &job.env, log.as_ref(), exec).await;
        // G2A-1 (K-M5-34): before the ack, under the heartbeat (`Database.commit` runs after_commit inside
        // the final commit of `execute_job`, RQ marks the job finished after that).
        if let Some(ctx) = executed.after_commit.as_mut() {
            jobs_bridge::run_after_commit(&state, ctx).await;
        }
        executed
    };
    tokio::pin!(run);
    let mut tick = tokio::time::interval(every);
    tick.tick().await;
    let mut lost = false;
    let executed = loop {
        tokio::select! {
            done = &mut run => break done,
            _ = tick.tick() => {
                match sq.heartbeat(&id, job.queue, &token, now_ms(state.clock.as_ref()), lease).await {
                    Ok(Lease::Held) => {}
                    Ok(Lease::Stopped) => {
                        tracing::warn!(job_id = %id, method = %job.env.method, "job stopped by a user");
                        // `run` is not polled any more, so the connection is still its own.
                        if let Some(connection) = connection.id()
                            && let Err(e) = jobs_bridge::kill_connection(&site, connection).await
                        {
                            tracing::warn!(job_id = %id, error = %e, "cannot end the query of the stopped job");
                        }
                        return TaskEnd::Failed;
                    }
                    Ok(Lease::Lost) => {
                        if !std::mem::replace(&mut lost, true) {
                            tracing::warn!(job_id = %id, "the job lease no longer belongs to this worker");
                        }
                    }
                    Err(e) => tracing::warn!(job_id = %id, error = %e, "job heartbeat failed"),
                }
            }
        }
    };
    let acked = sq
        .finish(
            &id,
            job.queue,
            &token,
            &executed.outcome,
            now_ms(state.clock.as_ref()),
        )
        .await;
    let status = match &executed.outcome {
        Outcome::Finished => "finished",
        Outcome::Failed(_) => "failed",
    };
    tracing::info!(
        job_id = %id,
        method = %job.env.method,
        queue = %job.queue,
        status,
        attempts = job.attempts,
        retries = executed.retries,
        ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "job finished"
    );
    match acked {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!(job_id = %id, "job ack rejected: stale lease token (taken by the reaper or overwritten by an enqueue)");
            return TaskEnd::Lost;
        }
        Err(e) => {
            tracing::error!(job_id = %id, error = %e, "job ack failed; the job returns through the reaper");
            return TaskEnd::Lost;
        }
    }
    match executed.outcome {
        Outcome::Finished => TaskEnd::Finished,
        Outcome::Failed(_) => {
            let now = now_ms(state.clock.as_ref());
            if let Err(e) = sq.truncate_failed(failed_jobs_limit(&site), now).await {
                tracing::warn!(error = %e, "truncate_failed_registry failed");
            }
            TaskEnd::Failed
        }
    }
}

/// Reaper of one site (DEV-47): an expired lease is requeued or becomes `failed` with an Error Log.
async fn reap_site(
    state: &AppState,
    site: &Arc<Site>,
    sq: &SiteQueue,
    log: &dyn JobErrorLog,
    stats: &mut WorkerStats,
) {
    let reaped = match sq
        .reap(now_ms(state.clock.as_ref()), max_attempts(site))
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(site = %site.name, error = %e, "queue reaper failed");
            return;
        }
    };
    for id in &reaped.requeued {
        tracing::warn!(site = %site.name, job_id = %id, "job lease expired; queued again (DEV-47)");
    }
    stats.requeued += reaped.requeued.len() as u64;
    for (id, env) in &reaped.abandoned {
        tracing::error!(site = %site.name, job_id = %id, "job abandoned and out of attempts: failed (DEV-47)");
        stats.abandoned += 1;
        if let Some(env) = env {
            execute::log_abandoned(state, site.clone(), env, log).await;
        }
    }
    if !reaped.abandoned.is_empty()
        && let Err(e) = sq
            .truncate_failed(failed_jobs_limit(site), now_ms(state.clock.as_ref()))
            .await
    {
        tracing::warn!(error = %e, "truncate_failed_registry failed");
    }
}

/// Worker errors that stop the process.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    #[error("karat worker: no site to serve")]
    NoSites,
}

/// Run the worker for `sites` until `shutdown` completes (or the queues are empty with `--burst`). See the module docs.
pub async fn run(
    state: AppState,
    sites: Vec<String>,
    opts: WorkerOptions,
    log: Arc<dyn JobErrorLog>,
    shutdown: impl Future<Output = ()>,
) -> Result<WorkerStats, WorkerError> {
    if sites.is_empty() {
        return Err(WorkerError::NoSites);
    }
    let mut queues = SiteQueues {
        refused_dbs: opts.refused_dbs,
        ..SiteQueues::default()
    };
    let sem = Arc::new(Semaphore::new(opts.concurrency.max(1)));
    let birth_ms = now_ms(state.clock.as_ref());
    // Working time of finished jobs (RQ `total_working_time`), for System Health Report.
    let busy_ms = Arc::new(AtomicU64::new(0));
    let mut tasks: JoinSet<TaskEnd> = JoinSet::new();
    let mut stats = WorkerStats::default();
    let mut gates = Gates::default();
    let mut next_site = 0usize;
    let mut last_reap: Option<Instant> = None;
    let mut last_registry: Option<Instant> = None;
    let queue_list = opts
        .queues
        .iter()
        .map(|q| q.as_str())
        .collect::<Vec<_>>()
        .join(",");
    tokio::pin!(shutdown);
    loop {
        while let Some(done) = tasks.try_join_next() {
            count(&mut stats, done);
        }
        if last_registry.is_none_or(|t| t.elapsed() >= opts.registry_every) {
            last_registry = Some(Instant::now());
            for name in &sites {
                if let Some((_, sq)) = queues.get(&state, name, opts.reap_every).await {
                    let now = now_ms(state.clock.as_ref());
                    let info = [
                        ("pid", std::process::id().to_string()),
                        ("queues", queue_list.clone()),
                        ("birth_ms", birth_ms.to_string()),
                        ("concurrency", opts.concurrency.max(1).to_string()),
                        ("busy_ms", busy_ms.load(Ordering::Relaxed).to_string()),
                        ("failed", stats.failed.to_string()),
                        ("finished", stats.finished.to_string()),
                        ("running", tasks.len().to_string()),
                        ("seen_ms", now.to_string()),
                    ];
                    let ttl = opts.registry_every.as_secs().saturating_mul(3).max(15);
                    if let Err(e) = sq.worker_heartbeat(&opts.name, now, &info, ttl).await {
                        tracing::warn!(site = %name, error = %e, "worker registry heartbeat failed");
                    }
                }
            }
        }
        if last_reap.is_none_or(|t| t.elapsed() >= opts.reap_every) {
            last_reap = Some(Instant::now());
            for name in &sites {
                if let Some((site, sq)) = queues.get(&state, name, opts.reap_every).await
                    && gates.is_open(&state, &site, opts.reap_every).await
                {
                    reap_site(&state, &site, &sq, log.as_ref(), &mut stats).await;
                }
            }
        }
        let mut got = false;
        if let Ok(permit) = sem.clone().try_acquire_owned() {
            for i in 0..sites.len() {
                let name = &sites[(next_site + i) % sites.len()];
                let Some((site, sq)) = queues.get(&state, name, opts.reap_every).await else {
                    continue;
                };
                if !gates.is_open(&state, &site, opts.reap_every).await {
                    continue;
                }
                let token = match uuid4() {
                    Ok(t) => t,
                    Err(e) => {
                        tracing::error!(error = %e, "lease token cannot be created");
                        continue;
                    }
                };
                let lease = lease_ms(&site);
                match sq
                    .dequeue(
                        &opts.queues,
                        now_ms(state.clock.as_ref()),
                        lease,
                        &token,
                        &opts.name,
                    )
                    .await
                {
                    Ok(Some(job)) => {
                        tracing::info!(site = %name, job_id = %job.env.id, method = %job.env.method, queue = %job.queue, attempts = job.attempts, "job started");
                        next_site = (next_site + i + 1) % sites.len();
                        let state = state.clone();
                        let log = log.clone();
                        let exec = opts.exec.clone();
                        let busy_ms = busy_ms.clone();
                        tasks.spawn(async move {
                            let _permit = permit;
                            let started = Instant::now();
                            let end = run_job(state, site, sq, job, token, log, exec).await;
                            let ms =
                                u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                            busy_ms.fetch_add(ms, Ordering::Relaxed);
                            end
                        });
                        got = true;
                        break;
                    }
                    Ok(None) => {}
                    Err(e) => tracing::warn!(site = %name, error = %e, "dequeue failed"),
                }
            }
        }
        if got {
            continue;
        }
        if opts.burst
            && tasks.is_empty()
            && !gates.checking()
            && sem.available_permits() == opts.concurrency.max(1)
        {
            tracing::info!(worker = %opts.name, "queue is empty; worker --burst stops");
            break;
        }
        tokio::select! {
            () = &mut shutdown => {
                tracing::info!(worker = %opts.name, running = tasks.len(), "worker is stopping; waiting for running jobs");
                break;
            }
            Some(done) = tasks.join_next(), if !tasks.is_empty() => count(&mut stats, done),
            () = tokio::time::sleep(opts.poll) => {}
        }
    }
    // Warm shutdown: wait for running jobs up to `grace`; the rest are cancelled and left to the reaper.
    opts.exec.stop.request();
    let deadline = tokio::time::Instant::now() + opts.grace;
    while !tasks.is_empty() {
        match tokio::time::timeout_at(deadline, tasks.join_next()).await {
            Ok(Some(done)) => count(&mut stats, done),
            Ok(None) => break,
            Err(_) => {
                tracing::warn!(
                    running = tasks.len(),
                    "grace expired; running jobs cancelled (the reaper queues them again up to their attempt limit)"
                );
                tasks.abort_all();
                while tasks.join_next().await.is_some() {}
                break;
            }
        }
    }
    for name in &sites {
        if let Some((_, sq)) = queues.get(&state, name, opts.reap_every).await
            && let Err(e) = sq.worker_gone(&opts.name).await
        {
            tracing::warn!(site = %name, error = %e, "worker did not leave the registry");
        }
    }
    tracing::info!(worker = %opts.name, ?stats, "worker finished");
    Ok(stats)
}

fn count(stats: &mut WorkerStats, done: Result<TaskEnd, tokio::task::JoinError>) {
    match done {
        Ok(TaskEnd::Finished) => stats.finished += 1,
        Ok(TaskEnd::Failed) => stats.failed += 1,
        Ok(TaskEnd::Lost) => stats.lost += 1,
        Err(e) => {
            tracing::error!(error = %e, "job task ended abnormally");
            stats.lost += 1;
        }
    }
}

/// `karat serve` with the `redis` backend (M5-D9 g): after [`WORKER_SEEN_WINDOW`], WARN once per site when there was no
/// worker heartbeat for that site within the window (queued jobs will not run).
pub fn spawn_worker_watch(state: AppState, sites: Vec<String>) {
    tokio::spawn(async move {
        tokio::time::sleep(WORKER_SEEN_WINDOW).await;
        let mut queues = SiteQueues::default();
        for name in &sites {
            let Some((_, sq)) = queues.get(&state, name, Duration::ZERO).await else {
                continue;
            };
            let since = now_ms(state.clock.as_ref())
                .saturating_sub(u64::try_from(WORKER_SEEN_WINDOW.as_millis()).unwrap_or(0));
            match sq.worker_seen_since(since).await {
                Ok(true) => {}
                Ok(false) => tracing::warn!(
                    site = %name,
                    "KARAT_JOBS_BACKEND=redis without a worker heartbeat in the last 30 seconds: queued jobs do not run until `karat worker` is started"
                ),
                Err(e) => {
                    tracing::warn!(site = %name, error = %e, "worker registry cannot be read")
                }
            }
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    //! Execution and worker tests against a real Karat DB and Redis (`KARAT_TEST_SITES` with site `karat.localhost` and
    //! `KARAT_TEST_REDIS`; skipped without them). The test handlers only read; the queue uses the DB prefix of the test
    //! site, so the tests in this module run serially (the [`SERIAL`] lock) and clean `<db>|karat:jobs:*` before and
    //! after.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::RedisJobQueue;
    use karat_core::after_commit::{AfterCommit, AfterRollback, FsUndo, Job};
    use karat_core::jobs::{EnqueueRequest, JobEnvelope, JobId, JobStatus};
    use karat_core::{BoxFuture, Ctx, ExcType, FrappeError};
    use karat_http::registry::{JobSpec, Registry, WebMatch};
    use karat_http::{AppConfig, AppState};
    use serde_json::{Map, Value as Json, json};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{LazyLock, Mutex};

    pub(crate) static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    static LOG: LazyLock<Mutex<Vec<(String, String)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
    static CALLS: LazyLock<Mutex<HashMap<String, u32>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    fn tag_of(kw: &Map<String, Json>) -> String {
        kw.get("tag")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned()
    }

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

    fn bump(tag: &str) -> u32 {
        let mut c = CALLS.lock().unwrap();
        let n = c.entry(tag.to_owned()).or_default();
        *n += 1;
        *n
    }

    fn record(tag: &str, ctx: &Ctx, n: u32) {
        let job = ctx.job().map(|j| j.method.clone()).unwrap_or_default();
        log(
            tag,
            format!(
                "call n={n} user={} none={} job={job}",
                ctx.user,
                ctx.request.is_none()
            ),
        );
    }

    /// Deadlock on the first call, success on the second (`test_job_retries_framework_deadlock_errors`).
    fn deadlock_once<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            let n = bump(&tag);
            record(&tag, ctx, n);
            if n == 1 {
                return Err(FrappeError::new(
                    ExcType::QueryDeadlockError,
                    "(1213, 'Deadlock found when trying to get lock')",
                ));
            }
            Ok(Some(json!("completed")))
        })
    }

    fn always_deadlock<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            let n = bump(&tag);
            record(&tag, ctx, n);
            Err(FrappeError::new(ExcType::RetryBackgroundJobError, "repeat"))
        })
    }

    fn slow<'a>(
        _ctx: &'a mut Ctx,
        _kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            Ok(None)
        })
    }

    fn fail<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            Err(FrappeError::new(ExcType::ValueError, "division by zero"))
        })
    }

    /// Enqueues another job with `enqueue_after_commit` (pushed by the after-commit runner, before the ack).
    fn nested<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            let mut r = EnqueueRequest::new("frappe.uji.record_job");
            r.enqueue_after_commit = true;
            r.kwargs.insert("tag".into(), json!(format!("{tag}-anak")));
            ctx.enqueue(r).await?;
            Ok(None)
        })
    }

    fn record_job<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            Ok(None)
        })
    }

    fn dir_of(kw: &Map<String, Json>) -> PathBuf {
        PathBuf::from(kw.get("dir").and_then(Json::as_str).unwrap_or_default())
    }

    /// In-process callback after commit that deletes a file (counterpart of `File._delete_file_on_disk`).
    fn delete_file(user: &str, path: PathBuf) -> AfterCommit {
        AfterCommit::Job(Job::new("uji.delete_file", user, move |_ctx: &mut Ctx| {
            Box::pin(async move {
                std::fs::remove_file(&path).map_err(FrappeError::internal)?;
                Ok(())
            })
        }))
    }

    /// G2A-2: the first attempt commits midway without a flush (`Job` and `Fs` items are ready), registers an
    /// `after_rollback`, then deadlocks; the second attempt succeeds.
    fn retry_with_effects<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            let n = bump(&tag);
            record(&tag, ctx, n);
            if n > 1 {
                return Ok(None);
            }
            let dir = dir_of(&kw);
            let user = ctx.user.clone();
            ctx.db
                .after_commit(delete_file(&user, dir.join("commit-job.txt")));
            ctx.db
                .after_commit(AfterCommit::Fs(FsUndo::Remove(dir.join("commit-fs.txt"))));
            ctx.db
                .commit_and_chain()
                .await
                .map_err(jobs_bridge::db_err)?;
            ctx.db
                .after_rollback(AfterRollback::Fs(FsUndo::Remove(dir.join("rollback.txt"))));
            Err(FrappeError::new(
                ExcType::QueryDeadlockError,
                "(1213, 'Deadlock found when trying to get lock')",
            ))
        })
    }

    /// G2A-1: enqueues a child with `enqueue_after_commit`, then an after-commit callback that hangs (the worker is
    /// aborted inside it).
    fn stuck_after_commit<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            let mut r = EnqueueRequest::new("frappe.uji.record_job");
            r.enqueue_after_commit = true;
            r.kwargs.insert("tag".into(), json!(format!("{tag}-anak")));
            ctx.enqueue(r).await?;
            let user = ctx.user.clone();
            ctx.db.after_commit(AfterCommit::Job(Job::new(
                "uji.macet",
                user,
                move |_ctx: &mut Ctx| {
                    Box::pin(async move {
                        log(&tag, "callback started".into());
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        Ok(())
                    })
                },
            )));
            Ok(None)
        })
    }

    /// G2A-1: counterpart of `delete_bulk` (`desk/reportview.py` 819-859): per document a file deletion callback,
    /// commit, flush (`frappe.db.commit()`); hangs after the second document.
    fn delete_in_steps<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            let dir = dir_of(&kw);
            let user = ctx.user.clone();
            for i in 0..3 {
                ctx.db
                    .after_commit(delete_file(&user, dir.join(format!("berkas-{i}.txt"))));
                ctx.db
                    .commit_and_chain()
                    .await
                    .map_err(jobs_bridge::db_err)?;
                ctx.flush_after_commit().await;
                if i == 1 {
                    log(&tag, "macet".into());
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            }
            Ok(None)
        })
    }

    /// Locks a row in its transaction, then hangs.
    fn hang_with_lock<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            karat_db::sql(&mut ctx.db, LOCK, &[]).await?;
            log(&tag_of(&kw), "locked".into());
            karat_db::sql(&mut ctx.db, "SELECT SLEEP(60)", &[]).await?;
            Ok(None)
        })
    }

    const LOCK: &str = "SELECT `name` FROM `tabUser` WHERE `name` = 'Guest' FOR UPDATE";

    /// Test Error Log writer: records (title, message, job id).
    #[derive(Default)]
    struct RecLog(Mutex<Vec<(String, String, String)>>);

    impl JobErrorLog for RecLog {
        fn log_error<'a>(
            &'a self,
            ctx: &'a mut Ctx,
            title: &'a str,
            err: &'a FrappeError,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            let id = ctx.job().map(|j| j.id.to_string()).unwrap_or_default();
            self.0
                .lock()
                .unwrap()
                .push((title.to_owned(), err.to_string(), id));
            Box::pin(async { Ok(()) })
        }
    }

    struct Guest;
    impl karat_http::SessionLayer for Guest {
        fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn web_any<'a>(
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
        Box::pin(async move { Err(ctx.not_implemented("uji")) })
    }

    /// Sites whose gate never answers.
    const STUCK: &str = "macet.localhost";

    /// Site gate whose state the test changes; `None` = fails to compute.
    pub(crate) struct Gate(Mutex<Option<GateState>>);

    impl Gate {
        pub(crate) fn new(state: GateState) -> Arc<Self> {
            Arc::new(Self(Mutex::new(Some(state))))
        }

        pub(crate) fn set(&self, state: Option<GateState>) {
            *self.0.lock().unwrap() = state;
        }
    }

    impl karat_http::MigrationGate for Gate {
        fn check<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<GateState>> {
            if ctx.site.name == STUCK {
                return Box::pin(std::future::pending());
            }
            let state = self.0.lock().unwrap().clone();
            Box::pin(async move { state.ok_or_else(|| FrappeError::internal("DB down")) })
        }

        fn state<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
        ) -> BoxFuture<'a, Arc<karat_core::patch_state::MigrationState>> {
            Box::pin(async { Arc::default() })
        }
    }

    async fn setup() -> Option<(AppState, Arc<Site>, SiteQueue)> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        setup_in(PathBuf::from(sites), None).await
    }

    pub(crate) async fn setup_in(
        sites: PathBuf,
        gate: Option<Arc<Gate>>,
    ) -> Option<(AppState, Arc<Site>, SiteQueue)> {
        std::env::var("KARAT_TEST_REDIS").ok()?;
        let mut reg = Registry::new();
        if let Some(gate) = gate {
            reg.migration_gate(gate);
        }
        reg.session_layer(Arc::new(Guest));
        reg.web(WebMatch::Any, web_any);
        reg.job(JobSpec::new("frappe.uji.deadlock_sekali", deadlock_once));
        reg.job(JobSpec::new("frappe.uji.selalu_deadlock", always_deadlock));
        reg.job(JobSpec::new("frappe.uji.lambat", slow));
        reg.job(JobSpec::new("frappe.uji.failed", fail));
        reg.job(JobSpec::new("frappe.uji.bertingkat", nested));
        reg.job(JobSpec::new("frappe.uji.record_job", record_job));
        reg.job(JobSpec::new(
            "frappe.uji.retry_with_effects",
            retry_with_effects,
        ));
        reg.job(JobSpec::new(
            "frappe.uji.stuck_after_commit",
            stuck_after_commit,
        ));
        reg.job(JobSpec::new("frappe.uji.delete_in_steps", delete_in_steps));
        reg.job(JobSpec::new("frappe.uji.hang_with_lock", hang_with_lock));
        let q = RedisJobQueue::from_registry(&reg, 1);
        reg.job_queue(Arc::new(q));
        let config = AppConfig {
            sites,
            db_max_connections: 4,
            ..AppConfig::default()
        };
        let state = AppState::new(config, reg).unwrap();
        let site = state.sites.get("karat.localhost").await.unwrap();
        let sq = SiteQueue::new(
            RedisClients::default().get(redis_queue_url(&site)),
            site.cache.db_name(),
        );
        clean(&sq).await;
        Some((state, site, sq))
    }

    pub(crate) async fn clean(sq: &SiteQueue) {
        let mut c = redis::cmd("EVAL");
        c.arg("local n=0 for _,k in ipairs(redis.call('KEYS', ARGV[1])) do redis.call('DEL', k) n=n+1 end return n")
            .arg(0)
            .arg(format!("{}*", sq.prefix));
        sq.redis.query::<i64>(&c).await.unwrap();
    }

    fn env(method: &str, tag: &str, user: &str, timeout: u64) -> JobEnvelope {
        let mut kwargs = Map::new();
        kwargs.insert("tag".into(), json!(tag));
        JobEnvelope {
            id: JobId(format!("karat.localhost||{tag}")),
            site: "karat.localhost".into(),
            method: method.into(),
            queue: QueueName::Default,
            timeout,
            event: None,
            job_name: Some(method.into()),
            is_async: true,
            at_front: false,
            user: user.into(),
            max_attempts: None,
            kwargs,
        }
    }

    fn fast() -> ExecOptions {
        ExecOptions {
            retry_unit: Duration::from_millis(5),
            ..ExecOptions::default()
        }
    }

    fn uniq(tag: &str) -> String {
        format!("{tag}-{}", std::process::id())
    }

    /// `execute_job`: deadlock retry with the same user (`test_job_retry_preserves_user`), limit of 5 retries and then
    /// an Error Log, timeout -> failed + Error Log, other exceptions -> Error Log, unregistered method -> ImportError.
    #[tokio::test]
    async fn execution_retry_user_timeout_error() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let rec = RecLog::default();
        let t = uniq("retry1");
        let e = env(
            "frappe.uji.deadlock_sekali",
            &t,
            "user_limited@example.com",
            60,
        );
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert_eq!(out.outcome, Outcome::Finished);
        assert_eq!(out.retries, 1);
        assert_eq!(
            seen(&t),
            [
                "call n=1 user=user_limited@example.com none=true job=frappe.uji.deadlock_sekali",
                "call n=2 user=user_limited@example.com none=true job=frappe.uji.deadlock_sekali",
            ]
        );
        assert!(rec.0.lock().unwrap().is_empty());

        let t = uniq("retry6");
        let e = env("frappe.uji.selalu_deadlock", &t, "Administrator", 60);
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert!(matches!(out.outcome, Outcome::Failed(_)));
        assert_eq!(out.retries, MAX_RETRY_FOR_TEST);
        assert_eq!(seen(&t).len(), 6);
        let logged = rec.0.lock().unwrap().clone();
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "frappe.uji.selalu_deadlock");
        assert_eq!(logged[0].2, format!("karat.localhost||{t}"));

        let t = uniq("timeout");
        let e = env("frappe.uji.lambat", &t, "Administrator", 1);
        let started = Instant::now();
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert!(started.elapsed() < Duration::from_secs(5));
        let Outcome::Failed(exc) = &out.outcome else {
            panic!("not failed")
        };
        assert!(
            exc.contains("Task exceeded maximum timeout value (1 seconds)"),
            "{exc}"
        );
        assert_eq!(rec.0.lock().unwrap().len(), 2);

        let t = uniq("failed");
        let out = execute::execute(
            &state,
            site.clone(),
            &env("frappe.uji.failed", &t, "Administrator", 60),
            &rec,
            fast(),
        )
        .await;
        let Outcome::Failed(exc) = &out.outcome else {
            panic!("not failed")
        };
        assert!(exc.contains("division by zero"), "{exc}");
        let out = execute::execute(
            &state,
            site.clone(),
            &env("frappe.uji.tidak_ada", &uniq("x"), "Administrator", 60),
            &rec,
            fast(),
        )
        .await;
        let Outcome::Failed(exc) = &out.outcome else {
            panic!("not failed")
        };
        assert!(exc.contains("ImportError"), "{exc}");
        let titles: Vec<String> = rec.0.lock().unwrap().iter().map(|r| r.0.clone()).collect();
        assert_eq!(
            titles,
            [
                "frappe.uji.selalu_deadlock",
                "frappe.uji.lambat",
                "frappe.uji.failed",
                "frappe.uji.tidak_ada"
            ]
        );
        clean(&sq).await;
    }

    const MAX_RETRY_FOR_TEST: u32 = execute::MAX_RETRY;

    fn opts() -> WorkerOptions {
        let mut o = WorkerOptions::new(Vec::new()).unwrap();
        o.burst = true;
        o.poll = Duration::from_millis(10);
        o.reap_every = Duration::from_millis(1);
        o.exec = fast();
        o
    }

    async fn push(state: &AppState, site: &Site, e: &JobEnvelope) {
        let q = state.registry.get_job_queue().unwrap().clone();
        q.push(site, e.clone()).await.unwrap();
    }

    /// Worker `--burst`: a successful job, a failed job (Error Log + failed), and a nested job with
    /// `enqueue_after_commit` (pushed before the ack and run in the same round); exits once the queue is empty.
    #[tokio::test]
    async fn worker_burst_success_failure_nested() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let ok = uniq("w-ok");
        let bad = uniq("w-bad");
        let parent = uniq("w-induk");
        for e in [
            env("frappe.uji.record_job", &ok, "user_perm@example.com", 60),
            env("frappe.uji.failed", &bad, "Administrator", 60),
            env("frappe.uji.bertingkat", &parent, "Administrator", 60),
        ] {
            push(&state, &site, &e).await;
        }
        let rec = Arc::new(RecLog::default());
        let stats = run(
            state.clone(),
            vec!["karat.localhost".into()],
            opts(),
            rec.clone(),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert_eq!((stats.finished, stats.failed, stats.lost), (3, 1, 0));
        assert_eq!(
            seen(&ok),
            ["call n=1 user=user_perm@example.com none=true job=frappe.uji.record_job"]
        );
        assert_eq!(seen(&format!("{parent}-anak")).len(), 1);
        assert_eq!(
            sq.status(&JobId(format!("karat.localhost||{ok}")))
                .await
                .unwrap(),
            Some(JobStatus::Finished)
        );
        let failed = sq
            .record(&JobId(format!("karat.localhost||{bad}")))
            .await
            .unwrap();
        assert_eq!(failed.status, Some(JobStatus::Failed));
        assert!(failed.exc_info.unwrap().contains("division by zero"));
        assert_eq!(rec.0.lock().unwrap().len(), 1);
        assert_eq!(sq.pending().await.unwrap(), 0);
        assert!(
            !sq.worker_seen_since(0).await.unwrap(),
            "removed from the registry"
        );
        clean(&sq).await;
    }

    /// Reaper in the worker (DEV-47): an expired lease is requeued and then run; after `job_max_attempts`
    /// abandoned attempts -> failed + Error Log AbandonedJobError.
    #[tokio::test]
    async fn worker_reaper_requeue_and_abandon() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let now = now_ms(state.clock.as_ref());
        let again = uniq("r-ulang");
        let mut e_again = env("frappe.uji.record_job", &again, "Administrator", 60);
        e_again.queue = QueueName::Long;
        push(&state, &site, &e_again).await;
        // Another worker died after taking the job (a 1 ms lease that has already passed).
        let d = sq
            .dequeue(&[QueueName::Long], now - 10, 1, "mati", "w-mati")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d.attempts, 1);
        let gone = uniq("r-abandon");
        push(
            &state,
            &site,
            &env("frappe.uji.record_job", &gone, "Administrator", 60),
        )
        .await;
        for attempt in 1..=DEFAULT_MAX_ATTEMPTS {
            // `gone` (default queue) is taken and abandoned repeatedly; `again` (long) is only requeued by the reaper.
            let d = sq
                .dequeue(&[QueueName::Default], now - 10, 1, "mati", "w-mati")
                .await
                .unwrap()
                .unwrap();
            assert!(d.env.id.0.ends_with(&gone), "{d:?}");
            assert_eq!(d.attempts, attempt);
            if attempt < DEFAULT_MAX_ATTEMPTS {
                let r = sq.reap(now, DEFAULT_MAX_ATTEMPTS).await.unwrap();
                assert!(r.requeued.contains(&d.env.id), "{r:?}");
            }
        }
        let rec = Arc::new(RecLog::default());
        let stats = run(
            state.clone(),
            vec!["karat.localhost".into()],
            opts(),
            rec.clone(),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert_eq!(stats.abandoned, 1, "{stats:?}");
        assert_eq!(stats.finished, 1, "{stats:?}");
        assert_eq!(seen(&again).len(), 1);
        assert!(seen(&gone).is_empty());
        let logged = rec.0.lock().unwrap().clone();
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "frappe.uji.record_job");
        assert!(logged[0].1.contains("AbandonedJobError"), "{logged:?}");
        let r = sq
            .record(&JobId(format!("karat.localhost||{gone}")))
            .await
            .unwrap();
        assert_eq!(r.status, Some(JobStatus::Failed));
        clean(&sq).await;
    }

    /// A site with a broken config does not hold back other sites, is not reread in every loop round, and is served
    /// again once it is repaired.
    #[tokio::test]
    async fn unreadable_site() {
        let dir = std::env::temp_dir().join(uniq("karat-jobs-site-rusak"));
        for (site, config) in [
            ("a.localhost", r#"{"db_name": "_a"}"#),
            ("b.localhost", "{rusak"),
        ] {
            std::fs::create_dir_all(dir.join(site)).unwrap();
            std::fs::write(dir.join(site).join("site_config.json"), config).unwrap();
        }
        let mut reg = Registry::new();
        reg.session_layer(Arc::new(Guest));
        reg.web(WebMatch::Any, web_any);
        let config = AppConfig {
            sites: dir.clone(),
            ..AppConfig::default()
        };
        let state = AppState::new(config, reg).unwrap();
        let mut queues = SiteQueues::default();
        let hour = Duration::from_secs(3600);
        assert!(queues.get(&state, "b.localhost", hour).await.is_none());
        assert!(queues.get(&state, "a.localhost", hour).await.is_some());
        let fixed = r#"{"db_name": "_b"}"#;
        std::fs::write(dir.join("b.localhost/site_config.json"), fixed).unwrap();
        assert!(queues.get(&state, "b.localhost", hour).await.is_none());
        assert_eq!(queues.unreadable.len(), 1);
        let (_, sq) = queues
            .get(&state, "b.localhost", Duration::ZERO)
            .await
            .unwrap();
        assert!(sq.prefix.starts_with("_b|"), "{}", sq.prefix);
        assert!(queues.unreadable.is_empty());
        let mut queues = SiteQueues {
            refused_dbs: &["_b"],
            ..SiteQueues::default()
        };
        assert!(queues.get(&state, "a.localhost", hour).await.is_some());
        assert!(queues.get(&state, "b.localhost", hour).await.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Site whose gate is closed, or fails to compute: neither queued jobs nor jobs with an expired lease are touched,
    /// and their attempts do not increase. Once it opens both finish.
    #[tokio::test]
    async fn closed_site_job_left_in_queue() {
        let _g = SERIAL.lock().await;
        let gate = Gate::new(GateState::Held);
        let sites = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from);
        let ready = match sites {
            Some(sites) => setup_in(sites, Some(gate.clone())).await,
            None => None,
        };
        let Some((state, site, sq)) = ready else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let (waiting, interrupted) = (uniq("g-antre"), uniq("g-putus"));
        let mut e_interrupted = env("frappe.uji.record_job", &interrupted, "Administrator", 60);
        e_interrupted.queue = QueueName::Long;
        push(&state, &site, &e_interrupted).await;
        let now = now_ms(state.clock.as_ref());
        let d = sq
            .dequeue(&[QueueName::Long], now - 10, 1, "mati", "w-mati")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d.attempts, 1);
        let e_queued = env("frappe.uji.record_job", &waiting, "Administrator", 60);
        push(&state, &site, &e_queued).await;

        let app = "erpnext".to_owned();
        let reason = "installed_apps is empty".to_owned();
        for closed in [
            Some(GateState::Held),
            Some(GateState::Refused { app }),
            Some(GateState::InvalidApps { reason }),
            None,
        ] {
            gate.set(closed.clone());
            let stats = run(
                state.clone(),
                vec!["karat.localhost".into()],
                opts(),
                Arc::new(RecLog::default()),
                std::future::pending(),
            )
            .await
            .unwrap();
            assert_eq!(stats, WorkerStats::default(), "{closed:?}");
            // One queued, one with an expired lease.
            assert_eq!(sq.pending().await.unwrap(), 2, "{closed:?}");
            assert!(seen(&waiting).is_empty() && seen(&interrupted).is_empty());
        }

        gate.set(Some(GateState::Open));
        let stats = run(
            state.clone(),
            vec!["karat.localhost".into()],
            opts(),
            Arc::new(RecLog::default()),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert_eq!((stats.finished, stats.requeued), (2, 1), "{stats:?}");
        assert_eq!((seen(&waiting).len(), seen(&interrupted).len()), (1, 1));
        clean(&sq).await;
    }

    /// A running worker works through the queue as soon as the site opens, without a restart.
    #[tokio::test]
    async fn reopened_site_is_processed_without_restart() {
        let _g = SERIAL.lock().await;
        let gate = Gate::new(GateState::Held);
        let sites = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from);
        let ready = match sites {
            Some(sites) => setup_in(sites, Some(gate.clone())).await,
            None => None,
        };
        let Some((state, site, sq)) = ready else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let tag = uniq("g-buka");
        let e = env("frappe.uji.record_job", &tag, "Administrator", 60);
        push(&state, &site, &e).await;
        let mut o = opts();
        o.burst = false;
        o.reap_every = Duration::from_millis(50);
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let worker = run(
            state.clone(),
            vec!["karat.localhost".into()],
            o,
            Arc::new(RecLog::default()),
            async move { drop(stopped.await) },
        );
        let reopen = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(seen(&tag).is_empty(), "job taken while the site is closed");
            gate.set(Some(GateState::Open));
            let deadline = Instant::now() + Duration::from_secs(20);
            while seen(&tag).is_empty() {
                assert!(Instant::now() < deadline, "job not processed");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            stop.send(()).unwrap();
        };
        let (stats, ()) = tokio::join!(worker, reopen);
        assert_eq!(stats.unwrap().finished, 1);
        clean(&sq).await;
    }

    /// A site whose gate never answers (its DB is dead) does not hold back jobs of other sites, and the worker can
    /// still be stopped.
    #[tokio::test]
    async fn stuck_gate_does_not_block_other_sites() {
        let _g = SERIAL.lock().await;
        let Some(origin) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let dir = TempDir::new(&uniq("macet"));
        for site in ["karat.localhost", STUCK] {
            std::fs::create_dir_all(dir.0.join(site)).unwrap();
        }
        for file in [
            "common_site_config.json",
            "karat.localhost/site_config.json",
        ] {
            std::fs::copy(origin.join(file), dir.0.join(file)).unwrap();
        }
        let config = json!({"db_name": uniq("karat_macet"), "db_password": "x"}).to_string();
        std::fs::write(dir.0.join(STUCK).join("site_config.json"), config).unwrap();
        let gate = Gate::new(GateState::Open);
        let Some((state, site, sq)) = setup_in(dir.0.clone(), Some(gate)).await else {
            eprintln!("KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let tags = ["g-lain-1", "g-lain-2"].map(uniq);
        for tag in &tags {
            let e = env("frappe.uji.record_job", tag, "Administrator", 60);
            push(&state, &site, &e).await;
        }
        let mut o = opts();
        o.burst = false;
        o.reap_every = Duration::from_millis(50);
        let done = async {
            while tags.iter().any(|tag| seen(tag).is_empty()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let sites = vec![STUCK.to_owned(), "karat.localhost".to_owned()];
        let worker = run(state.clone(), sites, o, Arc::new(RecLog::default()), done);
        let stats = tokio::time::timeout(GATE_WAIT * 10, worker).await;
        assert_eq!(stats.expect("worker is stuck").unwrap().finished, 2);
        clean(&sq).await;
    }

    /// A gate that keeps failing to compute is checked less and less often; once it succeeds the interval goes back.
    #[tokio::test]
    async fn failing_gate_is_checked_less_and_less_often() {
        let _g = SERIAL.lock().await;
        let gate = Gate::new(GateState::Held);
        let sites = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from);
        let ready = match sites {
            Some(sites) => setup_in(sites, Some(gate.clone())).await,
            None => None,
        };
        let Some((state, site, _)) = ready else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let every = Duration::from_millis(1);
        let mut gates = Gates::default();
        let mut intervals = Vec::new();
        for answer in [None, None, None, Some(GateState::Held), None] {
            gate.set(answer);
            assert!(!gates.is_open(&state, &site, every).await);
            let closed = &gates.0[&site.name];
            intervals.push(closed.wait);
            tokio::time::sleep(closed.wait).await;
        }
        assert_eq!(intervals, [2, 4, 8, 1, 2].map(Duration::from_millis));
        gate.set(Some(GateState::Open));
        assert!(gates.is_open(&state, &site, every).await);
        assert!(gates.0.is_empty());
    }

    /// The operator's own `maintenance_mode` does not hold back jobs, as in `background_jobs.py:execute_job`.
    #[tokio::test]
    async fn operator_maintenance_does_not_hold_jobs() {
        let _g = SERIAL.lock().await;
        let Some(origin) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let dir = TempDir::new(&uniq("maintenance"));
        std::fs::create_dir_all(dir.0.join("karat.localhost")).unwrap();
        for file in [
            "common_site_config.json",
            "karat.localhost/site_config.json",
        ] {
            let text = std::fs::read_to_string(origin.join(file)).unwrap();
            let mut config: Json = serde_json::from_str(&text).unwrap();
            config["maintenance_mode"] = json!(1);
            std::fs::write(dir.0.join(file), config.to_string()).unwrap();
        }
        let gate = Gate::new(GateState::Open);
        let Some((state, site, sq)) = setup_in(dir.0.clone(), Some(gate)).await else {
            eprintln!("KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        assert!(site.config.truthy("maintenance_mode"));
        let tag = uniq("g-operator");
        let e = env("frappe.uji.record_job", &tag, "Administrator", 60);
        push(&state, &site, &e).await;
        let stats = run(
            state.clone(),
            vec!["karat.localhost".into()],
            opts(),
            Arc::new(RecLog::default()),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert_eq!(stats.finished, 1, "{stats:?}");
        clean(&sq).await;
    }

    /// Temporary directory per test, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("karat-jobs-{tag}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn touch(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            std::fs::write(&p, b"x").unwrap();
            p
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Wait until `tag` has recorded `what` (20 seconds at most).
    async fn wait_seen(tag: &str, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !seen(tag).iter().any(|w| w == what) {
            assert!(Instant::now() < deadline, "{tag}: {what} not recorded");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Push `e` and then hold its lease like a worker (`dequeue` with a token).
    async fn take(
        state: &AppState,
        site: &Site,
        sq: &SiteQueue,
        e: &JobEnvelope,
    ) -> (Dequeued, String) {
        push(state, site, e).await;
        let token = format!("token-{}", e.id);
        let d = sq
            .dequeue(
                &[e.queue],
                now_ms(state.clock.as_ref()),
                lease_ms(site),
                &token,
                "w-uji",
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d.env.id, e.id);
        (d, token)
    }

    /// G2A-2 (K-M5-34): the deadlock retry path runs the ready items of the failed attempt before its `Ctx` is dropped:
    /// `after_rollback` (`database.py:Database.rollback` 1260-1279) plus the `Job` and `Fs` items of an intermediate
    /// commit that is already committed. Before the fix all three files remained and the callbacks never ran.
    #[tokio::test]
    async fn deadlock_retry_runs_after_rollback_and_midway_commit() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let t = uniq("g2a2");
        let dir = TempDir::new(&t);
        let files = ["commit-job.txt", "commit-fs.txt", "rollback.txt"].map(|f| dir.touch(f));
        let mut e = env("frappe.uji.retry_with_effects", &t, "Administrator", 60);
        e.kwargs
            .insert("dir".into(), json!(dir.0.to_string_lossy()));
        let rec = RecLog::default();
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert_eq!(out.outcome, Outcome::Finished);
        assert_eq!(out.retries, 1);
        for f in &files {
            assert!(!f.exists(), "{} still exists", f.display());
        }
        assert!(rec.0.lock().unwrap().is_empty());
        clean(&sq).await;
    }

    /// G2A-1 (K-M5-34): the after-commit queue of the job's last commit runs before the ack. While the after-commit
    /// callback runs, the `enqueue_after_commit` child is already queued and the parent is still `started` with a
    /// lease; a worker aborted there (grace exhausted, process dead) leaves a `started` job that the reaper requeues
    /// (at-least-once, DEV-47). Before the fix the parent was already `finished` (ack first), so the interrupted
    /// effects were lost permanently.
    #[tokio::test]
    async fn worker_abort_while_after_commit_not_acked() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let t = uniq("g2a1-ack");
        let e = env("frappe.uji.stuck_after_commit", &t, "Administrator", 60);
        let (job, token) = take(&state, &site, &sq, &e).await;
        let task = tokio::spawn(run_job(
            state.clone(),
            site.clone(),
            sq.clone(),
            job,
            token,
            Arc::new(RecLog::default()),
            fast(),
        ));
        wait_seen(&t, "callback started").await;
        assert_eq!(sq.status(&e.id).await.unwrap(), Some(JobStatus::Started));
        assert_eq!(
            sq.len(QueueName::Default).await.unwrap(),
            1,
            "the child is already pushed before the ack"
        );
        task.abort();
        assert!(matches!(task.await, Err(e) if e.is_cancelled()));
        let r = sq.record(&e.id).await.unwrap();
        assert_eq!(r.status, Some(JobStatus::Started));
        assert!(r.lease_token.is_some());
        let later = now_ms(state.clock.as_ref()) + lease_ms(&site) + 1_000;
        let reaped = sq.reap(later, DEFAULT_MAX_ATTEMPTS).await.unwrap();
        assert!(reaped.requeued.contains(&e.id), "{reaped:?}");
        clean(&sq).await;
    }

    /// K-M7-5: a job that a user stops ends in the middle of a query. Its transaction is rolled back (the next job gets
    /// the row lock) and its connection does not stay behind: there are more rounds than connections.
    #[tokio::test]
    async fn stopped_job_releases_its_transaction() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        for i in 0..6 {
            let t = uniq(&format!("stop-{i}"));
            let e = env("frappe.uji.hang_with_lock", &t, "Administrator", 60);
            let (job, token) = take(&state, &site, &sq, &e).await;
            let task = tokio::spawn(run_job(
                state.clone(),
                site.clone(),
                sq.clone(),
                job,
                token,
                Arc::new(RecLog::default()),
                fast(),
            ));
            wait_seen(&t, "locked").await;
            let now = now_ms(state.clock.as_ref());
            assert!(sq.stop(&e.id, now).await.unwrap());
            let end = tokio::time::timeout(Duration::from_secs(5), task).await;
            assert!(matches!(end, Ok(Ok(TaskEnd::Failed))), "round {i}");
            assert_eq!(sq.status(&e.id).await.unwrap(), Some(JobStatus::Stopped));
        }
        clean(&sq).await;
    }

    /// G2A-1 (K-M5-34, `delete_bulk`): in a job `Ctx` the `frappe.db.after_commit` callbacks run on every intermediate
    /// commit, so a worker aborted after two committed documents does not leave the files of either on disk (orphans:
    /// the reaper's repeat does not call `on_trash` for names that are already deleted). Before the fix the callbacks
    /// were deferred to the end of the job and lost together with the task.
    #[tokio::test]
    async fn worker_abort_midway_commit_leaves_no_files() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let t = uniq("g2a1-berkas");
        let dir = TempDir::new(&t);
        let files: Vec<PathBuf> = (0..3)
            .map(|i| dir.touch(&format!("berkas-{i}.txt")))
            .collect();
        let mut e = env("frappe.uji.delete_in_steps", &t, "Administrator", 60);
        e.kwargs
            .insert("dir".into(), json!(dir.0.to_string_lossy()));
        let (job, token) = take(&state, &site, &sq, &e).await;
        let task = tokio::spawn(run_job(
            state.clone(),
            site.clone(),
            sq.clone(),
            job,
            token,
            Arc::new(RecLog::default()),
            fast(),
        ));
        wait_seen(&t, "macet").await;
        task.abort();
        assert!(matches!(task.await, Err(e) if e.is_cancelled()));
        assert!(
            !files[0].exists() && !files[1].exists(),
            "file of a committed document left behind"
        );
        assert!(files[2].exists());
        assert_eq!(sq.status(&e.id).await.unwrap(), Some(JobStatus::Started));
        clean(&sq).await;
    }
}
