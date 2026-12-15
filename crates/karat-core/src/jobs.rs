//! Antrean job latar (FR-JOB-1, M5-D1 a, M5-D9): padanan `frappe.enqueue` (`utils/background_jobs.py:enqueue`
//! 42-176) dan `frappe.local.job` (`execute_job` 179-261).
//!
//! Kerangka M5 (S1): tipe kontrak dan trait jembatan [`JobQueue`] (pola `RealtimeSink`: `karat-core` tidak bergantung
//! pada Redis maupun registri job `karat-http`). Badan (`Ctx::enqueue` langkah 1-13 jobs.md 2.1, antrean Inline untuk
//! `KARAT_JOBS_BACKEND=inline`, antrean Redis S10) milik S5/S10. Signature dikunci di `docs/m5/interfaces.md`.
//!
//! Tanpa [`JobQueue`] terpasang di `ctx.ext` (uji, `Ctx` di luar pipeline) [`crate::Ctx::enqueue`] gagal dengan
//! galat komposisi bertipe ([`queue_missing`]), bukan fail-open: upstream juga tidak pernah diam bila Redis antrean
//! tidak terjangkau (`get_queue` -> `ConnectionError`, jobs.md 2.1 langkah 6).
//!
//! Badan J0 (S5, M5-D9 b): langkah 1-13 `enqueue` ada di [`run_enqueue`], satu tempat untuk semua penyedia antrean.
//! Penyedia ([`JobQueue`]: antrean Inline `karat-jobs` S5, antrean Redis S10) hanya mengisi primitif penyimpanan
//! (`job_status`, `delete_job`, `queue_len`, `call_now`, `push`, `push_now`, `defer_after_commit`) lalu memanggil
//! [`run_enqueue`] dari `JobQueue::enqueue`, sehingga dedup, `create_job_id`, `now`, `_check_queue_size`, dan
//! `enqueue_after_commit` sama persis untuk setiap backend.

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

/// `RQ_JOB_FAILURE_TTL` (`utils/background_jobs.py` 36): 7 hari; `conf.rq_job_failure_ttl` menimpa.
pub const RQ_JOB_FAILURE_TTL: u64 = 7 * 24 * 60 * 60;
/// `RQ_FAILED_JOBS_LIMIT` (37): failed registry dipangkas ke jumlah ini (`truncate_failed_registry`).
pub const RQ_FAILED_JOBS_LIMIT: u64 = 1000;
/// `RQ_RESULTS_TTL` (38): hasil job selesai disimpan 10 menit; `conf.rq_results_ttl` menimpa.
pub const RQ_RESULTS_TTL: u64 = 10 * 60;
/// `MAX_QUEUED_JOBS` (43): `enqueue` mulai gagal `QueueOverloaded` pada jumlah ini (ditambah 50 per site).
pub const MAX_QUEUED_JOBS: i64 = 500;
/// `QUEUE_STARVATION_THRESHOLD` (46): `at_front_when_starved` membalik ke LIFO bila antrean lebih panjang dari ini.
pub const QUEUE_STARVATION_THRESHOLD: u64 = 16;

/// Nama antrean (`validate_queue`, `background_jobs.py` 616-621; `get_queues_timeout` 524-541: `short` 300,
/// `default` 300, `long` 1500). Antrean kustom `conf.workers` tidak didukung (oracle: kosong).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueName {
    Short,
    Default,
    Long,
}

impl QueueName {
    /// Urutan `get_queues_timeout()` (juga urutan bawaan `karat worker`).
    pub const ALL: [QueueName; 3] = [QueueName::Short, QueueName::Default, QueueName::Long];

    pub fn as_str(self) -> &'static str {
        match self {
            QueueName::Short => "short",
            QueueName::Default => "default",
            QueueName::Long => "long",
        }
    }

    /// Kebalikan [`QueueName::as_str`]; `None` untuk nama yang ditolak `validate_queue`.
    pub fn parse(name: &str) -> Option<QueueName> {
        QueueName::ALL.into_iter().find(|q| q.as_str() == name)
    }

    /// Timeout bawaan `get_queues_timeout()[queue]` (detik).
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

