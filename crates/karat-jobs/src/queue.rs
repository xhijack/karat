//! Antrean Redis (`KARAT_JOBS_BACKEND=redis`, M5-D9 b dan e; tahap S10): padanan antrean RQ yang dipakai
//! `frappe.enqueue` (`utils/background_jobs.py:enqueue`, `get_queue`, `get_job`, `get_job_status`) beserta registri
//! started/finished/failed RQ 2.6.1 (`rq/queue.py`, `rq/registry.py`), di atas skrip Lua mentah (`EVALSHA`, cadangan
//! `SCRIPT LOAD` saat `NOSCRIPT`; crate `redis` workspace tanpa fitur `script`, jobs.md 7.1).
//!
//! Model kunci (jobs.md 7.2), semuanya berprefiks DB site `<db>|karat:jobs:` (M2-D1) di Redis `redis_queue` site
//! (dev/CI = Redis Karat 6320), sehingga `flush_karat_redis <db>` membersihkannya dan agen paralel terisolasi; kunci
//! antrean termasuk pola persisten Karat (`karat_core::cache::KARAT_RESERVED_KEYS`), jadi `clear_cache` tidak
//! menghapusnya (M5-D9 e):
//!
//! | Kunci | Tipe | Isi |
//! | --- | --- | --- |
//! | `q:<antrean>` | LIST | id job antre (RPUSH; `at_front` LPUSH; worker LPOP lewat `dequeue.lua`) |
//! | `job:<id>` | HASH | `envelope` (JSON [`JobEnvelope`]), `status`, `queue`, `created_at`, `enqueued_at`, `started_at`, `ended_at` (ms epoch), `attempts`, `worker`, `lease_token`, `exc_info`, `result_ttl`, `failure_ttl` |
//! | `started:<antrean>` | ZSET | id -> tenggat lease (ms epoch; visibility timeout, DEV-47) |
//! | `finished:<antrean>`, `failed:<antrean>` | ZSET | id -> kedaluwarsa (ms epoch) |
//! | `workers` + `worker:<nama>` | ZSET + HASH ber-TTL | registri worker (heartbeat; WARN `karat serve` M5-D9 g) |
//!
//! Klien ketat, bukan fail-open (beda dengan cache, DEV-24): Redis antrean yang tidak terjangkau menaikkan galat
//! `redis.exceptions.ConnectionError` (`get_queue`/`enqueue_call` upstream), jadi request yang meng-enqueue gagal 500.
//! `result_ttl`/`failure_ttl` (`conf.rq_results_ttl`/`conf.rq_job_failure_ttl`, `enqueue_call(failure_ttl=...,
//! result_ttl=...)`) dibaca dari config site saat push dan disimpan di hash job (bukan di envelope; review G1 C8).

