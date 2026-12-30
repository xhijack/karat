//! The Redis queue (`KARAT_JOBS_BACKEND=redis`, M5-D9 b and e; stage S10): counterpart of the RQ queue used by
//! `frappe.enqueue` (`utils/background_jobs.py:enqueue`, `get_queue`, `get_job`, `get_job_status`) together with the
//! started/finished/failed registries of RQ 2.6.1 (`rq/queue.py`, `rq/registry.py`), on top of raw Lua scripts
//! (`EVALSHA`, with `SCRIPT LOAD` as the fallback on `NOSCRIPT`; the workspace crate `redis` has no `script` feature,
//! jobs.md 7.1).
//!
//! Key model (jobs.md 7.2), all prefixed with the site DB `<db>|karat:jobs:` (M2-D1) in the site's `redis_queue` Redis
//! (dev/CI = the Karat Redis 6320), so that `flush_karat_redis <db>` clears them and parallel agents are isolated; the
//! queue keys belong to Karat's persistent patterns (`karat_core::cache::KARAT_RESERVED_KEYS`), so `clear_cache` does
//! not delete them (M5-D9 e):
//!
//! | Key | Type | Content |
//! | --- | --- | --- |
//! | `q:<queue>` | LIST | ids of queued jobs (RPUSH; `at_front` LPUSH; the worker LPOPs through `dequeue.lua`) |
//! | `job:<id>` | HASH | `envelope` (JSON [`JobEnvelope`]), `status`, `queue`, `created_at`, `enqueued_at`, `started_at`, `ended_at` (ms epoch), `attempts`, `worker`, `lease_token`, `exc_info`, `result_ttl`, `failure_ttl` |
//! | `started:<queue>` | ZSET | id -> lease deadline (ms epoch; visibility timeout, DEV-47) |
//! | `finished:<queue>`, `failed:<queue>` | ZSET | id -> expiry (ms epoch) |
//! | `workers` + `worker:<name>` | ZSET + HASH with a TTL | the worker registry (heartbeat; WARN of `karat serve` M5-D9 g) |
//!
//! A strict client, not fail-open (unlike the cache, DEV-24): an unreachable queue Redis raises the error
//! `redis.exceptions.ConnectionError` (upstream `get_queue`/`enqueue_call`), so a request that enqueues fails with 500.
//! `result_ttl`/`failure_ttl` (`conf.rq_results_ttl`/`conf.rq_job_failure_ttl`,
//! `enqueue_call(failure_ttl=..., result_ttl=...)`) are read from the site config at push time and stored in the job
//! hash (not in the envelope; review G1 C8).

use karat_core::clock::Clock;
use karat_core::jobs::{
    EnqueueRequest, JobEnvelope, JobId, JobQueue, JobStatus, JobView, QueueName,
    RQ_FAILED_JOBS_LIMIT, RQ_JOB_FAILURE_TTL, RQ_RESULTS_TTL, WorkerInfo, run_enqueue,
};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_http::pipeline::check_hook_app_installed;
use karat_http::registry::{JobSpec, Registry};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Upstream's default `redis_queue` (`config.py:_apply_common_env_overrides`; same as
/// `karat_core::config` and the realtime publisher) if the site config does not name one.
pub const DEFAULT_REDIS_QUEUE: &str = "redis://127.0.0.1:11311";
/// The timeout for opening a connection to the queue Redis (a Karat addition; an error, not fail-open).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// The timeout for one reply of the queue Redis.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

/// An error of the Redis queue.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobsError {
    /// Redis is unreachable, the connection broke, a timeout, or an invalid URL (`redis.exceptions.ConnectionError`).
    #[error("redis.exceptions.ConnectionError: {0}")]
    Connection(String),
    /// A Redis/Lua reply that does not have the expected shape, or another server error.
    #[error("redis.exceptions.ResponseError: {0}")]
    Response(String),
}

impl From<JobsError> for FrappeError {
    fn from(e: JobsError) -> Self {
        FrappeError::internal(e)
    }
}

fn redis_error(e: &redis::RedisError) -> JobsError {
    if e.is_io_error() || e.is_connection_refusal() || e.is_connection_dropped() || e.is_timeout() {
        JobsError::Connection(e.to_string())
    } else {
        JobsError::Response(e.to_string())
    }
}

/// A raw Lua script (`crates/karat-jobs/src/lua/*.lua`).
#[derive(Debug, Clone, Copy)]
pub struct Script {
    pub name: &'static str,
    pub src: &'static str,
}

pub const ENQUEUE: Script = Script {
    name: "enqueue",
    src: include_str!("lua/enqueue.lua"),
};
pub const DEQUEUE: Script = Script {
    name: "dequeue",
    src: include_str!("lua/dequeue.lua"),
};
pub const HEARTBEAT: Script = Script {
    name: "heartbeat",
    src: include_str!("lua/heartbeat.lua"),
};
pub const FINISH: Script = Script {
    name: "finish",
    src: include_str!("lua/finish.lua"),
};
pub const REAP: Script = Script {
    name: "reap",
    src: include_str!("lua/reap.lua"),
};
pub const DELETE: Script = Script {
    name: "delete",
    src: include_str!("lua/delete.lua"),
};
pub const TRUNCATE: Script = Script {
    name: "truncate",
    src: include_str!("lua/truncate.lua"),
};
pub const STOP: Script = Script {
    name: "stop",
    src: include_str!("lua/stop.lua"),
};

/// The queue Redis client of one URL: one `ConnectionManager` (created lazily inside the tokio runtime) and the shas of
/// the scripts that have been loaded.
pub struct JobsRedis {
    url: String,
    manager: Result<ConnectionManager, String>,
    shas: Mutex<HashMap<&'static str, String>>,
}

impl std::fmt::Debug for JobsRedis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobsRedis")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// The URL without credentials, for logs and error messages.
fn redact(url: &str) -> String {
    match (url.find("://"), url.rfind('@')) {
        (Some(scheme), Some(at)) if at > scheme + 3 => {
            format!("{}***{}", &url[..scheme + 3], &url[at..])
        }
        _ => url.to_owned(),
    }
}

impl JobsRedis {
    /// Must be called inside a tokio runtime (`ConnectionManager` spawns a background task).
    fn new(url: &str) -> Self {
        let manager = redis::Client::open(url)
            .and_then(|client| {
                let config = ConnectionManagerConfig::new()
                    .set_number_of_retries(0)
                    .set_connection_timeout(Some(CONNECT_TIMEOUT))
                    .set_response_timeout(Some(RESPONSE_TIMEOUT));
                ConnectionManager::new_lazy_with_config(client, config)
            })
            .map_err(|e| e.to_string());
        Self {
            url: redact(url),
            manager,
            shas: Mutex::new(HashMap::new()),
        }
    }

    fn conn(&self) -> Result<ConnectionManager, JobsError> {
        self.manager
            .as_ref()
            .cloned()
            .map_err(|e| JobsError::Connection(format!("invalid redis_queue {}: {e}", self.url)))
    }

    /// One Redis command.
    pub async fn query<T: redis::FromRedisValue>(&self, cmd: &redis::Cmd) -> Result<T, JobsError> {
        let mut c = self.conn()?;
        cmd.query_async(&mut c).await.map_err(|e| {
            let err = redis_error(&e);
            tracing::debug!(url = %self.url, error = %err, "Redis queue command failed");
            err
        })
    }

    /// The replies of the commands of `pipe`, in one round trip.
    async fn pipeline<T: redis::FromRedisValue>(
        &self,
        pipe: &redis::Pipeline,
    ) -> Result<T, JobsError> {
        let mut c = self.conn()?;
        pipe.query_async(&mut c).await.map_err(|e| redis_error(&e))
    }

    fn cached_sha(&self, name: &'static str) -> Option<String> {
        self.shas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    async fn load(&self, script: &Script) -> Result<String, JobsError> {
        let mut c = redis::cmd("SCRIPT");
        c.arg("LOAD").arg(script.src);
        let sha: String = self.query(&c).await?;
        self.shas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(script.name, sha.clone());
        Ok(sha)
    }

    /// `EVALSHA <sha> 0 ARGV...`; the sha is loaded through `SCRIPT LOAD` the first time and loaded again once if Redis
    /// answers `NOSCRIPT` (Redis restart, `SCRIPT FLUSH`). The script builds its keys from the prefix in ARGV (a single
    /// Redis, not a cluster).
    pub async fn eval(&self, script: &Script, args: &[String]) -> Result<redis::Value, JobsError> {
        let mut sha = match self.cached_sha(script.name) {
            Some(s) => s,
            None => self.load(script).await?,
        };
        for attempt in 0..2 {
            let mut c = redis::cmd("EVALSHA");
            c.arg(&sha).arg(0);
            for a in args {
                c.arg(a);
            }
            let mut conn = self.conn()?;
            match c.query_async::<redis::Value>(&mut conn).await {
                Ok(v) => return Ok(v),
                Err(e) if e.code() == Some("NOSCRIPT") && attempt == 0 => {
                    sha = self.load(script).await?;
                }
                Err(e) => {
                    return Err(match redis_error(&e) {
                        JobsError::Response(m) => {
                            JobsError::Response(format!("script {}: {m}", script.name))
                        }
                        other => other,
                    });
                }
            }
        }
        Err(JobsError::Response(format!(
            "script {}: repeated NOSCRIPT",
            script.name
        )))
    }
}

/// One client per `redis_queue` URL per process (created at first use, inside the tokio runtime).
#[derive(Debug, Default)]
pub struct RedisClients {
    map: Mutex<HashMap<String, Arc<JobsRedis>>>,
}

impl RedisClients {
    pub fn get(&self, url: &str) -> Arc<JobsRedis> {
        self.map
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(url.to_owned())
            .or_insert_with(|| Arc::new(JobsRedis::new(url)))
            .clone()
    }
}

/// `redis_queue` of the site config (the upstream default if absent).
pub fn redis_queue_url(site: &Site) -> &str {
    site.config
        .str("redis_queue")
        .filter(|u| !u.is_empty())
        .unwrap_or(DEFAULT_REDIS_QUEUE)
}

/// The prefix of the queue keys of the DB `db` (`<db>|karat:jobs:`).
pub fn prefix(db: &str) -> String {
    format!("{db}|karat:jobs:")
}

/// All queue names (ARGV of the scripts that sweep the registries).
fn queue_names() -> impl Iterator<Item = String> {
    QueueName::ALL.iter().map(|q| q.as_str().to_owned())
}

/// Epoch milliseconds from the Karat clock (D-2: one source of time).
pub fn now_ms(clock: &dyn Clock) -> u64 {
    let ms = clock.now_utc().unix_timestamp_nanos() / 1_000_000;
    u64::try_from(ms).unwrap_or(0)
}

/// `cint(conf.<key>) or default` for the registry TTLs (`enqueue`: `frappe.conf.rq_job_failure_ttl or
/// RQ_JOB_FAILURE_TTL`, `frappe.conf.rq_results_ttl or RQ_RESULTS_TTL`).
fn conf_ttl(site: &Site, key: &str, default: u64) -> i64 {
    match site.config.int(key) {
        Some(n) if n != 0 => n,
        _ => i64::try_from(default).unwrap_or(i64::MAX),
    }
}

/// A job that a worker took ([`SiteQueue::dequeue`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Dequeued {
    pub env: JobEnvelope,
    pub queue: QueueName,
    /// The number of the attempt (1 = first; goes up every time it is taken again after its lease expired).
    pub attempts: u64,
}