/// Id job hasil `create_job_id` (`background_jobs.py` 728-735): `"<site>||<job_id dengan ':' -> '|'>"` atau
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

/// `create_job_id(job_id)` (`utils/background_jobs.py` 728-740): `job_id` kosong/`None` -> `uuid4()`, selain itu
/// `:` diganti `|`; hasil `"<site>||<job_id>"` (`frappe.local.site` = nama site). Contoh oracle:
/// `create_job_id("chart-last-synced:oracle.localhost:abc")` = `oracle.localhost||chart-last-synced|oracle.localhost|abc`
/// (jobs.md 2.1 langkah 3).
pub fn create_job_id(site: &str, job_id: Option<&str>) -> FrappeResult<JobId> {
    let raw = match job_id.filter(|j| !j.is_empty()) {
        Some(j) => j.replace(':', "|"),
        None => uuid4()?,
    };
    Ok(JobId(format!("{site}||{raw}")))
}

/// `str(uuid.uuid4())`: 36 karakter huruf kecil `xxxxxxxx-xxxx-4xxx-[89ab]xxx-xxxxxxxxxxxx` dari CSPRNG OS.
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

/// Status job (`rq.job.JobStatus`) yang dibaca `enqueue` (dedup) dan `is_job_enqueued`; nilai string sama dengan RQ
/// (dipakai DocType virtual RQ Job dan hash antrean Redis S10, jobs.md 7.2).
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

    /// Kebalikan [`JobStatus::as_str`].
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

    /// `is_job_enqueued`: `status in (JobStatus.QUEUED, JobStatus.STARTED)` (juga syarat dedup `enqueue`).
    pub fn is_enqueued(self) -> bool {
        matches!(self, JobStatus::Queued | JobStatus::Started)
    }
}

/// `validate_queue(queue)` (`utils/background_jobs.py` 626-644) untuk nama antrean dari luar (argumen method, CLI):
/// nama di luar `get_queues_timeout()` -> `frappe.throw(_("Queue should be one of {0}"))` (`ValidationError`, pesan
/// merah tertunda). Antrean kustom `conf.workers` tidak didukung (oracle: kosong, jobs.md 2.1).
pub fn validate_queue(name: &str) -> FrappeResult<QueueName> {
    QueueName::parse(name).ok_or_else(|| {
        let names: Vec<&str> = QueueName::ALL.iter().map(|q| q.as_str()).collect();
        FrappeError::throw(
            ExcType::ValidationError,
            format!("Queue should be one of {}", names.join(", ")),
        )
    })
}

/// Batas `_check_queue_size` (`utils/background_jobs.py` 796-814): `cint(frappe.conf.max_queued_jobs) or
/// MAX_QUEUED_JOBS`, ditambah `_site_count() * 50`.
pub fn max_queued_jobs(conf: &SiteConfig, site_count: usize) -> i64 {
    let base = match conf.int("max_queued_jobs") {
        Some(n) if n != 0 => n,
        _ => MAX_QUEUED_JOBS,
    };
    let sites = i64::try_from(site_count).unwrap_or(i64::MAX);
    base.saturating_add(sites.saturating_mul(50))
}

/// Argumen `frappe.enqueue(method, queue="default", timeout=None, event=None, is_async=True, job_name=None,
/// now=False, enqueue_after_commit=False, *, on_success=None, on_failure=None, at_front=False, job_id=None,
/// deduplicate=False, at_front_when_starved=False, **kwargs)`. `on_success`/`on_failure` tidak dipakai jalur M5
/// (bawaan `truncate_failed_registry` ditiru penyedia antrean).
#[derive(Debug, Clone, PartialEq)]
pub struct EnqueueRequest {
    /// Path bertitik method (`method` string; untuk callable: `"<module>.<qualname>"`), kunci `Registry::get_job`.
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
    /// `job_id` mentah (sebelum `create_job_id`).
    pub job_id: Option<String>,
    pub deduplicate: bool,
    pub at_front_when_starved: bool,
    /// `**kwargs` yang diteruskan ke method (urutan sisip).
    pub kwargs: Map<String, Json>,
}