use karat_core::clock::Clock;
use karat_core::jobs::{
    EnqueueRequest, JobEnvelope, JobId, JobQueue, JobStatus, QueueName, RQ_FAILED_JOBS_LIMIT,
    RQ_JOB_FAILURE_TTL, RQ_RESULTS_TTL, run_enqueue,
};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_http::registry::{JobSpec, Registry};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Bawaan `redis_queue` upstream (`config.py:_apply_common_env_overrides`; sama dengan
/// `karat_core::config` dan penerbit realtime) bila config site tidak menyebutnya.
pub const DEFAULT_REDIS_QUEUE: &str = "redis://127.0.0.1:11311";
/// Batas waktu membuka koneksi ke Redis antrean (tambahan Karat; galat, bukan fail-open).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Batas waktu satu balasan Redis antrean.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Galat antrean Redis.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobsError {
    /// Redis tidak terjangkau, koneksi putus, batas waktu, atau URL tidak sah (`redis.exceptions.ConnectionError`).
    #[error("redis.exceptions.ConnectionError: {0}")]
    Connection(String),
    /// Balasan Redis/Lua di luar bentuk yang diharapkan, atau galat server lain.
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

/// Skrip Lua mentah (`crates/karat-jobs/src/lua/*.lua`).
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

/// Klien Redis antrean satu URL: satu `ConnectionManager` (dibuat malas di dalam runtime tokio) dan sha skrip yang
/// sudah dimuat.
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

/// URL tanpa kredensial untuk log dan pesan galat.
fn redact(url: &str) -> String {
    match (url.find("://"), url.rfind('@')) {
        (Some(scheme), Some(at)) if at > scheme + 3 => {
            format!("{}***{}", &url[..scheme + 3], &url[at..])
        }
        _ => url.to_owned(),
    }
}

impl JobsRedis {
    /// Wajib dipanggil di dalam runtime tokio (`ConnectionManager` memasang task latar).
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
            .map_err(|e| JobsError::Connection(format!("redis_queue {} tidak sah: {e}", self.url)))
    }

    /// Satu perintah Redis.
    pub async fn query<T: redis::FromRedisValue>(&self, cmd: &redis::Cmd) -> Result<T, JobsError> {
        let mut c = self.conn()?;
        cmd.query_async(&mut c).await.map_err(|e| {
            let err = redis_error(&e);
            tracing::debug!(url = %self.url, error = %err, "perintah Redis antrean gagal");
            err
        })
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

    /// `EVALSHA <sha> 0 ARGV...`; sha dimuat lewat `SCRIPT LOAD` saat pertama dan dimuat ulang sekali bila Redis
    /// menjawab `NOSCRIPT` (Redis restart, `SCRIPT FLUSH`). Skrip membangun kunci dari prefix di ARGV (Redis tunggal,
    /// bukan cluster).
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
                            JobsError::Response(format!("skrip {}: {m}", script.name))
                        }
                        other => other,
                    });
                }
            }
        }
        Err(JobsError::Response(format!(
            "skrip {}: NOSCRIPT berulang",
            script.name
        )))
    }
}

/// Klien per URL `redis_queue` per proses (dibuat saat pertama dipakai, di dalam runtime tokio).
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

/// `redis_queue` config site (bawaan upstream bila tidak ada).
pub fn redis_queue_url(site: &Site) -> &str {
    site.config
        .str("redis_queue")
        .filter(|u| !u.is_empty())
        .unwrap_or(DEFAULT_REDIS_QUEUE)
}

/// Prefix kunci antrean DB `db` (`<db>|karat:jobs:`).
pub fn prefix(db: &str) -> String {
    format!("{db}|karat:jobs:")
}

/// Semua nama antrean (ARGV skrip yang menyapu registri).
fn queue_names() -> impl Iterator<Item = String> {
    QueueName::ALL.iter().map(|q| q.as_str().to_owned())
}

/// Milidetik epoch dari jam Karat (D-2: satu sumber waktu).
pub fn now_ms(clock: &dyn Clock) -> u64 {
    let ms = clock.now_utc().unix_timestamp_nanos() / 1_000_000;
    u64::try_from(ms).unwrap_or(0)
}

/// `cint(conf.<key>) or bawaan` untuk TTL registri (`enqueue`: `frappe.conf.rq_job_failure_ttl or
/// RQ_JOB_FAILURE_TTL`, `frappe.conf.rq_results_ttl or RQ_RESULTS_TTL`).
fn conf_ttl(site: &Site, key: &str, default: u64) -> i64 {
    match site.config.int(key) {
        Some(n) if n != 0 => n,
        _ => i64::try_from(default).unwrap_or(i64::MAX),
    }
}

/// Job yang diambil worker ([`SiteQueue::dequeue`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Dequeued {
    pub env: JobEnvelope,
    pub queue: QueueName,
    /// Percobaan ke berapa (1 = pertama; naik setiap diambil ulang sesudah lease kedaluwarsa).
    pub attempts: u64,
}

/// Hasil [`SiteQueue::reap`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reaped {
    /// Job yang diantre ulang (lease kedaluwarsa, percobaan < batas).
    pub requeued: Vec<JobId>,
    /// Job yang menjadi `failed` "AbandonedJobError" (DEV-47): id dan envelope (untuk Error Log).
    pub abandoned: Vec<(JobId, Option<JobEnvelope>)>,
}

/// Isi hash job (untuk uji, `karat worker`, dan DocType RQ Job M7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobRecord {
    pub status: Option<JobStatus>,
    pub queue: Option<QueueName>,
    pub envelope: Option<JobEnvelope>,
    pub attempts: u64,
    pub exc_info: Option<String>,
    pub lease_token: Option<String>,
}