/// The result of [`SiteQueue::reap`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reaped {
    /// Jobs that were queued again (lease expired, attempts < limit).
    pub requeued: Vec<JobId>,
    /// Jobs that became `failed` "AbandonedJobError" (DEV-47): id and envelope (for the Error Log).
    pub abandoned: Vec<(JobId, Option<JobEnvelope>)>,
}

/// The result of [`SiteQueue::heartbeat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lease {
    /// Extended.
    Held,
    /// Taken by the reaper, or the job was enqueued again or deleted.
    Lost,
    /// A user stopped the job ([`SiteQueue::stop`]).
    Stopped,
}

/// The `exc_info` of a stopped job (RQ `Worker.handle_work_horse_exit`).
pub const STOPPED_EXC_INFO: &str = "Job stopped by user, work-horse terminated.";

/// Jobs read per round trip by [`SiteQueue::fetch`].
const FETCH_CHUNK: usize = 200;

/// The content of a job hash (for tests and `karat worker`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobRecord {
    pub status: Option<JobStatus>,
    pub queue: Option<QueueName>,
    pub envelope: Option<JobEnvelope>,
    pub attempts: u64,
    pub exc_info: Option<String>,
    pub lease_token: Option<String>,
}

/// The `exc_info` of an abandoned job (DEV-47; counterpart of RQ's text "Moved to FailedJobRegistry, due to
/// AbandonedJobError").
pub const ABANDONED_EXC_INFO: &str = "Moved to FailedJobRegistry, due to AbandonedJobError";

/// The queue of one site DB: the queue Redis client and its key prefix. All operations are atomic through Lua scripts.
#[derive(Debug, Clone)]
pub struct SiteQueue {
    pub redis: Arc<JobsRedis>,
    pub prefix: String,
}

fn as_str(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(b) => Some(String::from_utf8_lossy(b).into_owned()),
        redis::Value::SimpleString(s) => Some(s.clone()),
        redis::Value::Int(n) => Some(n.to_string()),
        _ => None,
    }
}

fn as_int(v: &redis::Value) -> Option<i64> {
    match v {
        redis::Value::Int(n) => Some(*n),
        other => as_str(other).and_then(|s| s.parse().ok()),
    }
}

fn bad_reply(what: &str, v: &redis::Value) -> JobsError {
    JobsError::Response(format!("unexpected {what} reply: {v:?}"))
}

fn parse_env(raw: &str) -> Result<JobEnvelope, JobsError> {
    serde_json::from_str(raw).map_err(|e| JobsError::Response(format!("broken job envelope: {e}")))
}

impl SiteQueue {
    pub fn new(redis: Arc<JobsRedis>, db: &str) -> Self {
        Self {
            redis,
            prefix: prefix(db),
        }
    }

    fn key(&self, rest: &str) -> String {
        format!("{}{rest}", self.prefix)
    }