impl EnqueueRequest {
    /// Nilai bawaan signature `enqueue` untuk `method`.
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
            kwargs: Map::new(),
        }
    }
}

/// Isi job yang sudah divalidasi dan siap didorong ke antrean (padanan `queue_args` + opsi `enqueue_call`, jobs.md
/// 2.1 langkah 10-12). Diserialisasi ke hash `<db>|karat:jobs:job:<id>` field `envelope` (jobs.md 7.2) dan dibawa
/// [`crate::after_commit::AfterCommit::Enqueue`] untuk `enqueue_after_commit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobEnvelope {
    pub id: JobId,
    /// `frappe.local.site` (nama site, bukan nama DB).
    pub site: String,
    pub method: String,
    pub queue: QueueName,
    /// Detik (sudah diisi bawaan antrean).
    pub timeout: u64,
    pub event: Option<String>,
    pub job_name: Option<String>,
    pub is_async: bool,
    pub at_front: bool,
    /// `frappe.session.user` saat enqueue; job berjalan sebagai user ini.
    pub user: String,
    pub kwargs: Map<String, Json>,
}

/// `frappe.local.job` di `Ctx` job (`execute_job`: `frappe.local.job = frappe._dict(site=..., method=...,
/// job_name=..., kwargs=..., user=..., after_job=...)`), dipasang pelaksana job di `ctx.ext`; dibaca lewat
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