/// `exc_info` job yang ditinggalkan (DEV-47; padanan teks RQ "Moved to FailedJobRegistry, due to
/// AbandonedJobError").
pub const ABANDONED_EXC_INFO: &str = "Moved to FailedJobRegistry, due to AbandonedJobError";

/// Antrean satu DB site: klien Redis antrean dan prefix kuncinya. Semua operasi atomik lewat skrip Lua.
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
    JobsError::Response(format!("balasan {what} tak terduga: {v:?}"))
}

fn parse_env(raw: &str) -> Result<JobEnvelope, JobsError> {
    serde_json::from_str(raw).map_err(|e| JobsError::Response(format!("envelope job rusak: {e}")))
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

    /// Dorong `env` (`enqueue.lua`): hash ditimpa, status `queued`, id ke antrean. Mengembalikan panjang antrean.
    pub async fn push(
        &self,
        env: &JobEnvelope,
        now_ms: u64,
        result_ttl: i64,
        failure_ttl: i64,
    ) -> Result<u64, JobsError> {
        let raw = serde_json::to_string(env)
            .map_err(|e| JobsError::Response(format!("envelope job tidak terserialisasi: {e}")))?;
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

    /// Status job (`get_job_status`): `None` bila hash tidak ada (`NoSuchJobError`, juga sesudah `result_ttl`).
    pub async fn status(&self, id: &JobId) -> Result<Option<JobStatus>, JobsError> {
        let mut c = redis::cmd("HGET");
        c.arg(self.key(&format!("job:{id}"))).arg("status");
        let s: Option<String> = self.redis.query(&c).await?;
        Ok(s.as_deref().and_then(JobStatus::parse))
    }

    /// Seluruh isi hash job.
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

    /// `q.count` (`LLEN q:<antrean>`, termasuk id ganda seperti RQ).
    pub async fn len(&self, queue: QueueName) -> Result<u64, JobsError> {
        let mut c = redis::cmd("LLEN");
        c.arg(self.key(&format!("q:{queue}")));
        self.redis.query(&c).await
    }

    /// Isi antrean `queue` dari depan (uji `at_front`).
    pub async fn ids(&self, queue: QueueName) -> Result<Vec<String>, JobsError> {
        let mut c = redis::cmd("LRANGE");
        c.arg(self.key(&format!("q:{queue}"))).arg(0).arg(-1);
        self.redis.query(&c).await
    }

    /// Id job di registri started `queue` (`ZRANGE started:<antrean>`, urut tenggat lease): padanan
    /// `StartedJobRegistry.get_job_ids()` RQ dan job yang sedang dijalankan worker antrean itu
    /// (`utils/background_jobs.py:get_running_jobs_in_queue`, dipakai `get_jobs`). Kunci ini di bawah `karat:jobs:*`
    /// (pola persisten), jadi tidak terhapus `clear_cache` (G4C-1, K-M5-76 b). Id basi (lease habis, belum diambil
    /// `reap`) ikut; pemanggil memeriksa status hash job.
    pub async fn started_ids(&self, queue: QueueName) -> Result<Vec<String>, JobsError> {
        let mut c = redis::cmd("ZRANGE");
        c.arg(self.key(&format!("started:{queue}"))).arg(0).arg(-1);
        self.redis.query(&c).await
    }

    /// Job antre ditambah job yang sedang berjalan (semua antrean): padanan probe `karat_jobs_idle` harness.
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

    /// Ambil job berikutnya dari `queues` (urutan = prioritas) dan pegang lease `lease_ms` dengan `token`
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

    /// Perpanjang lease (`heartbeat.lua`); `false` bila token sudah bukan milik pemanggil.
    pub async fn heartbeat(
        &self,
        id: &JobId,
        queue: QueueName,
        token: &str,
        now_ms: u64,
        lease_ms: u64,
    ) -> Result<bool, JobsError> {
        let args = [
            self.prefix.clone(),
            id.0.clone(),
            queue.as_str().to_owned(),
            token.to_owned(),
            now_ms.to_string(),
            lease_ms.to_string(),
        ];
        let v = self.redis.eval(&HEARTBEAT, &args).await?;
        Ok(as_int(&v) == Some(1))
    }

    /// Akhiri job bertoken (`finish.lua`): `ok` -> `finished` (TTL `result_ttl`), selain itu `failed` (TTL
    /// `failure_ttl`, `exc_info`). `false` bila token basi (tidak ada yang diubah).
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

    /// `truncate_failed_registry` (`truncate.lua`) dengan `limit` = `conf.rq_failed_jobs_limit or 1000`; entri
    /// registri gagal yang kedaluwarsa per `now_ms` dibersihkan lebih dulu (`get_job_ids(cleanup=True)` RQ).
    pub async fn truncate_failed(&self, limit: u64, now_ms: u64) -> Result<u64, JobsError> {
        let from = limit.saturating_sub(1);
        let mut args = vec![self.prefix.clone(), from.to_string(), now_ms.to_string()];
        args.extend(queue_names());
        let v = self.redis.eval(&TRUNCATE, &args).await?;
        as_int(&v)
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| bad_reply("truncate", &v))
    }

    /// Job dengan lease kedaluwarsa (`reap.lua`, DEV-47): antre ulang sampai `max_attempts`, lalu `failed`.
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

    /// Catat heartbeat worker `name` (ZSET `workers` skor ms epoch, HASH `worker:<name>` ber-TTL `ttl_secs`).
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
        // Anggota yang tidak berdenyut 1 jam dibuang (registri worker RQ dibersihkan saat worker berhenti/TTL).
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

    /// Worker `name` berhenti: keluarkan dari registri.
    pub async fn worker_gone(&self, name: &str) -> Result<(), JobsError> {
        let mut c = redis::cmd("ZREM");
        c.arg(self.key("workers")).arg(name);
        self.redis.query::<i64>(&c).await?;
        let mut c = redis::cmd("DEL");
        c.arg(self.key(&format!("worker:{name}")));
        self.redis.query::<i64>(&c).await.map(|_| ())
    }

    /// Ada worker yang berdenyut sejak `since_ms`.
    pub async fn worker_seen_since(&self, since_ms: u64) -> Result<bool, JobsError> {
        let mut c = redis::cmd("ZCOUNT");
        c.arg(self.key("workers")).arg(since_ms).arg("+inf");
        let n: u64 = self.redis.query(&c).await?;
        Ok(n > 0)
    }
}