    /// Push `env` (`enqueue.lua`): the hash is overwritten, status `queued`, the id goes into the queue. Returns the
    /// queue length.
    pub async fn push(
        &self,
        env: &JobEnvelope,
        now_ms: u64,
        result_ttl: i64,
        failure_ttl: i64,
    ) -> Result<u64, JobsError> {
        let raw = serde_json::to_string(env)
            .map_err(|e| JobsError::Response(format!("job envelope cannot be serialized: {e}")))?;
        let mut args = vec![
            self.prefix.clone(),
            env.id.0.clone(),
            env.queue.as_str().to_owned(),
            if env.at_front { "1" } else { "0" }.to_owned(),
            raw,
            now_ms.to_string(),
            result_ttl.to_string(),
            failure_ttl.to_string(),
        ];
        args.extend(queue_names());
        let v = self.redis.eval(&ENQUEUE, &args).await?;
        as_int(&v)
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| bad_reply("enqueue", &v))
    }

    /// The job status (`get_job_status`): `None` if the hash does not exist (`NoSuchJobError`, also after
    /// `result_ttl`).
    pub async fn status(&self, id: &JobId) -> Result<Option<JobStatus>, JobsError> {
        let mut c = redis::cmd("HGET");
        c.arg(self.key(&format!("job:{id}"))).arg("status");
        let s: Option<String> = self.redis.query(&c).await?;
        Ok(s.as_deref().and_then(JobStatus::parse))
    }

    /// The whole content of the job hash.
    pub async fn record(&self, id: &JobId) -> Result<JobRecord, JobsError> {
        let mut c = redis::cmd("HGETALL");
        c.arg(self.key(&format!("job:{id}")));
        let m: HashMap<String, String> = self.redis.query(&c).await?;
        let envelope = match m.get("envelope") {
            Some(raw) => Some(parse_env(raw)?),
            None => None,
        };
        Ok(JobRecord {
            status: m.get("status").and_then(|s| JobStatus::parse(s)),
            queue: m.get("queue").and_then(|q| QueueName::parse(q)),
            envelope,
            attempts: m.get("attempts").and_then(|a| a.parse().ok()).unwrap_or(0),
            exc_info: m.get("exc_info").cloned(),
            lease_token: m.get("lease_token").cloned(),
        })
    }

    /// `job.delete()` (`delete.lua`).
    pub async fn delete(&self, id: &JobId) -> Result<(), JobsError> {
        let mut args = vec![self.prefix.clone(), id.0.clone()];
        args.extend(queue_names());
        self.redis.eval(&DELETE, &args).await.map(|_| ())
    }

    /// `q.count` (`LLEN q:<queue>`, including duplicate ids, like RQ).
    pub async fn len(&self, queue: QueueName) -> Result<u64, JobsError> {
        let mut c = redis::cmd("LLEN");
        c.arg(self.key(&format!("q:{queue}")));
        self.redis.query(&c).await
    }

    /// The content of the queue `queue` from the front (`at_front` tests).
    pub async fn ids(&self, queue: QueueName) -> Result<Vec<String>, JobsError> {
        let mut c = redis::cmd("LRANGE");
        c.arg(self.key(&format!("q:{queue}"))).arg(0).arg(-1);
        self.redis.query(&c).await
    }

    /// The job ids in the started registry of `queue` (`ZRANGE started:<queue>`, ordered by lease deadline):
    /// counterpart of RQ's `StartedJobRegistry.get_job_ids()` and of the jobs that the workers of that queue are
    /// running (`utils/background_jobs.py:get_running_jobs_in_queue`, used by `get_jobs`). This key is under
    /// `karat:jobs:*` (a persistent pattern), so `clear_cache` does not delete it (G4C-1, K-M5-76 b). Stale ids (lease
    /// expired, not yet taken by `reap`) are included; the caller checks the status in the job hash.
    pub async fn started_ids(&self, queue: QueueName) -> Result<Vec<String>, JobsError> {
        let mut c = redis::cmd("ZRANGE");
        c.arg(self.key(&format!("started:{queue}"))).arg(0).arg(-1);
        self.redis.query(&c).await
    }

    /// `fetch_job_ids(queue, status)` (`core/doctype/rq_job/rq_job.py`). Karat has no deferred, scheduled, or canceled
    /// jobs; a stopped job is in the failed registry.
    pub async fn registry_ids(
        &self,
        queue: QueueName,
        status: JobStatus,
    ) -> Result<Vec<String>, JobsError> {
        match status {
            JobStatus::Queued => self.ids(queue).await,
            JobStatus::Started => self.started_ids(queue).await,
            JobStatus::Finished | JobStatus::Failed => {
                let mut c = redis::cmd("ZRANGE");
                c.arg(self.key(&format!("{}:{queue}", status.as_str())))
                    .arg(0)
                    .arg(-1);
                self.redis.query(&c).await
            }
            _ => Ok(Vec::new()),
        }
    }

    /// `Job.fetch_many(ids)`: in the order of `ids`, without the jobs that no longer exist.
    pub async fn fetch(&self, ids: &[JobId]) -> Result<Vec<JobView>, JobsError> {
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(FETCH_CHUNK) {
            let mut pipe = redis::pipe();
            for id in chunk {
                pipe.cmd("HMGET").arg(self.key(&format!("job:{id}"))).arg(&[
                    "envelope",
                    "status",
                    "created_at",
                    "started_at",
                    "ended_at",
                    "exc_info",
                ]);
            }
            let rows: Vec<Vec<Option<String>>> = self.redis.pipeline(&pipe).await?;
            for row in rows {
                let [env, status, created, started, ended, exc_info] =
                    <[Option<String>; 6]>::try_from(row)
                        .map_err(|_| JobsError::Response("HMGET: unexpected length".into()))?;
                let (Some(env), Some(status)) = (env, status.as_deref().and_then(JobStatus::parse))
                else {
                    continue;
                };
                let ms = |v: Option<String>| v.and_then(|v| v.parse::<u64>().ok());
                out.push(JobView {
                    envelope: parse_env(&env)?,
                    status,
                    created_ms: ms(created).unwrap_or(0),
                    started_ms: ms(started),
                    ended_ms: ms(ended),
                    exc_info,
                });
            }
        }
        Ok(out)
    }

    /// End a running job at a user's request (`stop.lua`). `false` if it is not running.
    pub async fn stop(&self, id: &JobId, now_ms: u64) -> Result<bool, JobsError> {
        let args = [
            self.prefix.clone(),
            id.0.clone(),
            now_ms.to_string(),
            STOPPED_EXC_INFO.to_owned(),
        ];
        let v = self.redis.eval(&STOP, &args).await?;
        Ok(as_int(&v) == Some(1))
    }

    /// Jobs whose lease is still valid at `now_ms`, in all queues. A worker that died leaves its ids behind until
    /// `reap`, which treats a deadline <= now as expired (`reap.lua`).
    pub async fn running(&self, now_ms: u64) -> Result<u64, JobsError> {
        let mut n = 0u64;
        for q in QueueName::ALL {
            let mut c = redis::cmd("ZCOUNT");
            c.arg(self.key(&format!("started:{q}")))
                .arg(format!("({now_ms}"))
                .arg("+inf");
            let running: u64 = self.redis.query(&c).await?;
            n += running;
        }
        Ok(n)
    }

    /// Queued jobs plus running jobs (all queues): counterpart of the harness probe `karat_jobs_idle`.
    pub async fn pending(&self) -> Result<u64, JobsError> {
        let mut n = 0u64;
        for q in QueueName::ALL {
            n += self.len(q).await?;
            let mut c = redis::cmd("ZCARD");
            c.arg(self.key(&format!("started:{q}")));
            let started: u64 = self.redis.query(&c).await?;
            n += started;
        }
        Ok(n)
    }

    /// Take the next job from `queues` (order = priority) and hold a lease of `lease_ms` with `token`
    /// (`dequeue.lua`).
    pub async fn dequeue(
        &self,
        queues: &[QueueName],
        now_ms: u64,
        lease_ms: u64,
        token: &str,
        worker: &str,
    ) -> Result<Option<Dequeued>, JobsError> {
        let mut args = vec![
            self.prefix.clone(),
            now_ms.to_string(),
            lease_ms.to_string(),
            token.to_owned(),
            worker.to_owned(),
        ];
        args.extend(queues.iter().map(|q| q.as_str().to_owned()));
        let v = self.redis.eval(&DEQUEUE, &args).await?;
        let items = match &v {
            redis::Value::Nil => return Ok(None),
            redis::Value::Array(items) if items.len() == 4 => items,
            _ => return Err(bad_reply("dequeue", &v)),
        };
        let queue = as_str(&items[1])
            .and_then(|q| QueueName::parse(&q))
            .ok_or_else(|| bad_reply("dequeue", &v))?;
        let raw = as_str(&items[2]).ok_or_else(|| bad_reply("dequeue", &v))?;
        let attempts = as_int(&items[3])
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| bad_reply("dequeue", &v))?;
        Ok(Some(Dequeued {
            env: parse_env(&raw)?,
            queue,
            attempts,
        }))
    }

    /// Extend the lease (`heartbeat.lua`).
    pub async fn heartbeat(
        &self,
        id: &JobId,
        queue: QueueName,
        token: &str,
        now_ms: u64,
        lease_ms: u64,
    ) -> Result<Lease, JobsError> {
        let args = [
            self.prefix.clone(),
            id.0.clone(),
            queue.as_str().to_owned(),
            token.to_owned(),
            now_ms.to_string(),
            lease_ms.to_string(),
        ];
        let v = self.redis.eval(&HEARTBEAT, &args).await?;
        match as_int(&v) {
            Some(1) => Ok(Lease::Held),
            Some(2) => Ok(Lease::Stopped),
            Some(0) => Ok(Lease::Lost),
            _ => Err(bad_reply("heartbeat", &v)),
        }
    }

    /// End a job that has a token (`finish.lua`): `ok` -> `finished` (TTL `result_ttl`), otherwise `failed` (TTL
    /// `failure_ttl`, `exc_info`). `false` if the token is stale (nothing is changed).
    pub async fn finish(
        &self,
        id: &JobId,
        queue: QueueName,
        token: &str,
        outcome: &Outcome,
        now_ms: u64,
    ) -> Result<bool, JobsError> {
        let (ok, exc) = match outcome {
            Outcome::Finished => ("1", ""),
            Outcome::Failed(exc) => ("0", exc.as_str()),
        };
        let args = [
            self.prefix.clone(),
            id.0.clone(),
            queue.as_str().to_owned(),
            token.to_owned(),
            ok.to_owned(),
            now_ms.to_string(),
            exc.to_owned(),
        ];
        let v = self.redis.eval(&FINISH, &args).await?;
        Ok(as_int(&v) == Some(1))
    }

    /// `truncate_failed_registry` (`truncate.lua`) with `limit` = `conf.rq_failed_jobs_limit or 1000`; entries of the
    /// failed registry that have expired at `now_ms` are cleaned up first (RQ's `get_job_ids(cleanup=True)`).
    pub async fn truncate_failed(&self, limit: u64, now_ms: u64) -> Result<u64, JobsError> {
        let from = limit.saturating_sub(1);
        let mut args = vec![self.prefix.clone(), from.to_string(), now_ms.to_string()];
        args.extend(queue_names());
        let v = self.redis.eval(&TRUNCATE, &args).await?;
        as_int(&v)
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| bad_reply("truncate", &v))
    }

    /// Jobs with an expired lease (`reap.lua`, DEV-47): queued again up to `max_attempts`, then `failed`.
    pub async fn reap(&self, now_ms: u64, max_attempts: u64) -> Result<Reaped, JobsError> {
        let mut args = vec![
            self.prefix.clone(),
            now_ms.to_string(),
            max_attempts.to_string(),
            ABANDONED_EXC_INFO.to_owned(),
        ];
        args.extend(queue_names());
        let v = self.redis.eval(&REAP, &args).await?;
        let redis::Value::Array(parts) = &v else {
            return Err(bad_reply("reap", &v));
        };
        let (Some(redis::Value::Array(req)), Some(redis::Value::Array(failed))) =
            (parts.first(), parts.get(1))
        else {
            return Err(bad_reply("reap", &v));
        };
        let mut out = Reaped::default();
        for id in req {
            out.requeued
                .push(JobId(as_str(id).ok_or_else(|| bad_reply("reap", &v))?));
        }
        for pair in failed.chunks(2) {
            let id = pair
                .first()
                .and_then(as_str)
                .ok_or_else(|| bad_reply("reap", &v))?;
            let env = pair
                .get(1)
                .and_then(as_str)
                .filter(|s| !s.is_empty())
                .and_then(|s| parse_env(&s).ok());
            out.abandoned.push((JobId(id), env));
        }
        Ok(out)
    }

    /// Record a heartbeat of the worker `name` (ZSET `workers` with an ms epoch score, HASH `worker:<name>` with TTL
    /// `ttl_secs`).
    pub async fn worker_heartbeat(
        &self,
        name: &str,
        now_ms: u64,
        info: &[(&str, String)],
        ttl_secs: u64,
    ) -> Result<(), JobsError> {
        let mut c = redis::cmd("ZADD");
        c.arg(self.key("workers")).arg(now_ms).arg(name);
        self.redis.query::<i64>(&c).await?;
        // Members without a heartbeat for 1 hour are dropped (RQ cleans its worker registry when a worker stops/by
        // TTL).
        let mut c = redis::cmd("ZREMRANGEBYSCORE");
        c.arg(self.key("workers"))
            .arg("-inf")
            .arg(now_ms.saturating_sub(3_600_000));
        self.redis.query::<i64>(&c).await?;
        let wk = self.key(&format!("worker:{name}"));
        if !info.is_empty() {
            let mut c = redis::cmd("HSET");
            c.arg(&wk);
            for (k, v) in info {
                c.arg(*k).arg(v);
            }
            self.redis.query::<i64>(&c).await?;
        }
        let mut c = redis::cmd("EXPIRE");
        c.arg(&wk).arg(ttl_secs);
        self.redis.query::<i64>(&c).await.map(|_| ())
    }

    /// The worker `name` stops: remove it from the registry.
    pub async fn worker_gone(&self, name: &str) -> Result<(), JobsError> {
        let mut c = redis::cmd("ZREM");
        c.arg(self.key("workers")).arg(name);
        self.redis.query::<i64>(&c).await?;
        let mut c = redis::cmd("DEL");
        c.arg(self.key(&format!("worker:{name}")));
        self.redis.query::<i64>(&c).await.map(|_| ())
    }

    /// The workers whose hash is still alive (heartbeat TTL), ordered by name.
    pub async fn workers(&self, now_ms: u64) -> Result<Vec<WorkerInfo>, JobsError> {
        let mut c = redis::cmd("ZRANGE");
        c.arg(self.key("workers")).arg(0).arg(-1);
        let mut names: Vec<String> = self.redis.query(&c).await?;
        names.sort();
        let running = self.running_by_worker().await?;
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let mut c = redis::cmd("HGETALL");
            c.arg(self.key(&format!("worker:{name}")));
            let m: HashMap<String, String> = self.redis.query(&c).await?;
            if !m.is_empty() {
                let current = running.get(&name).cloned();
                let mut info = worker_info(name, &m, now_ms);
                info.busy |= current.is_some();
                info.current_job = current;
                out.push(info);
            }
        }
        Ok(out)
    }

    /// The oldest running job of this site per worker name.
    async fn running_by_worker(&self) -> Result<HashMap<String, JobId>, JobsError> {
        let mut ids = Vec::new();
        for q in QueueName::ALL {
            ids.extend(self.started_ids(q).await?);
        }
        let mut oldest: HashMap<String, (u64, JobId)> = HashMap::new();
        for chunk in ids.chunks(FETCH_CHUNK) {
            let mut pipe = redis::pipe();
            for id in chunk {
                pipe.cmd("HMGET")
                    .arg(self.key(&format!("job:{id}")))
                    .arg(&["worker", "started_at"]);
            }
            let rows: Vec<(Option<String>, Option<u64>)> = self.redis.pipeline(&pipe).await?;
            for (id, (worker, started)) in chunk.iter().zip(rows) {
                let (Some(worker), Some(started)) = (worker, started) else {
                    continue;
                };
                let entry = oldest
                    .entry(worker)
                    .or_insert_with(|| (started, JobId(id.clone())));
                if started < entry.0 {
                    *entry = (started, JobId(id.clone()));
                }
            }
        }
        Ok(oldest.into_iter().map(|(w, (_, id))| (w, id)).collect())
    }

    /// The number of workers with a heartbeat since `since_ms`.
    pub async fn workers_seen_since(&self, since_ms: u64) -> Result<u64, JobsError> {
        let mut c = redis::cmd("ZCOUNT");
        c.arg(self.key("workers")).arg(since_ms).arg("+inf");
        self.redis.query(&c).await
    }

    /// There is a worker with a heartbeat since `since_ms`.
    pub async fn worker_seen_since(&self, since_ms: u64) -> Result<bool, JobsError> {
        Ok(self.workers_seen_since(since_ms).await? > 0)
    }
}