/// Jembatan antrean per site (pola `RealtimeSink`): dipasang di `ctx.ext` sebagai `Arc<dyn JobQueue>` oleh komposisi
/// `karat-http`/`karat-cli`. Penyedia boleh menambah method ber-badan bawaan; mengubah method yang ada lewat ORCH
/// (`docs/m5/interfaces.md`).
pub trait JobQueue: Send + Sync + 'static {
    /// `frappe.enqueue` langkah 1-13 (jobs.md 2.1): dedup, `create_job_id`, `now`/`call_directly` (sinkron di
    /// transaksi pemanggil), `_check_queue_size` (`QueueOverloaded` 503), `enqueue_after_commit` (dorong
    /// [`crate::after_commit::AfterCommit::Enqueue`] lalu `Ok(None)`), selain itu dorong segera. `Ok(None)` juga untuk
    /// job dedup yang sudah antre.
    ///
    /// Penyedia mengisinya dengan `Box::pin(run_enqueue(self, ctx, req))` ([`run_enqueue`]) dan primitif di bawah.
    fn enqueue<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, FrappeResult<Option<JobId>>>;

    /// Dorong envelope yang sudah divalidasi saat `enqueue` dipanggil, tanpa cek ulang (`enqueue_after_commit`
    /// sesudah commit; `job_id` sama menimpa hash, V1).
    fn push<'a>(&'a self, site: &'a Site, env: JobEnvelope) -> BoxFuture<'a, FrappeResult<()>>;

    // --- Primitif [`run_enqueue`] (S5, aditif; bawaan = galat komposisi bertipe supaya penyedia yang lupa mengisi
    // tidak pernah fail-open) ---

    /// `get_job(job_id).get_status(refresh=False)` (`background_jobs.py` 747-760) untuk id hasil
    /// [`create_job_id`]; `None` bila job tidak ada (`NoSuchJobError`).
    fn job_status<'a>(
        &'a self,
        _ctx: &'a Ctx,
        _id: &'a JobId,
    ) -> BoxFuture<'a, FrappeResult<Option<JobStatus>>> {
        Box::pin(async { Err(primitive_missing("job_status")) })
    }

    /// `job.delete()`: hapus job yang sudah selesai/gagal sebelum di-enqueue ulang (dedup, rq#793).
    fn delete_job<'a>(&'a self, _ctx: &'a Ctx, _id: &'a JobId) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Err(primitive_missing("delete_job")) })
    }

    /// `q.count`: jumlah job yang antre di `queue` (dasar `_check_queue_size` dan `at_front_when_starved`).
    fn queue_len<'a>(
        &'a self,
        _ctx: &'a Ctx,
        _queue: QueueName,
    ) -> BoxFuture<'a, FrappeResult<u64>> {
        Box::pin(async { Err(primitive_missing("queue_len")) })
    }

    /// `_site_count()` (`background_jobs.py` 817-818, `len(get_sites())`, `site_cache(ttl=600)`): jumlah site bench.
    fn site_count(&self) -> usize {
        1
    }

    /// `frappe.call(method, **kwargs)` di proses dan transaksi pemanggil (`now=True`, atau `is_async=False`;
    /// langkah 5). Nilai kembali method.
    fn call_now<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        method: &'a str,
        _kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move { Err(queue_missing(method)) })
    }

    /// `enqueue_call()` langsung (langkah 12, tanpa `enqueue_after_commit`): bawaan [`JobQueue::push`] ke site
    /// `ctx` segera, sebelum transaksi pemanggil selesai (upstream: job sudah di Redis walau request kemudian
    /// rollback, jobs.md 2.1 langkah 13).
    fn push_now<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        env: JobEnvelope,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        let site = ctx.site.clone();
        Box::pin(async move { self.push(&site, env).await })
    }

    /// `frappe.db.after_commit.add(enqueue_call)` (langkah 13): bawaan [`AfterCommit::Enqueue`] (didorong runner
    /// `karat-http` lewat `after_commit_jobs::push_after_commit` sesudah commit; dibuang saat rollback).
    fn defer_after_commit(&self, ctx: &mut Ctx, env: JobEnvelope) {
        ctx.db.after_commit(AfterCommit::Enqueue(env));
    }

    /// Dipanggil runner after-commit sesudah [`JobQueue::push`] item `enqueue_after_commit`
    /// (`after_commit_jobs::push_after_commit`). Bawaan no-op (antrean Redis: worker yang menjalankan); antrean
    /// Inline menjalankan job site in-process di sini (DEV-29, `KARAT_JOBS_BACKEND=inline`).
    fn after_push<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// Galat komposisi untuk primitif [`JobQueue`] yang tidak diisi penyedia (bukan perilaku upstream).
fn primitive_missing(what: &str) -> FrappeError {
    FrappeError::internal(format!(
        "JobQueue::{what} tidak diisi penyedia antrean (docs/m5/interfaces.md bagian 1)"
    ))
}