/// Hasil eksekusi job untuk [`SiteQueue::finish`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    /// `exc_info` (teks galat gaya Karat, DEV-37).
    Failed(String),
}

/// Antrean Redis (lihat dokumen modul). Satu instans per proses, dipasang komposisi lewat `Registry::job_queue`
/// ([`crate::install`]).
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
    /// Antrean dengan salinan job terdaftar di `reg` (untuk `now=True`/`call_now`) dan `site_count` (`_site_count`,
    /// batas `_check_queue_size`).
    pub fn from_registry(reg: &Registry, site_count: usize) -> Self {
        Self::with_clock(reg, site_count, Arc::new(karat_core::clock::SystemClock))
    }

    /// [`RedisJobQueue::from_registry`] dengan jam tertentu (uji).
    pub fn with_clock(reg: &Registry, site_count: usize, clock: Arc<dyn Clock>) -> Self {
        Self {
            specs: reg.jobs().map(|s| (s.method.clone(), s.clone())).collect(),
            site_count,
            clients: Arc::new(RedisClients::default()),
            clock,
        }
    }

    /// Antrean DB `site` di Redis `redis_queue`-nya.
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
        tracing::debug!(job_id = %env.id, method = %env.method, queue = %env.queue, "job didorong ke antrean Redis");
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

/// `frappe.get_attr(method)` untuk method yang tidak didaftarkan lewat `Registry::job`.
pub fn unknown_job(method: &str) -> FrappeError {
    FrappeError::new(
        ExcType::ImportError,
        format!("Karat: job {method} tidak terdaftar (Registry::job)"),
    )
}

/// DocType yang izin bacanya membuka tombol `primary_action` `QueueOverloaded`.
const SYSTEM_HEALTH_REPORT: &str = "System Health Report";
/// Judul pesan `_check_queue_size` (`title=_("Queue Overloaded")`).
const QUEUE_OVERLOADED_TITLE: &str = "Queue Overloaded";

/// `primary_action` `utils/background_jobs.py:_check_queue_size` (803-807): tombol "Monitor System Health" yang
/// membuka form System Health Report.
pub fn monitor_system_health_action() -> Json {
    serde_json::json!({
        "label": "Monitor System Health",
        "client_action": "frappe.set_route",
        "args": ["Form", SYSTEM_HEALTH_REPORT],
    })
}