/// The content of the hash `worker:<name>` as [`WorkerInfo`]. One Karat worker runs up to `concurrency` jobs at a time,
/// so its working time is divided by its age times `concurrency` (one job at a time in RQ, `compute_utilization`).
fn worker_info(name: String, m: &HashMap<String, String>, now_ms: u64) -> WorkerInfo {
    let num = |k: &str| m.get(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let age = match num("birth_ms") {
        0 => 0,
        birth => now_ms.saturating_sub(birth),
    };
    let capacity = age.saturating_mul(num("concurrency").max(1));
    let utilization = if capacity == 0 {
        0.0
    } else {
        num("busy_ms") as f64 / capacity as f64 * 100.0
    };
    WorkerInfo {
        name,
        queues: m.get("queues").cloned().unwrap_or_default(),
        failed_jobs: num("failed"),
        utilization,
        pid: num("pid"),
        birth_ms: num("birth_ms"),
        seen_ms: num("seen_ms"),
        finished_jobs: num("finished"),
        busy_ms: num("busy_ms"),
        busy: num("running") > 0,
        current_job: None,
    }
}

/// The result of a job execution for [`SiteQueue::finish`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    /// `exc_info` (Karat-style error text, DEV-37).
    Failed(String),
}

/// The Redis queue (see the module docs). One instance per process, installed by the composition through
/// `Registry::job_queue` ([`crate::install`]).
pub struct RedisJobQueue {
    specs: HashMap<String, Arc<JobSpec>>,
    site_count: usize,
    clients: Arc<RedisClients>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for RedisJobQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisJobQueue")
            .field("site_count", &self.site_count)
            .finish_non_exhaustive()
    }
}

impl RedisJobQueue {
    /// A queue with a copy of the jobs registered in `reg` (for `now=True`/`call_now`) and `site_count` (`_site_count`,
    /// the `_check_queue_size` limit).
    pub fn from_registry(reg: &Registry, site_count: usize) -> Self {
        Self::with_clock(reg, site_count, Arc::new(karat_core::clock::SystemClock))
    }

    /// [`RedisJobQueue::from_registry`] with a given clock (tests).
    pub fn with_clock(reg: &Registry, site_count: usize, clock: Arc<dyn Clock>) -> Self {
        Self {
            specs: reg.jobs().map(|s| (s.method.clone(), s.clone())).collect(),
            site_count,
            clients: Arc::new(RedisClients::default()),
            clock,
        }
    }

    /// The queue of the DB of `site` in its `redis_queue` Redis.
    pub fn site_queue(&self, site: &Site) -> SiteQueue {
        SiteQueue::new(
            self.clients.get(redis_queue_url(site)),
            site.cache.db_name(),
        )
    }

    async fn push_env(&self, site: &Site, env: JobEnvelope) -> FrappeResult<()> {
        let q = self.site_queue(site);
        let result_ttl = conf_ttl(site, "rq_results_ttl", RQ_RESULTS_TTL);
        let failure_ttl = conf_ttl(site, "rq_job_failure_ttl", RQ_JOB_FAILURE_TTL);
        q.push(&env, now_ms(self.clock.as_ref()), result_ttl, failure_ttl)
            .await?;
        tracing::debug!(job_id = %env.id, method = %env.method, queue = %env.queue, "job pushed to the Redis queue");
        Ok(())
    }
}

/// `conf.rq_failed_jobs_limit or RQ_FAILED_JOBS_LIMIT` (`truncate_failed_registry`).
pub fn failed_jobs_limit(site: &Site) -> u64 {
    match site.config.int("rq_failed_jobs_limit") {
        Some(n) if n > 0 => u64::try_from(n).unwrap_or(RQ_FAILED_JOBS_LIMIT),
        _ => RQ_FAILED_JOBS_LIMIT,
    }
}

/// `frappe.get_attr(method)` for a method that was not registered through `Registry::job`.
pub fn unknown_job(method: &str) -> FrappeError {
    FrappeError::new(
        ExcType::ImportError,
        format!("Karat: job {method} is not registered (Registry::job)"),
    )
}

/// The DocType whose read permission enables the `primary_action` button of `QueueOverloaded`.
const SYSTEM_HEALTH_REPORT: &str = "System Health Report";
/// The message title of `_check_queue_size` (`title=_("Queue Overloaded")`).
const QUEUE_OVERLOADED_TITLE: &str = "Queue Overloaded";

/// The `primary_action` of `utils/background_jobs.py:_check_queue_size` (803-807): the button "Monitor System Health"
/// that opens the System Health Report form.
pub fn monitor_system_health_action() -> Json {
    serde_json::json!({
        "label": "Monitor System Health",
        "client_action": "frappe.set_route",
        "args": ["Form", SYSTEM_HEALTH_REPORT],
    })
}

/// `frappe.has_permission("System Health Report")` (ptype `read`, without a document, without throw) for the user of
/// `ctx`, through `PermBridge::check_doctype_permission` (`karat-perm`). The side effects of the bridge on
/// `message_log`, `flags.disable_traceback`, and `flags.error_message` are discarded, because upstream's
/// `has_permission(throw=False)` does not write anything (`print_logs=False`). The bridge uses
/// `ignore_share_permissions=True`; Desk does not create a DocShare on the Single System Health Report, so the result
/// is the same. Without the bridge (tests without `karat-perm`): `false`.
async fn can_read_system_health_report(ctx: &mut Ctx) -> bool {
    let Some(perm) = karat_http::bridge::perm_bridge(ctx) else {
        return false;
    };
    let log = ctx.message_log.clone();
    let disable_traceback = ctx.flags.disable_traceback;
    let error_message = ctx.flags.error_message.clone();
    let ok = perm
        .check_doctype_permission(ctx, SYSTEM_HEALTH_REPORT, "read")
        .await
        .is_ok();
    ctx.message_log = log;
    ctx.flags.disable_traceback = disable_traceback;
    ctx.flags.error_message = error_message;
    ok
}

/// `frappe.enqueue` of the Redis queue: [`run_enqueue`] (steps 1-13), then the `primary_action` of the
/// `QueueOverloaded` message (`_check_queue_size`:
/// `primary_action=primary_action if frappe.has_permission("System Health Report") else None`; review G1 section 4.4
/// S10, K-M5-22). `run_enqueue` (karat-core) has no path to `karat-perm`, so the button is attached here to the message
/// that `throw` just pushed; `mute_messages` = no message, nothing is attached.
async fn enqueue_redis(
    q: &RedisJobQueue,
    ctx: &mut Ctx,
    req: EnqueueRequest,
) -> FrappeResult<Option<JobId>> {
    let before = ctx.message_log.len();
    let result = run_enqueue(q, ctx, req).await;
    if let Err(e) = &result {
        let thrown = ctx.message_log.len() == before + 1
            && ctx
                .message_log
                .last()
                .is_some_and(|m| m.title == QUEUE_OVERLOADED_TITLE);
        if e.exc == ExcType::QueueOverloaded
            && thrown
            && can_read_system_health_report(ctx).await
            && let Some(m) = ctx.message_log.last_mut()
        {
            m.primary_action = Some(monitor_system_health_action());
        }
    }
    result
}

impl JobQueue for RedisJobQueue {
    fn enqueue<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, FrappeResult<Option<JobId>>> {
        Box::pin(enqueue_redis(self, ctx, req))
    }

    /// `enqueue_call` without another check (directly from `run_enqueue`, or `enqueue_after_commit` after the commit):
    /// the same `job_id` overwrites the hash and is pushed again (V1, RQ `push_job_id`).
    fn push<'a>(&'a self, site: &'a Site, env: JobEnvelope) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(self.push_env(site, env))
    }

    fn job_status<'a>(
        &'a self,
        ctx: &'a Ctx,
        id: &'a JobId,
    ) -> BoxFuture<'a, FrappeResult<Option<JobStatus>>> {
        Box::pin(async move { Ok(self.site_queue(&ctx.site).status(id).await?) })
    }

    fn delete_job<'a>(&'a self, ctx: &'a Ctx, id: &'a JobId) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move { Ok(self.site_queue(&ctx.site).delete(id).await?) })
    }

    /// `q.count` of this site's queue (upstream: the RQ queue is shared by all sites of the bench; the
    /// `_check_queue_size` limit is already raised by 50 per site, so a count per site is at most as strict; jobs.md
    /// 6.2 item 15).
    fn queue_len<'a>(&'a self, ctx: &'a Ctx, queue: QueueName) -> BoxFuture<'a, FrappeResult<u64>> {
        Box::pin(async move { Ok(self.site_queue(&ctx.site).len(queue).await?) })
    }

    fn workers<'a>(&'a self, ctx: &'a Ctx) -> BoxFuture<'a, FrappeResult<Vec<WorkerInfo>>> {
        Box::pin(async move {
            let now = now_ms(self.clock.as_ref());
            Ok(self.site_queue(&ctx.site).workers(now).await?)
        })
    }

    fn job_ids<'a>(
        &'a self,
        ctx: &'a Ctx,
        queue: QueueName,
        status: JobStatus,
    ) -> BoxFuture<'a, FrappeResult<Vec<JobId>>> {
        Box::pin(async move {
            let ids = self
                .site_queue(&ctx.site)
                .registry_ids(queue, status)
                .await?;
            Ok(ids.into_iter().map(JobId).collect())
        })
    }

    fn fetch_jobs<'a>(
        &'a self,
        ctx: &'a Ctx,
        ids: &'a [JobId],
    ) -> BoxFuture<'a, FrappeResult<Vec<JobView>>> {
        Box::pin(async move { Ok(self.site_queue(&ctx.site).fetch(ids).await?) })
    }

    fn stop_job<'a>(&'a self, ctx: &'a Ctx, id: &'a JobId) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async move {
            let now = now_ms(self.clock.as_ref());
            Ok(self.site_queue(&ctx.site).stop(id, now).await?)
        })
    }

    fn scheduler_running<'a>(&'a self, ctx: &'a Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async move {
            let redis = self.clients.get(redis_queue_url(&ctx.site));
            let sched = crate::scheduler::SchedRedis::new(redis, ctx.site.cache.db_name());
            Ok(sched.running(now_ms(self.clock.as_ref())).await?)
        })
    }

    fn site_count(&self) -> usize {
        self.site_count
    }

    /// `frappe.call(method, **kwargs)` in the caller's transaction (`now=True`).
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
}