/// `frappe.enqueue(...)` langkah 1-13 (`utils/background_jobs.py:enqueue` 121-255, jobs.md 2.1; M5-D9 b), dipanggil
/// penyedia dari `JobQueue::enqueue`:
///
/// 1. `is_async = kwargs.pop("async", is_async)` (kebenaran Python).
/// 2. `deduplicate`: tanpa `job_id` -> `frappe.throw("`job_id` paramater is required for deduplication.")`; job
///    `queued`/`started` -> log galat lalu `Ok(None)`; job berstatus lain dihapus lalu lanjut.
/// 3. [`create_job_id`].
/// 4. `job_name`: hanya peringatan deprecation.
/// 5. `now` atau `not is_async` (Karat tidak punya `frappe.in_test`): `frappe.call` langsung di transaksi pemanggil
///    ([`JobQueue::call_now`]), `enqueue_after_commit` diabaikan; nilai kembali method dibuang (`Ctx::enqueue`
///    mengembalikan id job), jadi `Ok(None)`.
/// 6. `get_queue`: nama antrean sudah bertipe ([`validate_queue`] untuk nama dari luar); primitif penyedia yang gagal
///    (Redis tidak terjangkau) menaikkan galat, tidak pernah fail-open.
/// 7. `_check_queue_size`: `q.count >= max_jobs` -> `QueueOverloaded` 503 "Too many queued background jobs (N).
///    Please retry after some time." berjudul "Queue Overloaded". Diperiksa saat dipanggil, juga untuk
///    `enqueue_after_commit` (V1). `primary_action` "Monitor System Health" (hanya bila user boleh membaca System
///    Health Report) dipasang penyedia antrean Redis (`karat_jobs::queue::enqueue_redis`, S10 `dd4fb9d`), karena
///    fungsi ini tidak punya jalur ke `karat-perm`; antrean Inline tanpa tombol (batasnya tidak terjangkau: `queue_len`
///    Inline hanya menghitung envelope request itu).
/// 8. `timeout = timeout or get_queues_timeout()[queue] or 300`.
/// 9. `method_name` = path bertitik method (Karat hanya menerima string).
/// 10. `queue_args`: `site`, `user` (= `frappe.session.user`), `method`, `event`, `job_name or method_name`,
///     `is_async`, `kwargs`.
/// 11. `at_front_when_starved and q.count > QUEUE_STARVATION_THRESHOLD` -> `at_front`.
/// 12. `enqueue_after_commit` -> [`JobQueue::defer_after_commit`] lalu `Ok(None)` (dibuang saat rollback);
///     selain itu [`JobQueue::push_now`] lalu `Ok(Some(id))`. `defer_enqueue_after_commit` (`setup_wizard`, M6)
///     tidak di-port.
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
    let count = q.queue_len(ctx, queue).await?;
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