/// `frappe.has_permission("System Health Report")` (ptype `read`, tanpa dokumen, tanpa throw) untuk user `ctx`,
/// lewat `PermBridge::check_doctype_permission` (`karat-perm`). Efek samping jembatan pada `message_log`,
/// `flags.disable_traceback`, dan `flags.error_message` dibuang, karena `has_permission(throw=False)` upstream tidak
/// menulis apa pun (`print_logs=False`). Jembatan memakai `ignore_share_permissions=True`; DocShare atas Single System
/// Health Report tidak dibuat Desk, jadi hasilnya sama. Tanpa jembatan (uji tanpa `karat-perm`): `false`.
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

/// `frappe.enqueue` antrean Redis: [`run_enqueue`] (langkah 1-13), lalu `primary_action` pesan `QueueOverloaded`
/// (`_check_queue_size`: `primary_action=primary_action if frappe.has_permission("System Health Report") else None`;
/// review G1 bagian 4.4 S10, K-M5-22). `run_enqueue` (karat-core) tidak punya jalur ke `karat-perm`, jadi tombolnya
/// dipasang di sini pada pesan yang baru didorong `throw`; `mute_messages` = tanpa pesan, tidak ada yang dipasang.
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

    /// `enqueue_call` tanpa cek ulang (langsung dari `run_enqueue`, atau `enqueue_after_commit` sesudah commit):
    /// `job_id` sama menimpa hash dan didorong lagi (V1, RQ `push_job_id`).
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

    /// `q.count` antrean site ini (upstream: antrean RQ dibagi semua site bench; batas `_check_queue_size` sudah
    /// ditambah 50 per site, jadi hitungan per site paling banyak sama ketatnya; jobs.md 6.2 butir 15).
    fn queue_len<'a>(&'a self, ctx: &'a Ctx, queue: QueueName) -> BoxFuture<'a, FrappeResult<u64>> {
        Box::pin(async move { Ok(self.site_queue(&ctx.site).len(queue).await?) })
    }

    fn site_count(&self) -> usize {
        self.site_count
    }

    /// `frappe.call(method, **kwargs)` di transaksi pemanggil (`now=True`).
    fn call_now<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        method: &'a str,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match self.specs.get(method).cloned() {
                Some(spec) => (spec.handler)(ctx, kwargs).await,
                None => Err(unknown_job(method)),
            }
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! Uji antrean Redis terhadap Redis Karat nyata (`KARAT_TEST_REDIS`, diekspor `scripts/ci.sh` tahap rust; tanpa
    //! itu dilewati dengan pesan). Setiap uji memakai DB acak `karat_test_jobs_<pid>_<n>` (prefix kunci sendiri,
    //! aturan A9) dan menghapus kuncinya sesudahnya; Redis tidak pernah di-FLUSHALL.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::after_commit::AfterCommit;
    use karat_core::{RequestHead, SiteConfig};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Aturan A9 (K-M5-9) di jalur gagal (usulan G3-fix-b, review G3 bagian 4.5): saat di-drop, juga ketika uji panik
    /// sebelum pembersihan biasanya, penjaga menghapus semua kunci `<prefix>|*` di Redis `url` (pola penjaga `Work`
    /// di `karat-cli/tests/backup_restore.rs`). Klien Redis baru di thread dan runtime sendiri: klien uji terikat ke
    /// runtime uji, dan runtime `current_thread` itu tertahan sampai drop ini selesai.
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
                eprintln!("A9: kunci Redis {}|* tidak terhapus: {done:?}", self.prefix);
            }
        }
    }

    /// Uji negatif A9 (usulan G3-fix-b): uji yang panik sesudah menulis kunci berprefiks acak tidak meninggalkan
    /// kuncinya di Redis Karat bersama bila memegang [`A9Keys`]; tanpa penjaga kuncinya tertinggal (bukti uji ini
    /// menangkap jalur gagal). Panik terjadi di dalam runtime `current_thread`, sama dengan `#[tokio::test]`.
    #[test]
    fn a9_penjaga_membuang_kunci_saat_uji_panik() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS tidak diset, uji A9 dilewati");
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
                        panic!("panik sengaja sebelum pembersihan biasa (uji A9)");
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
            assert!(died.is_err(), "uji tiruan harus panik");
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
            eprintln!("KARAT_TEST_REDIS tidak diset, uji antrean Redis dilewati");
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

    /// Hapus semua kunci `<db>|karat:jobs:*` uji ini (SCAN + DEL, tanpa FLUSHALL).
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
        // A9 di jalur gagal (G3-fix-b): kunci `<db>|*` dibuang saat `Ctx` di-drop, juga bila uji panik.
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

    /// Jalankan job berikutnya seperti worker: ambil dengan token, lalu akhiri dengan `outcome`.
    async fn work(sq: &SiteQueue, outcome: Outcome) -> JobId {
        let d = sq
            .dequeue(&QueueName::ALL, 1_000, 60_000, "tok", "uji")
            .await
            .unwrap()
            .expect("ada job");
        assert!(
            sq.finish(&d.env.id, d.queue, "tok", &outcome, 2_000)
                .await
                .unwrap()
        );
        d.env.id
    }

    /// `test_auto_job_dedup` (`core/doctype/rq_job/test_rq_job.py`): job antre menahan enqueue ber-`job_id` sama
    /// (`None`); sesudah selesai, dan sesudah gagal, enqueue ber-dedup diterima lagi (job lama dihapus dulu).
    #[tokio::test]
    async fn dedup_seperti_test_auto_job_dedup() {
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
        // Sedang berjalan juga menahan.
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
            "job gagal lama dihapus sebelum enqueue ulang"
        );
        assert_eq!(rec.attempts, 0);
        work(&f.sq, Outcome::Finished).await;
        f.done().await;
    }

    /// `test_enqueue_at_front`: job `at_front` di depan job yang sudah antre.
    #[tokio::test]
    async fn at_front_di_depan() {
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

    /// `test_enqueue_after_commit` dan semantik G1C-1 (K-M5-22): `enqueue_after_commit` belum ada di antrean
    /// sebelum commit (dedup tidak melihatnya), masuk sesudah commit, dibuang saat rollback (dedup sesudah rollback
    /// diterima). Enqueue langsung sudah di Redis sebelum commit dan tetap ada walau transaksi rollback.
    #[tokio::test]
    async fn enqueue_after_commit_commit_dan_rollback() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(&url, Json::Null, 1);
        let m = "frappe.x.after";
        let id = JobId("jobs.localhost||ac1".into());
        let mut r = req(m, Some("ac1"), false);
        r.enqueue_after_commit = true;
        assert_eq!(f.ctx.enqueue(r.clone()).await.unwrap(), None);
        assert_eq!(f.sq.status(&id).await.unwrap(), None);
        // Dedup sebelum commit tidak melihat job after-commit yang belum didorong.
        let pre = f.ctx.enqueue(req(m, Some("ac1"), true)).await.unwrap();
        assert_eq!(pre, Some(id.clone()));
        f.sq.delete(&id).await.unwrap();
        f.ctx.db.commit_and_chain().await.unwrap();
        let ready = f.ctx.db.take_ready();
        assert_eq!(ready.len(), 1);
        for item in ready {
            let AfterCommit::Enqueue(env) = item else {
                panic!("bukan Enqueue")
            };
            karat_http::after_commit_jobs::push_after_commit(&mut f.ctx, env).await;
        }
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));

        let id2 = JobId("jobs.localhost||ac2".into());
        let mut r2 = req(m, Some("ac2"), false);
        r2.enqueue_after_commit = true;
        f.ctx.enqueue(r2).await.unwrap();
        f.ctx.db.rollback_and_chain().await.unwrap();
        assert!(f.ctx.db.take_ready().is_empty(), "dibuang saat rollback");
        f.ctx.db.commit_and_chain().await.unwrap();
        assert!(f.ctx.db.take_ready().is_empty());
        assert_eq!(f.sq.status(&id2).await.unwrap(), None);
        // Dedup sesudah rollback diterima.
        let again = f.ctx.enqueue(req(m, Some("ac2"), true)).await.unwrap();
        assert_eq!(again, Some(id2.clone()));

        // Enqueue langsung: di Redis sebelum commit, tidak dibuang rollback (jobs.md 2.1 langkah 13).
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

    /// `_check_queue_size`: `QueueOverloaded` 503 saat `q.count >= max_queued_jobs + 50 * site`, juga untuk
    /// `enqueue_after_commit`; antrean lain tidak terhitung.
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

    /// Jembatan izin uji: `check_doctype_permission` lolos bila `allow`, selain itu meniru efek samping jembatan
    /// `karat-perm` yang gagal (log izin, `disable_traceback`, `error_message`).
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

    /// `_check_queue_size` `primary_action` "Monitor System Health" hanya bila `frappe.has_permission("System
    /// Health Report")` (review G1 bagian 4.4 S10, K-M5-22); efek samping cek izin yang gagal tidak tersisa; tanpa
    /// jembatan izin tidak ada tombol; pesan lain di `message_log` tidak disentuh.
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

    /// Lease kedaluwarsa -> antre ulang di depan -> batas percobaan -> `failed` AbandonedJobError (DEV-47); token
    /// basi ditolak `finish`/`heartbeat`; heartbeat memperpanjang lease.
    #[tokio::test]
    async fn lease_reap_dan_token_basi() {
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
        // Heartbeat sebelum tenggat memperpanjang.
        assert!(
            f.sq.heartbeat(&id, d.queue, "A", t0 + 900, 1_000)
                .await
                .unwrap()
        );
        assert_eq!(f.sq.reap(t0 + 1_500, 2).await.unwrap(), Reaped::default());
        // Tenggat lewat: antre ulang di depan job lain.
        let r = f.sq.reap(t0 + 2_000, 2).await.unwrap();
        assert_eq!(r.requeued, std::slice::from_ref(&id));
        assert!(r.abandoned.is_empty());
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));
        assert_eq!(
            f.sq.ids(QueueName::Default).await.unwrap(),
            [id.0.clone(), other.0.clone()]
        );
        // Worker lama yang bangun terlambat: token basi ditolak.
        assert!(
            !f.sq
                .heartbeat(&id, d.queue, "A", t0 + 2_100, 1_000)
                .await
                .unwrap()
        );
        assert!(
            !f.sq
                .finish(&id, d.queue, "A", &Outcome::Finished, t0 + 2_100)
                .await
                .unwrap()
        );
        assert_eq!(f.sq.status(&id).await.unwrap(), Some(JobStatus::Queued));
        // Percobaan kedua juga ditinggalkan: batas 2 -> failed + envelope untuk Error Log.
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
        // Job yang sudah tidak `started` hanya dibuang dari registri started.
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

    /// TTL registri dari config site saat push (`rq_results_ttl`, `rq_job_failure_ttl`; review G1 C8);
    /// `rq_results_ttl` 0 menghapus job segera; `truncate_failed_registry` membuang job gagal terbaru di atas
    /// `rq_failed_jobs_limit - 1`.
    #[tokio::test]
    async fn ttl_registri_dan_truncate() {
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
            let mut r = req("frappe.x.gagal", None, false);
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
        // `conf.rq_results_ttl or RQ_RESULTS_TTL`: nol jatuh ke bawaan 600 (seperti upstream), bukan hapus segera.
        assert_eq!(g.sq.status(&id).await.unwrap(), Some(JobStatus::Finished));
        f.done().await;
        g.done().await;
    }

    /// `truncate_failed_registry` memanggil `fail_registry.get_job_ids()` yang `cleanup=True` (RQ 2.6.1
    /// `FailedJobRegistry.cleanup`: `zremrangebyscore(key, 0, now)`): entri gagal yang sudah kedaluwarsa dibuang dari
    /// registri lebih dulu dan tidak memakan jatah `rq_failed_jobs_limit`, jadi job gagal yang masih hidup tidak ikut
    /// dihapus. Sebelum perbaikan tiga entri kedaluwarsa ikut dihitung dan job gagal terbaru terhapus.
    #[tokio::test]
    async fn truncate_membersihkan_entri_kedaluwarsa() {
        let Some(url) = redis_url() else { return };
        let mut f = fixture(
            &url,
            serde_json::json!({"rq_job_failure_ttl": 1, "rq_failed_jobs_limit": 2}),
            1,
        );
        let mut ids = Vec::new();
        for (i, at) in [1_000u64, 1_001, 1_002, 1_003].into_iter().enumerate() {
            let mut r = req("frappe.x.gagal", None, false);
            r.job_id = Some(format!("lama-{i}"));
            let id = f.ctx.enqueue(r).await.unwrap().unwrap();
            if i == 3 {
                // Job gagal terakhir masih hidup satu jam (TTL lain dari config site saat push).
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
        // Skor = ended_at + TTL: tiga pertama (2_000..2_002) kedaluwarsa pada 5_000, yang terakhir belum.
        let reg = format!("{}failed:{}", f.sq.prefix, QueueName::Default);
        let mut c = redis::cmd("ZCARD");
        c.arg(&reg);
        assert_eq!(f.sq.redis.query::<u64>(&c).await.unwrap(), 4);
        assert_eq!(f.sq.truncate_failed(2, 5_000).await.unwrap(), 0);
        assert_eq!(f.sq.redis.query::<u64>(&c).await.unwrap(), 1);
        assert_eq!(f.sq.status(&ids[3]).await.unwrap(), Some(JobStatus::Failed));
        f.done().await;
    }

    /// V1: `job_id` sama tanpa `deduplicate` menimpa hash dan didorong lagi (RQ `push_job_id`), sehingga worker
    /// menjalankannya dua kali; id yang hash-nya sudah dihapus dilewati diam-diam (`NoSuchJobError`).
    #[tokio::test]
    async fn job_id_ganda_dan_hash_hilang() {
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
        assert_eq!(first.env.kwargs["n"], 2, "hash ditimpa: kwargs terakhir");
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
        // Hash dihapus (delete) sesudah id didorong: dequeue melewatinya.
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

    /// Redis antrean tidak terjangkau: enqueue gagal bertipe `redis.exceptions.ConnectionError` (bukan fail-open).
    #[tokio::test]
    async fn redis_mati_galat_bukan_fail_open() {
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

    /// `redis-server` pribadi (soket unix di direktori sementara, argumen tambahan `extra`); `None` bila `redis-server`
    /// tidak ada (`KARAT_TEST_REDIS_SERVER` mengganti biner). Dimatikan dan direktorinya dihapus saat drop.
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

    /// G2A-4 (K-M5-34, M5-D9 e "enqueue saat Redis OOM = galat"): Redis antrean penuh (`maxmemory` 1, `noeviction`)
    /// menolak enqueue langsung dan push after-commit tanpa efek, karena tulis pertama `enqueue.lua` kini HSET
    /// (denyoom; RQ menulis HSET/RPUSH yang ditolak OOM). Sebelum perbaikan tulis pertama PERSIST (bukan denyoom)
    /// meloloskan skrip: enqueue sukses dan antrean bertambah (review G2 temuan samping verifikator A).
    #[tokio::test]
    async fn enqueue_redis_oom_galat() {
        let Some(redis) = PrivateRedis::start(
            "g2a4",
            &["--maxmemory", "1", "--maxmemory-policy", "noeviction"],
        ) else {
            eprintln!("redis-server tidak tersedia, uji OOM dilewati");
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
            kwargs: Map::new(),
        };
        let pushed = f.sq.push(&env, 1_000, 600, 600).await.unwrap_err();
        assert!(pushed.to_string().contains("OOM"), "{pushed}");
        assert_eq!(f.sq.len(QueueName::Default).await.unwrap(), 0);
        let dbsize: u64 = f.sq.redis.query(&redis::cmd("DBSIZE")).await.unwrap();
        assert_eq!(dbsize, 0, "tanpa efek");
    }

    /// Registri worker: heartbeat terlihat dalam jendela, hilang sesudah `worker_gone`.
    #[tokio::test]
    async fn registri_worker() {
        let Some(url) = redis_url() else { return };
        let f = fixture(&url, Json::Null, 1);
        assert!(!f.sq.worker_seen_since(0).await.unwrap());
        f.sq.worker_heartbeat("w1", 50_000, &[("pid", "1".into())], 60)
            .await
            .unwrap();
        assert!(f.sq.worker_seen_since(40_000).await.unwrap());
        assert!(!f.sq.worker_seen_since(60_000).await.unwrap());
        f.sq.worker_gone("w1").await.unwrap();
        assert!(!f.sq.worker_seen_since(0).await.unwrap());
        drop(f.queue);
        cleanup(&f.sq).await;
    }
}