#[cfg(test)]
pub(crate) mod tests {
    //! Tests of the Redis queue against a real Karat Redis (`KARAT_TEST_REDIS`, exported by the rust stage of
    //! `scripts/ci.sh`; without it they are skipped with a message). Every test uses a random DB
    //! `karat_test_jobs_<pid>_<n>` (its own key prefix, rule A9) and deletes its keys afterwards; Redis is never
    //! FLUSHALLed.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::after_commit::AfterCommit;
    use karat_core::{RequestHead, SiteConfig};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Rule A9 (K-M5-9) on the failure path (proposal G3-fix-b, review G3 section 4.5): on drop, also when a test
    /// panics before its normal cleanup, the guard deletes all keys `<prefix>|*` in the Redis `url` (the pattern of the
    /// guard `Work` in `karat-cli/tests/backup_restore.rs`). A new Redis client on its own thread and runtime: the
    /// test's client is bound to the test's runtime, and that `current_thread` runtime is blocked until this drop is
    /// done.
    pub(crate) struct A9Keys {
        url: String,
        prefix: String,
    }

    impl A9Keys {
        pub(crate) fn new(url: &str, prefix: &str) -> Self {
            Self {
                url: url.to_owned(),
                prefix: prefix.to_owned(),
            }
        }
    }

    impl Drop for A9Keys {
        fn drop(&mut self) {
            let (url, prefix) = (self.url.clone(), self.prefix.clone());
            let done = std::thread::spawn(move || -> Result<u64, String> {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                rt.block_on(async {
                    let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                        std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                    karat_core::cache::SiteCache::new(backend, &prefix)
                        .delete_pattern("*")
                        .await
                        .map_err(|e| e.to_string())
                })
            })
            .join();
            if !matches!(done, Ok(Ok(_))) {
                eprintln!(
                    "A9: Redis keys {}|* were not deleted: {done:?}",
                    self.prefix
                );
            }
        }
    }