/// Galat bila `Ctx` tidak memasang [`JobQueue`] (galat komposisi, bukan perilaku upstream; tidak terjangkau dari
/// `karat serve` sesudah S5 memasang antrean bawaan).
pub fn queue_missing(method: &str) -> FrappeError {
    FrappeError::internal(format!(
        "frappe.enqueue {method}: JobQueue belum dipasang di Ctx (komposisi karat-http/karat-cli)"
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn nama_antrean_upstream() {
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
    fn bawaan_signature_enqueue() {
        let r = EnqueueRequest::new("frappe.x.y");
        assert_eq!(r.queue, QueueName::Default);
        assert!(r.is_async && !r.now && !r.enqueue_after_commit && !r.deduplicate);
        assert!(r.timeout.is_none() && r.job_id.is_none() && r.kwargs.is_empty());
    }

    #[test]
    fn envelope_bolak_balik_json() {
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
            kwargs: Map::new(),
        };
        let s = serde_json::to_string(&env).unwrap();
        assert!(s.contains("\"id\":\"karat.localhost||abc\""), "{s}");
        let back: JobEnvelope = serde_json::from_str(&s).unwrap();
        assert_eq!(back, env);
    }

    // --- J0 (S5): langkah 1-13 `run_enqueue` terhadap antrean palsu ---

    use crate::after_commit::AfterCommit;
    use crate::request::RequestHead;
    use std::sync::{Arc, Mutex};

    /// `karat-core` tanpa runtime tokio: antrean palsu dan `Tx` tanpa transaksi terbuka selesai seketika, jadi future
    /// cukup di-poll dengan waker kosong (pola `cache.rs`).
    fn block<F: std::future::Future>(f: F) -> F::Output {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut f = std::pin::pin!(f);
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("future uji tidak selesai seketika"),
        }
    }

    /// Antrean palsu: status job dan panjang antrean diatur uji; push/hapus/`call_now` dicatat.
    #[derive(Default)]
    struct FakeQueue {
        status: Mutex<Option<JobStatus>>,
        len: Mutex<u64>,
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
            let n = *self.len.lock().unwrap();
            Box::pin(async move { Ok(n) })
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
            Box::pin(async { Ok(Some(Json::from("hasil"))) })
        }
    }

    /// `Ctx` uji: pool lazy yang tidak pernah tersambung (commit/rollback tanpa transaksi terbuka tidak menyentuh DB).
    fn ctx_with(conf: serde_json::Value, q: Option<Arc<FakeQueue>>) -> Ctx {
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        // Tanpa idle_timeout/max_lifetime sqlx tidak menyalakan task pemeliharaan (butuh runtime tokio).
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
    fn create_job_id_seperti_oracle() {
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
    fn validate_queue_dan_status() {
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
    fn batas_antrean_conf_dan_site() {
        let conf = |v: serde_json::Value| match v {
            Json::Object(m) => SiteConfig(m),
            _ => SiteConfig::default(),
        };
        assert_eq!(max_queued_jobs(&conf(serde_json::json!({})), 1), 550);
        assert_eq!(
            max_queued_jobs(&conf(serde_json::json!({"max_queued_jobs": 10})), 3),
            160
        );
        // `cint("x") or 500`; nol juga jatuh ke bawaan.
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

    /// Tanpa `JobQueue` terpasang `Ctx::enqueue` gagal bertipe (bukan fail-open).
    #[test]
    fn tanpa_antrean_galat_komposisi() {
        block(async {
            let mut ctx = ctx_with(serde_json::json!({}), None);
            let e = ctx.enqueue(req("frappe.x.y")).await.unwrap_err();
            assert_eq!(e.exc, ExcType::Exception);
            assert!(
                e.message.contains("JobQueue belum dipasang"),
                "{}",
                e.message
            );
        });
    }

    /// Langkah 3, 8-12: enqueue langsung didorong segera dengan id ber-site, timeout bawaan antrean, user sesi,
    /// `job_name or method_name`; `Ok(Some(id))`.
    #[test]
    fn enqueue_langsung_envelope() {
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
            assert_eq!(pushed[3].timeout, 300, "timeout 0 = bawaan antrean");
        });
    }

    /// Langkah 2: dedup diperiksa saat dipanggil; tanpa `job_id` -> ValidationError dengan ejaan asli; job
    /// `queued`/`started` dilewati (`Ok(None)`, tanpa push); job selesai/gagal dihapus lalu di-enqueue ulang.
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
                "job tidak ada: tanpa hapus"
            );
            assert_eq!(q.pushed.lock().unwrap().len(), 2);
        });
    }

    /// Langkah 1 dan 5: `now=True` (juga `async=False` lewat kwargs lama) memanggil method di transaksi pemanggil,
    /// mengabaikan `enqueue_after_commit` dan antrean; `async` dibuang dari kwargs.
    #[test]
    fn now_dan_async_false_langsung() {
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

    /// Langkah 7: `QueueOverloaded` 503 saat `q.count >= max_jobs`, juga untuk `enqueue_after_commit`; di bawah batas
    /// lolos.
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

    /// Langkah 11: `at_front_when_starved` hanya bila `q.count > 16`; `at_front` eksplisit selalu.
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

    /// Langkah 13: `enqueue_after_commit` -> `AfterCommit::Enqueue` tertunda dan `Ok(None)`; dibuang saat rollback,
    /// siap sesudah commit; tidak didorong langsung.
    #[test]
    fn enqueue_after_commit_rollback_dan_commit() {
        block(async {
            let q = Arc::new(FakeQueue::default());
            let mut ctx = ctx_with(serde_json::json!({}), Some(q.clone()));
            let mut r = req("frappe.contacts.doctype.contact.contact.create_contact");
            r.enqueue_after_commit = true;
            r.job_id = Some("c:1".into());
            assert_eq!(ctx.enqueue(r.clone()).await.unwrap(), None);
            assert_eq!(ctx.db.after_commit_queue().pending_len(), 1);
            ctx.db.rollback_and_chain().await.unwrap();
            assert!(ctx.db.take_ready().is_empty(), "dibuang saat rollback");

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

    /// Primitif yang tidak diisi penyedia memberi galat komposisi (tidak fail-open).
    #[test]
    fn primitif_bawaan_galat() {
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