    #[test]
    fn worker_info_computes_utilization_per_slot() {
        let m = |kv: &[(&str, &str)]| -> HashMap<String, String> {
            kv.iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        let info = worker_info(
            "w1".into(),
            &m(&[
                ("queues", "short,default"),
                ("birth_ms", "1000"),
                ("concurrency", "2"),
                ("busy_ms", "500"),
                ("failed", "3"),
                ("finished", "4"),
                ("running", "1"),
                ("pid", "77"),
                ("seen_ms", "1900"),
            ]),
            2000,
        );
        assert_eq!(info.queues, "short,default");
        assert_eq!(info.failed_jobs, 3);
        assert_eq!(info.utilization, 25.0);
        assert_eq!((info.pid, info.birth_ms, info.seen_ms), (77, 1000, 1900));
        assert_eq!(
            (info.finished_jobs, info.busy_ms, info.busy),
            (4, 500, true)
        );
        // A worker of an old version does not write its birth time.
        let old = worker_info("w0".into(), &m(&[("queues", "long")]), 2000);
        assert_eq!((old.failed_jobs, old.utilization), (0, 0.0));
    }

    /// Negative test for A9 (proposal G3-fix-b): a test that panics after it wrote a key with a random prefix does not
    /// leave its key in the shared Karat Redis if it holds [`A9Keys`]; without the guard its key stays behind (proof
    /// that this test catches the failure path). The panic happens inside a `current_thread` runtime, same as
    /// `#[tokio::test]`.
    #[test]
    fn a9_guard_drops_keys_when_test_panics() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS is not set, A9 test skipped");
            return;
        };
        let on_runtime = |url: String, prefix: String, guarded: bool, panic: bool| {
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let _a9 = guarded.then(|| A9Keys::new(&url, &prefix));
                    let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                        std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                    let cache = karat_core::cache::SiteCache::new(backend, &prefix);
                    if panic {
                        assert!(cache.raw_set_nx_ex("a9", "1", 300).await.unwrap());
                        panic!("deliberate panic before the normal cleanup (A9 test)");
                    }
                    cache
                        .backend()
                        .keys(&format!("{prefix}|*"))
                        .await
                        .unwrap()
                        .len()
                })
            })
            .join()
        };
        for guarded in [true, false] {
            let prefix = format!(
                "karat_test_a9_jobs_{}_{}",
                std::process::id(),
                u8::from(guarded)
            );
            let died = on_runtime(url.clone(), prefix.clone(), guarded, true);
            assert!(died.is_err(), "the mock test must panic");
            let left = on_runtime(url.clone(), prefix.clone(), false, false).unwrap();
            assert_eq!(left, usize::from(!guarded), "guarded={guarded}");
            drop(A9Keys::new(&url, &prefix));
            assert_eq!(on_runtime(url.clone(), prefix, false, false).unwrap(), 0);
        }
    }

    fn redis_url() -> Option<String> {
        let url = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty());
        if url.is_none() {
            eprintln!("KARAT_TEST_REDIS is not set, Redis queue test skipped");
        }
        url
    }

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn test_db() -> String {
        format!(
            "karat_test_jobs_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Delete all keys `<db>|karat:jobs:*` of this test (SCAN + DEL, without FLUSHALL).
    async fn cleanup(q: &SiteQueue) {
        let mut cursor = 0u64;
        loop {
            let mut c = redis::cmd("SCAN");
            c.arg(cursor)
                .arg("MATCH")
                .arg(format!("{}*", q.prefix))
                .arg("COUNT")
                .arg(1000);
            let (next, keys): (u64, Vec<String>) = q.redis.query(&c).await.unwrap();
            if !keys.is_empty() {
                let mut d = redis::cmd("DEL");
                for k in &keys {
                    d.arg(k);
                }
                q.redis.query::<i64>(&d).await.unwrap();
            }
            if next == 0 {
                break;
            }
            cursor = next;
        }
    }

    struct Fixture {
        queue: Arc<RedisJobQueue>,
        ctx: Ctx,
        sq: SiteQueue,
    }

    impl Fixture {
        async fn done(self) {
            cleanup(&self.sq).await;
        }
    }

    fn site_for(db: &str, url: &str, extra: Json) -> Arc<Site> {
        let mut conf = serde_json::json!({"db_name": db, "redis_queue": url});
        if let (Json::Object(c), Json::Object(e)) = (&mut conf, extra) {
            c.extend(e);
        }
        let Json::Object(m) = conf else {
            unreachable!()
        };
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_lazy_with(opts);
        Arc::new(Site::with_memory_cache(
            "jobs.localhost",
            SiteConfig(m),
            pool,
        ))
    }

    fn fixture(url: &str, extra: Json, site_count: usize) -> Fixture {
        let db = test_db();
        let site = site_for(&db, url, extra);
        let queue = Arc::new(RedisJobQueue::from_registry(
            &Registry::default(),
            site_count,
        ));
        let mut ctx = Ctx::new(
            site.clone(),
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(karat_core::clock::SystemClock),
            Arc::new(karat_core::settings::SingleDoc::new("System Settings")),
        );
        ctx.set_user("user_limited@example.com", Some("System User".into()));
        ctx.ext.insert::<Arc<dyn JobQueue>>(queue.clone());
        // A9 on the failure path (G3-fix-b): the keys `<db>|*` are deleted when `Ctx` is dropped, also if the test
        // panics.
        ctx.ext.insert(A9Keys::new(url, &db));
        let sq = queue.site_queue(&site);
        Fixture { queue, ctx, sq }
    }

    fn req(method: &'static str, job_id: Option<&str>, dedup: bool) -> EnqueueRequest {
        let mut r = EnqueueRequest::new(method);
        r.job_id = job_id.map(str::to_owned);
        r.deduplicate = dedup;
        r
    }

    /// Run the next job like a worker: take it with a token, then end it with `outcome`.
    async fn work(sq: &SiteQueue, outcome: Outcome) -> JobId {
        let d = sq
            .dequeue(&QueueName::ALL, 1_000, 60_000, "tok", "uji")
            .await
            .unwrap()
            .expect("a job is available");
        assert!(
            sq.finish(&d.env.id, d.queue, "tok", &outcome, 2_000)
                .await
                .unwrap()
        );
        d.env.id
    }

    /// `now=True`: `frappe/__init__.py:get_attr` (1143-1147) rejects an app that is not installed before the handler.
    /// Without Redis and a DB: `call_now` does not touch the queue, and a path `frappe.*` does not read
    /// `installed_apps`.
    #[tokio::test]
    async fn call_now_app_must_be_installed() {
        let mut reg = Registry::default();
        for method in ["app_lain.tasks.x", "frappe.uji.x"] {
            reg.job(JobSpec::new(method, |_, _| {
                Box::pin(async { Ok(Some(Json::from(1))) })
            }));
        }
        let q = RedisJobQueue::from_registry(&reg, 1);
        let ctx = |apps: Option<&[&str]>| {
            let site = site_for("karat_test_jobs_app", "redis://127.0.0.1:1", Json::Null);
            if let Some(apps) = apps {
                let apps = apps.iter().map(|a| (*a).to_owned()).collect();
                karat_db::globals::prime_installed_apps(&site, apps);
            }
            Ctx::new(
                site,
                RequestHead::for_test("POST", "/api/method/x", &[]),
                Arc::new(karat_core::clock::SystemClock),
                Arc::new(karat_core::settings::SingleDoc::new("System Settings")),
            )
        };
        let mut c = ctx(Some(&["frappe"]));
        let e = q
            .call_now(&mut c, "app_lain.tasks.x", Map::new())
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::AppNotInstalledError, "{e:?}");
        let mut c = ctx(Some(&["frappe", "app_lain"]));
        let out = q.call_now(&mut c, "app_lain.tasks.x", Map::new()).await;
        assert_eq!(out.unwrap(), Some(Json::from(1)));
        let out = q.call_now(&mut ctx(None), "frappe.uji.x", Map::new()).await;
        assert_eq!(out.unwrap(), Some(Json::from(1)));
    }

    /// `test_auto_job_dedup` (`core/doctype/rq_job/test_rq_job.py`): a queued job blocks an enqueue with the same
    /// `job_id` (`None`); after it finished, and after it failed, an enqueue with dedup is accepted again (the old job
    /// is deleted first).
    #[tokio::test]
    async fn dedup_like_test_auto_job_dedup() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let m = "frappe.tests.bg_job";
        let job1 = f
            .ctx
            .enqueue(req(m, Some("test_dedup"), true))
            .await
            .unwrap();
        let id = job1.clone().unwrap();
        assert_eq!(id.as_str(), "jobs.localhost||test_dedup");
        assert_eq!(
            f.ctx
                .enqueue(req(m, Some("test_dedup"), true))
                .await
                .unwrap(),
            None
        );
        assert_eq!(f.sq.len(QueueName::Default).await.unwrap(), 1);
        // A running job blocks too.
        let d =
            f.sq.dequeue(&QueueName::ALL, 1_000, 60_000, "t1", "uji")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Started));
        assert_eq!(
            f.ctx
                .enqueue(req(m, Some("test_dedup"), true))
                .await
                .unwrap(),
            None
        );
        assert!(
            f.sq.finish(&d.env.id, d.queue, "t1", &Outcome::Finished, 2_000)
                .await
                .unwrap()
        );
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Finished));
        let job3 = f
            .ctx
            .enqueue(req(m, Some("test_dedup"), true))
            .await
            .unwrap();
        assert_eq!(job3, Some(id.clone()));
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));
        work(&f.sq, Outcome::Failed("ZeroDivisionError".into())).await;
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Failed));
        let job4 = f
            .ctx
            .enqueue(req(m, Some("test_dedup"), true))
            .await
            .unwrap();
        assert_eq!(job4, Some(id.clone()));
        let rec = f.sq.record(&id).await.unwrap();
        assert_eq!(rec.status, Some(JobStatus::Queued));
        assert_eq!(
            rec.exc_info, None,
            "the old failed job is deleted before it is enqueued again"
        );
        assert_eq!(rec.attempts, 0);
        work(&f.sq, Outcome::Finished).await;
        f.done().await;
    }

    /// `test_enqueue_at_front`: an `at_front` job is in front of the jobs that are already queued.
    #[tokio::test]
    async fn at_front_goes_first() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let low = f
            .ctx
            .enqueue(req("frappe.x.low", None, false))
            .await
            .unwrap()
            .unwrap();
        let mut r = req("frappe.x.high", None, false);
        r.at_front = true;
        let high = f.ctx.enqueue(r).await.unwrap().unwrap();
        assert_eq!(
            f.sq.ids(QueueName::Default).await.unwrap(),
            [high.0.clone(), low.0.clone()]
        );
        let d =
            f.sq.dequeue(&QueueName::ALL, 1, 60_000, "t", "uji")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(d.env.id, high);
        assert_eq!(d.env.method, "frappe.x.high");
        assert_eq!(d.env.user, "user_limited@example.com");
        f.done().await;
    }

    /// `test_enqueue_after_commit` and the G1C-1 semantics (K-M5-22): `enqueue_after_commit` is not in the queue before
    /// the commit (the dedup does not see it), goes in after the commit, is dropped on rollback (a dedup after the
    /// rollback is accepted). A direct enqueue is in Redis before the commit and stays there even if the transaction
    /// rolls back.
    #[tokio::test]
    async fn enqueue_after_commit_commit_and_rollback() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let m = "frappe.x.after";
        let id = JobId("jobs.localhost||ac1".into());
        let mut r = req(m, Some("ac1"), false);
        r.enqueue_after_commit = true;
        assert_eq!(f.ctx.enqueue(r.clone()).await.unwrap(), None);
        assert_eq!(f.sq.status(&id).await.unwrap(), None);
        // A dedup before the commit does not see an after-commit job that has not been pushed yet.
        let pre = f.ctx.enqueue(req(m, Some("ac1"), true)).await.unwrap();
        assert_eq!(pre, Some(id.clone()));
        f.sq.delete(&id).await.unwrap();
        f.ctx.db.commit_and_chain().await.unwrap();
        let ready = f.ctx.db.take_ready();
        assert_eq!(ready.len(), 1);
        for item in ready {
            let AfterCommit::Enqueue(env) = item else {
                panic!("not an Enqueue")
            };
            karat_http::after_commit_jobs::push_after_commit(&mut f.ctx, env).await;
        }
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));

        let id2 = JobId("jobs.localhost||ac2".into());
        let mut r2 = req(m, Some("ac2"), false);
        r2.enqueue_after_commit = true;
        f.ctx.enqueue(r2).await.unwrap();
        f.ctx.db.rollback_and_chain().await.unwrap();
        assert!(f.ctx.db.take_ready().is_empty(), "dropped on rollback");
        f.ctx.db.commit_and_chain().await.unwrap();
        assert!(f.ctx.db.take_ready().is_empty());
        assert_eq!(f.sq.status(&id2).await.unwrap(), None);
        // A dedup after the rollback is accepted.
        let again = f.ctx.enqueue(req(m, Some("ac2"), true)).await.unwrap();
        assert_eq!(again, Some(id2.clone()));

        // Direct enqueue: in Redis before the commit, not dropped by a rollback (jobs.md 2.1 step 13).
        let direct = f
            .ctx
            .enqueue(req(m, Some("d1"), false))
            .await
            .unwrap()
            .unwrap();
        f.ctx.db.rollback_and_chain().await.unwrap();
        assert_eq!(f.sq.status(&direct).await.unwrap(), Some(JobStatus::Queued));
        assert_eq!(f.ctx.enqueue(req(m, Some("d1"), true)).await.unwrap(), None);
        f.done().await;
    }

    /// `_check_queue_size`: `QueueOverloaded` 503 when `q.count >= max_queued_jobs + 50 * site`, also for
    /// `enqueue_after_commit`; other queues do not count.
    #[tokio::test]
    async fn queue_overloaded() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, serde_json::json!({"max_queued_jobs": 2}), 0);
        for _ in 0..2 {
            f.ctx.enqueue(req("frappe.x.y", None, false)).await.unwrap();
        }
        for after in [false, true] {
            let mut r = req("frappe.x.y", None, false);
            r.enqueue_after_commit = after;
            let e = f.ctx.enqueue(r).await.unwrap_err();
            assert_eq!(e.exc, ExcType::QueueOverloaded);
            assert_eq!(e.http_status_code(), 503);
            assert_eq!(
                e.message,
                "Too many queued background jobs (2). Please retry after some time."
            );
        }
        let mut r = req("frappe.x.y", None, false);
        r.queue = QueueName::Long;
        assert!(f.ctx.enqueue(r).await.unwrap().is_some());
        f.done().await;
    }

    /// Test permission bridge: `check_doctype_permission` passes if `allow`, otherwise it replicates the side effects
    /// of the failing `karat-perm` bridge (permission log, `disable_traceback`, `error_message`).
    struct FakePerm {
        allow: bool,
        asked: Mutex<Vec<(String, String)>>,
    }

    impl karat_http::bridge::PermBridge for FakePerm {
        fn check_doctype_permission<'a>(
            &'a self,
            ctx: &'a mut Ctx,
            doctype: &'a str,
            ptype: &'a str,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async move {
                self.asked
                    .lock()
                    .unwrap()
                    .push((doctype.to_owned(), ptype.to_owned()));
                if self.allow {
                    return Ok(());
                }
                ctx.message_log.clear();
                let _ = ctx.msgprint(karat_core::messages::MsgPrint::new("log izin"));
                ctx.flags.disable_traceback = true;
                ctx.flags.error_message = Some("No permission".into());
                Err(FrappeError::new(ExcType::PermissionError, ""))
            })
        }

        fn list_values<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _doctype: &'a str,
            _fields: &'a [&'a str],
            _filters: &'a Json,
        ) -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>> {
            Box::pin(async { Ok(None) })
        }

        fn masked_fields<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _meta: &'a karat_core::DocMeta,
            _parenttype: Option<&'a str>,
        ) -> BoxFuture<'a, FrappeResult<Vec<String>>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    /// The `_check_queue_size` `primary_action` "Monitor System Health" only if
    /// `frappe.has_permission("System Health Report")` (review G1 section 4.4 S10, K-M5-22); no side effects of a
    /// failed permission check are left; without a permission bridge there is no button; other messages in
    /// `message_log` are not touched.
    #[tokio::test]
    async fn queue_overloaded_primary_action() {
        let Some(url) = redis_url() else { return };
        for allow in [Some(true), Some(false), None] {
            let mut f = fixture(&url, serde_json::json!({"max_queued_jobs": 1}), 0);
            f.ctx.enqueue(req("frappe.x.y", None, false)).await.unwrap();
            let perm = Arc::new(FakePerm {
                allow: allow.unwrap_or(false),
                asked: Mutex::new(Vec::new()),
            });
            if allow.is_some() {
                f.ctx
                    .ext
                    .insert::<Arc<dyn karat_http::bridge::PermBridge>>(perm.clone());
            }
            let _ = f
                .ctx
                .msgprint(karat_core::messages::MsgPrint::new("pesan sebelumnya"));
            let e = f
                .ctx
                .enqueue(req("frappe.x.y", None, false))
                .await
                .unwrap_err();
            assert_eq!(e.exc, ExcType::QueueOverloaded);
            assert_eq!(f.ctx.message_log.len(), 2, "{allow:?}");
            assert_eq!(f.ctx.message_log[0].primary_action, None);
            let m = &f.ctx.message_log[1];
            assert_eq!(m.title, "Queue Overloaded");
            assert!(!f.ctx.flags.disable_traceback);
            assert_eq!(f.ctx.flags.error_message, None);
            if allow == Some(true) {
                assert_eq!(
                    m.primary_action,
                    Some(serde_json::json!({
                        "label": "Monitor System Health",
                        "client_action": "frappe.set_route",
                        "args": ["Form", "System Health Report"],
                    }))
                );
                let j = m.to_json();
                assert_eq!(j["primary_action"]["label"], "Monitor System Health");
            } else {
                assert_eq!(m.primary_action, None, "{allow:?}");
            }
            let asked = perm.asked.lock().unwrap().clone();
            if allow.is_some() {
                assert_eq!(asked, [("System Health Report".into(), "read".into())]);
            } else {
                assert!(asked.is_empty());
            }
            f.done().await;
        }
    }

    /// A job with its own attempt limit: 1 goes straight to `failed` like RQ while other jobs are queued again. A limit
    /// higher than the site's does not add attempts.
    #[tokio::test]
    async fn reap_job_attempt_limit() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let mut ids = Vec::new();
        for (method, max_attempts) in [
            ("frappe.x.sekali", Some(1)),
            ("frappe.x.biasa", None),
            ("frappe.x.banyak", Some(9)),
        ] {
            let mut r = req(method, None, false);
            r.max_attempts = max_attempts;
            ids.push(f.ctx.enqueue(r).await.unwrap().unwrap());
        }
        for (t, requeued, abandoned) in [
            (10_000, vec![&ids[1], &ids[2]], vec![&ids[0]]),
            (20_000, vec![], vec![&ids[1], &ids[2]]),
        ] {
            while f
                .sq
                .dequeue(&[QueueName::Default], t, 1_000, "A", "w1")
                .await
                .unwrap()
                .is_some()
            {}
            let r = f.sq.reap(t + 5_000, 2).await.unwrap();
            // The three deadlines are the same, so the order follows the random ids.
            let sorted = |mut ids: Vec<&JobId>| {
                ids.sort_by(|a, b| a.0.cmp(&b.0));
                ids.into_iter().cloned().collect::<Vec<_>>()
            };
            assert_eq!(sorted(r.requeued.iter().collect()), sorted(requeued));
            let failed = r.abandoned.iter().map(|(id, _)| id).collect();
            assert_eq!(sorted(failed), sorted(abandoned));
        }
        let rec = f.sq.record(&ids[0]).await.unwrap();
        assert_eq!((rec.status, rec.attempts), (Some(JobStatus::Failed), 1));
        assert_eq!(rec.exc_info.as_deref(), Some(ABANDONED_EXC_INFO));
        f.done().await;
    }

    /// A stopped job is in the failed registry with its reason, and its worker learns it from the next heartbeat. The
    /// same id enqueued again is another run.
    #[tokio::test]
    async fn stop_running_job() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let again = || req("frappe.x.lama", Some("same"), false);
        let id = f.ctx.enqueue(again()).await.unwrap().unwrap();
        assert!(!f.sq.stop(&id, 500).await.unwrap(), "only queued");
        let take = async |token, at| {
            f.sq.dequeue(&[QueueName::Default], at, 1_000, token, "w1")
                .await
                .unwrap()
                .unwrap()
        };
        let beat = async |token, at| {
            f.sq.heartbeat(&id, QueueName::Default, token, at, 1_000)
                .await
                .unwrap()
        };
        take("A", 1_000).await;
        assert!(f.sq.stop(&id, 1_200).await.unwrap());
        assert!(!f.sq.stop(&id, 1_200).await.unwrap(), "already stopped");
        let started = f.sq.registry_ids(QueueName::Default, JobStatus::Started);
        assert!(started.await.unwrap().is_empty());
        let failed = f.sq.registry_ids(QueueName::Default, JobStatus::Failed);
        assert_eq!(failed.await.unwrap(), std::slice::from_ref(&id.0));
        let view =
            f.sq.fetch(std::slice::from_ref(&id))
                .await
                .unwrap()
                .remove(0);
        assert_eq!(
            (view.status, view.ended_ms),
            (JobStatus::Stopped, Some(1_200))
        );
        assert_eq!(view.exc_info.as_deref(), Some(STOPPED_EXC_INFO));
        assert_eq!(beat("A", 1_300).await, Lease::Stopped);
        let ack =
            f.sq.finish(&id, QueueName::Default, "A", &Outcome::Finished, 1_300);
        assert!(!ack.await.unwrap());

        f.ctx.enqueue(again()).await.unwrap().unwrap();
        take("B", 2_000).await;
        assert_eq!(beat("A", 2_100).await, Lease::Stopped);
        assert_eq!(beat("B", 2_100).await, Lease::Held);
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Started));
        f.done().await;
    }

    /// Expired lease -> queued again at the front -> attempt limit -> `failed` AbandonedJobError (DEV-47); a stale
    /// token is rejected by `finish`/`heartbeat`; a heartbeat extends the lease.
    #[tokio::test]
    async fn lease_reap_and_stale_token() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let id = f
            .ctx
            .enqueue(req("frappe.x.lama", None, false))
            .await
            .unwrap()
            .unwrap();
        let other = f
            .ctx
            .enqueue(req("frappe.x.lain", None, false))
            .await
            .unwrap()
            .unwrap();
        let t0 = 10_000u64;
        let d =
            f.sq.dequeue(&[QueueName::Default], t0, 1_000, "A", "w1")
                .await
                .unwrap()
                .unwrap();
        assert_eq!((d.env.id.clone(), d.attempts), (id.clone(), 1));
        // A heartbeat before the deadline extends it.
        assert_eq!(
            f.sq.heartbeat(&id, d.queue, "A", t0 + 900, 1_000)
                .await
                .unwrap(),
            Lease::Held
        );
        assert_eq!(f.sq.reap(t0 + 1_500, 2).await.unwrap(), Reaped::default());
        // Deadline passed: queued again in front of the other jobs.
        let r = f.sq.reap(t0 + 2_000, 2).await.unwrap();
        assert_eq!(r.requeued, std::slice::from_ref(&id));
        assert!(r.abandoned.is_empty());
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));
        assert_eq!(
            f.sq.ids(QueueName::Default).await.unwrap(),
            [id.0.clone(), other.0.clone()]
        );
        // An old worker that wakes up late: its stale token is rejected.
        assert_eq!(
            f.sq.heartbeat(&id, d.queue, "A", t0 + 2_100, 1_000)
                .await
                .unwrap(),
            Lease::Lost
        );
        assert!(
            !f.sq
                .finish(&id, d.queue, "A", &Outcome::Finished, t0 + 2_100)
                .await
                .unwrap()
        );
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));
        // The second attempt is abandoned too: limit 2 -> failed + the envelope for the Error Log.
        let d2 =
            f.sq.dequeue(&[QueueName::Default], t0 + 3_000, 1_000, "B", "w2")
                .await
                .unwrap()
                .unwrap();
        assert_eq!((d2.env.id.clone(), d2.attempts), (id.clone(), 2));
        let r = f.sq.reap(t0 + 5_000, 2).await.unwrap();
        assert!(r.requeued.is_empty());
        assert_eq!(r.abandoned.len(), 1);
        assert_eq!(r.abandoned[0].0, id);
        assert_eq!(
            r.abandoned[0].1.as_ref().map(|e| e.method.as_str()),
            Some("frappe.x.lama")
        );
        let rec = f.sq.record(&id).await.unwrap();
        assert_eq!(rec.status, Some(JobStatus::Failed));
        assert_eq!(rec.exc_info.as_deref(), Some(ABANDONED_EXC_INFO));
        assert_eq!(rec.lease_token, None);
        assert!(
            !f.sq
                .finish(&id, d2.queue, "B", &Outcome::Finished, t0 + 5_100)
                .await
                .unwrap()
        );
        // A job that is no longer `started` is only dropped from the started registry.
        let d3 =
            f.sq.dequeue(&[QueueName::Default], t0, 1_000, "C", "w3")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(d3.env.id, other);
        assert!(
            f.sq.finish(&other, d3.queue, "C", &Outcome::Finished, t0 + 10)
                .await
                .unwrap()
        );
        assert_eq!(f.sq.reap(t0 + 99_000, 2).await.unwrap(), Reaped::default());
        assert_eq!(f.sq.pending().await.unwrap(), 0);
        f.done().await;
    }

    /// The registry TTLs come from the site config at push time (`rq_results_ttl`, `rq_job_failure_ttl`; review G1 C8);
    /// `rq_results_ttl` 0 deletes the job at once; `truncate_failed_registry` drops the newest failed jobs above
    /// `rq_failed_jobs_limit - 1`.
    #[tokio::test]
    async fn registry_ttl_and_truncate() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(
            &url,
            serde_json::json!({"rq_results_ttl": 120, "rq_job_failure_ttl": 3600, "rq_failed_jobs_limit": 2}),
            1,
        );
        let ok = f
            .ctx
            .enqueue(req("frappe.x.ok", None, false))
            .await
            .unwrap()
            .unwrap();
        work(&f.sq, Outcome::Finished).await;
        let mut c = redis::cmd("TTL");
        c.arg(format!("{}job:{ok}", f.sq.prefix));
        let ttl: i64 = f.sq.redis.query(&c).await.unwrap();
        assert!((100..=120).contains(&ttl), "ttl {ttl}");
        let mut failed = Vec::new();
        for i in 0..3 {
            let mut r = req("frappe.x.failed", None, false);
            r.job_id = Some(format!("gagal-{i}"));
            let id = f.ctx.enqueue(r).await.unwrap().unwrap();
            let d =
                f.sq.dequeue(&QueueName::ALL, 1_000, 60_000, "t", "uji")
                    .await
                    .unwrap()
                    .unwrap();
            f.sq.finish(
                &d.env.id,
                d.queue,
                "t",
                &Outcome::Failed("x".into()),
                1_000 + i,
            )
            .await
            .unwrap();
            failed.push(id);
        }
        let mut c = redis::cmd("TTL");
        c.arg(format!("{}job:{}", f.sq.prefix, failed[0]));
        let ttl: i64 = f.sq.redis.query(&c).await.unwrap();
        assert!((3500..=3600).contains(&ttl), "ttl {ttl}");
        let limit = failed_jobs_limit(&f.ctx.site);
        assert_eq!(limit, 2);
        assert_eq!(f.sq.truncate_failed(limit, 1_000).await.unwrap(), 2);
        assert_eq!(
            f.sq.status(&failed[0]).await.unwrap(),
            Some(JobStatus::Failed)
        );
        assert_eq!(f.sq.status(&failed[1]).await.unwrap(), None);
        assert_eq!(f.sq.status(&failed[2]).await.unwrap(), None);

        let mut g = fixture(&url, serde_json::json!({"rq_results_ttl": 0}), 1);
        let id = g
            .ctx
            .enqueue(req("frappe.x.ok", None, false))
            .await
            .unwrap()
            .unwrap();
        work(&g.sq, Outcome::Finished).await;
        // `conf.rq_results_ttl or RQ_RESULTS_TTL`: zero falls back to the default 600 (as upstream), it does not delete
        // at once.
        assert_eq!(g.sq.status(&id).await.unwrap(), Some(JobStatus::Finished));
        f.done().await;
        g.done().await;
    }

    /// `truncate_failed_registry` calls `fail_registry.get_job_ids()` with `cleanup=True` (RQ 2.6.1
    /// `FailedJobRegistry.cleanup`: `zremrangebyscore(key, 0, now)`): failed entries that have expired are dropped from
    /// the registry first and do not use up the `rq_failed_jobs_limit` allowance, so failed jobs that are still alive
    /// are not deleted with them. Before the fix three expired entries were counted too and the newest failed job was
    /// deleted.
    #[tokio::test]
    async fn truncate_cleans_expired_entries() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(
            &url,
            serde_json::json!({"rq_job_failure_ttl": 1, "rq_failed_jobs_limit": 2}),
            1,
        );
        let mut ids = Vec::new();
        for (i, at) in [1_000u64, 1_001, 1_002, 1_003].into_iter().enumerate() {
            let mut r = req("frappe.x.failed", None, false);
            r.job_id = Some(format!("lama-{i}"));
            let id = f.ctx.enqueue(r).await.unwrap().unwrap();
            if i == 3 {
                // The last failed job is still alive for one hour (another TTL from the site config at push time).
                let mut c = redis::cmd("HSET");
                c.arg(format!("{}job:{id}", f.sq.prefix))
                    .arg("failure_ttl")
                    .arg(3600);
                f.sq.redis.query::<i64>(&c).await.unwrap();
            }
            ids.push(id);
            let d =
                f.sq.dequeue(&QueueName::ALL, at, 60_000, "t", "uji")
                    .await
                    .unwrap()
                    .unwrap();
            assert!(
                f.sq.finish(&d.env.id, d.queue, "t", &Outcome::Failed("x".into()), at)
                    .await
                    .unwrap()
            );
        }
        // Score = ended_at + TTL: the first three (2_000..2_002) have expired at 5_000, the last one has not.
        let reg = format!("{}failed:{}", f.sq.prefix, QueueName::Default);
        let mut c = redis::cmd("ZCARD");
        c.arg(&reg);
        assert_eq!(f.sq.redis.query::<u64>(&c).await.unwrap(), 4);
        assert_eq!(f.sq.truncate_failed(2, 5_000).await.unwrap(), 0);
        assert_eq!(f.sq.redis.query::<u64>(&c).await.unwrap(), 1);
        assert_eq!(f.sq.status(&ids[3]).await.unwrap(), Some(JobStatus::Failed));
        f.done().await;
    }

    /// V1: the same `job_id` without `deduplicate` overwrites the hash and is pushed again (RQ `push_job_id`), so that
    /// the worker runs it twice; an id whose hash was already deleted is skipped silently (`NoSuchJobError`).
    #[tokio::test]
    async fn duplicate_job_id_and_missing_hash() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let mut a = req("frappe.x.v1", Some("sama"), false);
        a.kwargs.insert("n".into(), Json::from(1));
        let mut b = a.clone();
        b.kwargs.insert("n".into(), Json::from(2));
        let id = f.ctx.enqueue(a).await.unwrap().unwrap();
        f.ctx.enqueue(b).await.unwrap();
        assert_eq!(f.sq.len(QueueName::Default).await.unwrap(), 2);
        let first =
            f.sq.dequeue(&QueueName::ALL, 1, 60_000, "x", "uji")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(first.env.kwargs["n"], 2, "hash overwritten: last kwargs");
        f.sq.finish(&id, first.queue, "x", &Outcome::Finished, 2)
            .await
            .unwrap();
        let second =
            f.sq.dequeue(&QueueName::ALL, 3, 60_000, "y", "uji")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(second.env.id, id);
        f.sq.finish(&id, second.queue, "y", &Outcome::Finished, 4)
            .await
            .unwrap();
        // The hash is deleted (delete) after the id was pushed: dequeue skips it.
        let gone = f
            .ctx
            .enqueue(req("frappe.x.v1", Some("hilang"), false))
            .await
            .unwrap()
            .unwrap();
        let mut c = redis::cmd("DEL");
        c.arg(format!("{}job:{gone}", f.sq.prefix));
        f.sq.redis.query::<i64>(&c).await.unwrap();
        assert_eq!(
            f.sq.dequeue(&QueueName::ALL, 5, 60_000, "z", "uji")
                .await
                .unwrap(),
            None
        );
        assert_eq!(f.sq.len(QueueName::Default).await.unwrap(), 0);
        f.done().await;
    }

    /// The queue Redis is unreachable: the enqueue fails with the type `redis.exceptions.ConnectionError` (not
    /// fail-open).
    #[tokio::test]
    async fn redis_down_is_error_not_fail_open() {
        let mut f = fixture("redis://127.0.0.1:1", Json::Null, 1);
        let e = f
            .ctx
            .enqueue(req("frappe.x.y", None, false))
            .await
            .unwrap_err();
        assert!(
            e.message.contains("redis.exceptions.ConnectionError"),
            "{}",
            e.message
        );
        let mut r = req("frappe.x.y", Some("d"), true);
        r.enqueue_after_commit = true;
        assert!(f.ctx.enqueue(r).await.is_err());
        assert_eq!(f.ctx.db.after_commit_queue().pending_len(), 0);
    }

    /// A private `redis-server` (a unix socket in a temporary directory, additional arguments `extra`); `None` if there
    /// is no `redis-server` (`KARAT_TEST_REDIS_SERVER` replaces the binary). Stopped, and its directory deleted, on
    /// drop.
    struct PrivateRedis {
        child: std::process::Child,
        dir: std::path::PathBuf,
    }

    impl PrivateRedis {
        fn start(tag: &str, extra: &[&str]) -> Option<Self> {
            let dir =
                std::env::temp_dir().join(format!("karat-redis-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).ok()?;
            let sock = dir.join("r.sock");
            let bin =
                std::env::var("KARAT_TEST_REDIS_SERVER").unwrap_or_else(|_| "redis-server".into());
            let child = std::process::Command::new(bin)
                .args(["--port", "0", "--unixsocket"])
                .arg(&sock)
                .args([
                    "--unixsocketperm",
                    "700",
                    "--save",
                    "",
                    "--appendonly",
                    "no",
                ])
                .args(extra)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .ok()?;
            let me = Self { child, dir };
            for _ in 0..250 {
                if sock.exists() {
                    return Some(me);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            None
        }

        fn url(&self) -> String {
            format!("redis+unix://{}", self.dir.join("r.sock").display())
        }
    }

    impl Drop for PrivateRedis {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// G2A-4 (K-M5-34, M5-D9 e "an enqueue while Redis is OOM = error"): a full queue Redis (`maxmemory` 1,
    /// `noeviction`) rejects a direct enqueue and an after-commit push without any effect, because the first write of
    /// `enqueue.lua` is now HSET (denyoom; RQ writes HSET/RPUSH, which OOM rejects). Before the fix the first write was
    /// PERSIST (not denyoom), which let the script pass: the enqueue succeeded and the queue grew (review G2, side
    /// finding of verifier A).
    #[tokio::test]
    async fn enqueue_redis_oom_error() {
        let Some(redis) = PrivateRedis::start(
            "g2a4",
            &["--maxmemory", "1", "--maxmemory-policy", "noeviction"],
        ) else {
            eprintln!("redis-server is not available, OOM test skipped");
            return;
        };
        let mut f = fixture(&redis.url(), Json::Null, 1);
        let e = f
            .ctx
            .enqueue(req("frappe.x.oom", None, false))
            .await
            .unwrap_err();
        assert!(e.message.contains("OOM"), "{}", e.message);
        let env = JobEnvelope {
            id: JobId("jobs.localhost||oom".into()),
            site: "jobs.localhost".into(),
            method: "frappe.x.oom".into(),
            queue: QueueName::Default,
            timeout: 300,
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs: Map::new(),
        };
        let pushed = f.sq.push(&env, 1_000, 600, 600).await.unwrap_err();
        assert!(pushed.to_string().contains("OOM"), "{pushed}");
        assert_eq!(f.sq.len(QueueName::Default).await.unwrap(), 0);
        let dbsize: u64 = f.sq.redis.query(&redis::cmd("DBSIZE")).await.unwrap();
        assert_eq!(dbsize, 0, "no effect");
    }

    /// The worker registry: a heartbeat is visible within the window, gone after `worker_gone`.
    #[tokio::test]
    async fn worker_registry() {
        let Some(url) = redis_url() else { return };
        let f = fixture(&url, Json::Null, 1);
        assert!(!f.sq.worker_seen_since(0).await.unwrap());
        f.sq.worker_heartbeat("w1", 50_000, &[("pid", "1".into())], 60)
            .await
            .unwrap();
        assert!(f.sq.worker_seen_since(40_000).await.unwrap());
        assert!(!f.sq.worker_seen_since(60_000).await.unwrap());
        f.sq.worker_heartbeat("w2", 55_000, &[], 60).await.unwrap();
        assert_eq!(f.sq.workers_seen_since(40_000).await.unwrap(), 2);
        assert_eq!(f.sq.workers_seen_since(52_000).await.unwrap(), 1);
        // `w2` has no hash `worker:<name>`, so it does not count as alive.
        let alive = f.sq.workers(56_000).await.unwrap();
        assert_eq!(alive.iter().map(|w| &w.name).collect::<Vec<_>>(), ["w1"]);
        f.sq.worker_gone("w2").await.unwrap();
        f.sq.worker_gone("w1").await.unwrap();
        assert!(!f.sq.worker_seen_since(0).await.unwrap());
        drop(f.queue);
        cleanup(&f.sq).await;
    }
}
