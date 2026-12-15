//! Worker antrean Redis (FR-JOB-2, M5-D9 c; tahap S10): padanan `bench worker` (`utils/background_jobs.py:
//! start_worker` -> `rq.Worker.work`) untuk semua site direktori sites, dengan semantik at-least-once yang diminta
//! SPEC (DEV-47):
//!
//! - antrean dicoba berurutan (`--queue`, bawaan `short,default,long`; urutan = prioritas seperti LPOP multi-kunci
//!   RQ), site bergiliran (round-robin); konkurensi `--concurrency` (bawaan 1 = satu worker RQ);
//! - setiap job dipegang lease `job_visibility_timeout` (config site, bawaan 60 detik) dengan token acak, diperpanjang
//!   heartbeat setiap lease/3; ack (`finish` bertoken) sesudah commit job dan antrean after-commit commit terakhirnya
//!   (G2A-1, K-M5-34: `enqueue_after_commit` anak, invalidasi, realtime, callback berkas), jadi job yang terputus
//!   sebelum ack (abort grace, proses mati) diulang reaper beserta efek sampingnya;
//! - reaper (setiap detik) mengantre ulang job yang lease-nya kedaluwarsa (worker mati atau macet) sampai
//!   `job_max_attempts` (config site, bawaan 3), lalu `failed` "AbandonedJobError" dengan Error Log;
//! - job gagal: Error Log (`frappe.log_error(title=method_name)`) lewat [`JobErrorLog`], `failed` dengan TTL
//!   `failure_ttl`, lalu `truncate_failed_registry`;
//! - `--burst`: keluar saat semua antrean semua site kosong dan tidak ada job berjalan (`worker.work(burst=True)`);
//! - shutdown hangat: berhenti mengambil job, tunggu job berjalan sampai `grace` (bawaan 30 detik); job yang terputus
//!   kembali lewat reaper (at-least-once);
//! - registri worker (`<db>|karat:jobs:workers`) diperbarui setiap 5 detik untuk WARN `karat serve` (M5-D9 g).
//!
//! Setiap job selesai mencatat satu baris log terstruktur `job selesai` (id, method, status, attempts) untuk atribusi
//! harness (H5/H9) dan uji hitam acceptance 3 (S20).

use crate::execute::{self, ExecOptions};
use crate::queue::{
    Dequeued, Outcome, RedisClients, SiteQueue, failed_jobs_limit, now_ms, redis_queue_url,
};
use karat_core::jobs::{QueueName, uuid4};
use karat_core::{FrappeResult, Site};
use karat_http::AppState;
use karat_http::jobs_bridge::{self, JobErrorLog};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// Bawaan `job_visibility_timeout` (detik, M5-D9 c).
pub const DEFAULT_VISIBILITY_TIMEOUT: u64 = 60;
/// Bawaan `job_max_attempts` (M5-D9 c, DEV-47).
pub const DEFAULT_MAX_ATTEMPTS: u64 = 3;
/// Bawaan `--grace` (detik).
pub const DEFAULT_GRACE: Duration = Duration::from_secs(30);
/// Jendela heartbeat worker yang dicek `karat serve` (M5-D9 g).
pub const WORKER_SEEN_WINDOW: Duration = Duration::from_secs(30);

/// Opsi worker (`karat worker`).
#[derive(Debug, Clone)]
pub struct WorkerOptions {
    /// Nama worker di registri dan log (`karat-<pid>-<acak>`).
    pub name: String,
    pub queues: Vec<QueueName>,
    pub concurrency: usize,
    pub burst: bool,
    pub grace: Duration,
    /// Jeda polling saat semua antrean kosong.
    pub poll: Duration,
    /// Selang reaper dan heartbeat registri worker.
    pub reap_every: Duration,
    pub registry_every: Duration,
    pub exec: ExecOptions,
}

impl WorkerOptions {
    /// Bawaan untuk `queues` (kosong = semua antrean, urutan `get_queues_timeout`).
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
        })
    }
}

/// Ringkasan run worker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerStats {
    pub finished: u64,
    pub failed: u64,
    /// Ack ditolak karena token basi (lease sudah diambil reaper atau job ditimpa enqueue ulang).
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

/// Satu site yang dilayani: `Site` terbaru (config dibaca ulang lewat TTL `Sites`) dan antreannya.
async fn site_and_queue(
    state: &AppState,
    clients: &RedisClients,
    name: &str,
) -> Option<(Arc<Site>, SiteQueue)> {
    match state.sites.get(name).await {
        Ok(site) => {
            let q = SiteQueue::new(clients.get(redis_queue_url(&site)), site.cache.db_name());
            Some((site, q))
        }
        Err(e) => {
            tracing::error!(site = %name, error = %e, "site worker tidak terbaca");
            None
        }
    }
}

/// Hasil satu task job.
enum TaskEnd {
    Finished,
    Failed,
    Lost,
}

/// Jalankan satu job yang sudah dipegang lease: heartbeat setiap lease/3 selama eksekusi dan antrean after-commit
/// `Ctx` job, ack bertoken, lalu `truncate_failed_registry` bila gagal.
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
    let every = Duration::from_millis((lease / 3).max(100));
    let started = Instant::now();
    let id = job.env.id.clone();
    let run = async {
        let mut executed =
            execute::execute(&state, site.clone(), &job.env, log.as_ref(), exec).await;
        // G2A-1 (K-M5-34): sebelum ack, di bawah heartbeat (`Database.commit` menjalankan after_commit di dalam
        // commit akhir `execute_job`, RQ menandai finished sesudahnya).
        if let Some(ctx) = executed.after_commit.as_mut() {
            jobs_bridge::run_after_commit(&state, ctx).await;
        }
        executed
    };
    tokio::pin!(run);
    let mut tick = tokio::time::interval(every);
    tick.tick().await;
    let executed = loop {
        tokio::select! {
            done = &mut run => break done,
            _ = tick.tick() => {
                match sq.heartbeat(&id, job.queue, &token, now_ms(state.clock.as_ref()), lease).await {
                    Ok(true) => {}
                    Ok(false) => tracing::warn!(job_id = %id, "lease job tidak lagi milik worker ini"),
                    Err(e) => tracing::warn!(job_id = %id, error = %e, "heartbeat job gagal"),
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
        "job selesai"
    );
    match acked {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!(job_id = %id, "ack job ditolak: token lease basi (diambil reaper atau ditimpa enqueue)");
            return TaskEnd::Lost;
        }
        Err(e) => {
            tracing::error!(job_id = %id, error = %e, "ack job gagal; job kembali lewat reaper");
            return TaskEnd::Lost;
        }
    }
    match executed.outcome {
        Outcome::Finished => TaskEnd::Finished,
        Outcome::Failed(_) => {
            let now = now_ms(state.clock.as_ref());
            if let Err(e) = sq.truncate_failed(failed_jobs_limit(&site), now).await {
                tracing::warn!(error = %e, "truncate_failed_registry gagal");
            }
            TaskEnd::Failed
        }
    }
}

/// Reaper satu site (DEV-47): lease kedaluwarsa diantre ulang atau menjadi `failed` dengan Error Log.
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
            tracing::warn!(site = %site.name, error = %e, "reaper antrean gagal");
            return;
        }
    };
    for id in &reaped.requeued {
        tracing::warn!(site = %site.name, job_id = %id, "lease job kedaluwarsa; diantre ulang (DEV-47)");
    }
    stats.requeued += reaped.requeued.len() as u64;
    for (id, env) in &reaped.abandoned {
        tracing::error!(site = %site.name, job_id = %id, "job ditinggalkan melewati job_max_attempts: failed (DEV-47)");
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
        tracing::warn!(error = %e, "truncate_failed_registry gagal");
    }
}

/// Galat worker yang menghentikan proses.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    #[error("karat worker: tidak ada site untuk dilayani")]
    NoSites,
}

/// Jalankan worker untuk `sites` sampai `shutdown` selesai (atau antrean kosong bila `--burst`). Lihat dokumen modul.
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
    let clients = RedisClients::default();
    let sem = Arc::new(Semaphore::new(opts.concurrency.max(1)));
    let mut tasks: JoinSet<TaskEnd> = JoinSet::new();
    let mut stats = WorkerStats::default();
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
                if let Some((_, sq)) = site_and_queue(&state, &clients, name).await {
                    let info = [
                        ("pid", std::process::id().to_string()),
                        ("queues", queue_list.clone()),
                    ];
                    let ttl = opts.registry_every.as_secs().saturating_mul(3).max(15);
                    if let Err(e) = sq
                        .worker_heartbeat(&opts.name, now_ms(state.clock.as_ref()), &info, ttl)
                        .await
                    {
                        tracing::warn!(site = %name, error = %e, "heartbeat registri worker gagal");
                    }
                }
            }
        }
        if last_reap.is_none_or(|t| t.elapsed() >= opts.reap_every) {
            last_reap = Some(Instant::now());
            for name in &sites {
                if let Some((site, sq)) = site_and_queue(&state, &clients, name).await {
                    reap_site(&state, &site, &sq, log.as_ref(), &mut stats).await;
                }
            }
        }
        let mut got = false;
        if let Ok(permit) = sem.clone().try_acquire_owned() {
            for i in 0..sites.len() {
                let name = &sites[(next_site + i) % sites.len()];
                let Some((site, sq)) = site_and_queue(&state, &clients, name).await else {
                    continue;
                };
                let token = match uuid4() {
                    Ok(t) => t,
                    Err(e) => {
                        tracing::error!(error = %e, "token lease tidak bisa dibuat");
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
                        tracing::info!(site = %name, job_id = %job.env.id, method = %job.env.method, queue = %job.queue, attempts = job.attempts, "job mulai");
                        next_site = (next_site + i + 1) % sites.len();
                        let state = state.clone();
                        let log = log.clone();
                        let exec = opts.exec;
                        tasks.spawn(async move {
                            let _permit = permit;
                            run_job(state, site, sq, job, token, log, exec).await
                        });
                        got = true;
                        break;
                    }
                    Ok(None) => {}
                    Err(e) => tracing::warn!(site = %name, error = %e, "dequeue gagal"),
                }
            }
        }
        if got {
            continue;
        }
        if opts.burst && tasks.is_empty() && sem.available_permits() == opts.concurrency.max(1) {
            tracing::info!(worker = %opts.name, "antrean kosong; worker --burst berhenti");
            break;
        }
        tokio::select! {
            () = &mut shutdown => {
                tracing::info!(worker = %opts.name, running = tasks.len(), "worker berhenti; menunggu job berjalan");
                break;
            }
            Some(done) = tasks.join_next(), if !tasks.is_empty() => count(&mut stats, done),
            () = tokio::time::sleep(opts.poll) => {}
        }
    }
    // Shutdown hangat: tunggu job berjalan sampai `grace`; sisanya dibatalkan dan kembali lewat reaper.
    let deadline = tokio::time::Instant::now() + opts.grace;
    while !tasks.is_empty() {
        match tokio::time::timeout_at(deadline, tasks.join_next()).await {
            Ok(Some(done)) => count(&mut stats, done),
            Ok(None) => break,
            Err(_) => {
                tracing::warn!(
                    running = tasks.len(),
                    "grace habis; job berjalan dibatalkan (kembali lewat reaper)"
                );
                tasks.abort_all();
                while tasks.join_next().await.is_some() {}
                break;
            }
        }
    }
    for name in &sites {
        if let Some((_, sq)) = site_and_queue(&state, &clients, name).await
            && let Err(e) = sq.worker_gone(&opts.name).await
        {
            tracing::warn!(site = %name, error = %e, "worker tidak keluar dari registri");
        }
    }
    tracing::info!(worker = %opts.name, ?stats, "worker selesai");
    Ok(stats)
}

fn count(stats: &mut WorkerStats, done: Result<TaskEnd, tokio::task::JoinError>) {
    match done {
        Ok(TaskEnd::Finished) => stats.finished += 1,
        Ok(TaskEnd::Failed) => stats.failed += 1,
        Ok(TaskEnd::Lost) => stats.lost += 1,
        Err(e) => {
            tracing::error!(error = %e, "task job berhenti tidak normal");
            stats.lost += 1;
        }
    }
}

/// `karat serve` ber-backend `redis` (M5-D9 g): sesudah [`WORKER_SEEN_WINDOW`], WARN sekali per site bila tidak ada
/// heartbeat worker untuk site itu dalam jendela tersebut (job antre tidak akan dijalankan).
pub fn spawn_worker_watch(state: AppState, sites: Vec<String>) {
    tokio::spawn(async move {
        tokio::time::sleep(WORKER_SEEN_WINDOW).await;
        let clients = RedisClients::default();
        for name in &sites {
            let Some((_, sq)) = site_and_queue(&state, &clients, name).await else {
                continue;
            };
            let since = now_ms(state.clock.as_ref())
                .saturating_sub(u64::try_from(WORKER_SEEN_WINDOW.as_millis()).unwrap_or(0));
            match sq.worker_seen_since(since).await {
                Ok(true) => {}
                Ok(false) => tracing::warn!(
                    site = %name,
                    "KARAT_JOBS_BACKEND=redis tanpa heartbeat worker dalam 30 detik: job antre tidak dijalankan sampai `karat worker` menyala"
                ),
                Err(e) => tracing::warn!(site = %name, error = %e, "registri worker tidak terbaca"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    //! Uji eksekusi dan worker terhadap DB dan Redis Karat nyata (`KARAT_TEST_SITES` site `karat.localhost` dan
    //! `KARAT_TEST_REDIS`; tanpa itu dilewati). Handler uji hanya membaca; antrean memakai prefix DB site uji, jadi
    //! uji di modul ini berjalan serial (kunci [`SERIAL`]) dan membersihkan `<db>|karat:jobs:*` sebelum dan sesudah.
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

    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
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

    /// Deadlock di panggilan pertama, sukses di kedua (`test_job_retries_framework_deadlock_errors`).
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
            Err(FrappeError::new(ExcType::RetryBackgroundJobError, "ulang"))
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

    /// Meng-enqueue job lain `enqueue_after_commit` (didorong sesudah ack, lewat runner after-commit).
    fn nested<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            let mut r = EnqueueRequest::new("uji.rekam");
            r.enqueue_after_commit = true;
            r.kwargs.insert("tag".into(), json!(format!("{tag}-anak")));
            ctx.enqueue(r).await?;
            Ok(None)
        })
    }

    fn rekam<'a>(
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

    /// Callback in-process sesudah commit yang menghapus berkas (padanan `File._delete_file_on_disk`).
    fn hapus_berkas(user: &str, path: PathBuf) -> AfterCommit {
        AfterCommit::Job(Job::new("uji.hapus_berkas", user, move |_ctx: &mut Ctx| {
            Box::pin(async move {
                std::fs::remove_file(&path).map_err(FrappeError::internal)?;
                Ok(())
            })
        }))
    }

    /// G2A-2: percobaan pertama meng-commit di tengah tanpa flush (item `Job` dan `Fs` siap), mendaftarkan
    /// `after_rollback`, lalu deadlock; percobaan kedua sukses.
    fn ulang_dengan_efek<'a>(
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
                .after_commit(hapus_berkas(&user, dir.join("commit-job.txt")));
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

    /// G2A-1: meng-enqueue anak `enqueue_after_commit`, lalu callback after-commit yang macet (worker diabort di
    /// dalamnya).
    fn after_commit_macet<'a>(
        ctx: &'a mut Ctx,
        kw: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async move {
            let tag = tag_of(&kw);
            record(&tag, ctx, bump(&tag));
            let mut r = EnqueueRequest::new("uji.rekam");
            r.enqueue_after_commit = true;
            r.kwargs.insert("tag".into(), json!(format!("{tag}-anak")));
            ctx.enqueue(r).await?;
            let user = ctx.user.clone();
            ctx.db.after_commit(AfterCommit::Job(Job::new(
                "uji.macet",
                user,
                move |_ctx: &mut Ctx| {
                    Box::pin(async move {
                        log(&tag, "callback mulai".into());
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        Ok(())
                    })
                },
            )));
            Ok(None)
        })
    }

    /// G2A-1: padanan `delete_bulk` (`desk/reportview.py` 819-859): per dokumen callback hapus berkas, commit, flush
    /// (`frappe.db.commit()`); macet sesudah dokumen kedua.
    fn hapus_bertahap<'a>(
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
                    .after_commit(hapus_berkas(&user, dir.join(format!("berkas-{i}.txt"))));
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

    /// Penulis Error Log uji: mencatat (judul, pesan, id job).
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

    async fn setup() -> Option<(AppState, Arc<Site>, SiteQueue)> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        std::env::var("KARAT_TEST_REDIS").ok()?;
        let mut reg = Registry::new();
        reg.session_layer(Arc::new(Guest));
        reg.web(WebMatch::Any, web_any);
        reg.job(JobSpec::new("uji.deadlock_sekali", deadlock_once));
        reg.job(JobSpec::new("uji.selalu_deadlock", always_deadlock));
        reg.job(JobSpec::new("uji.lambat", slow));
        reg.job(JobSpec::new("uji.gagal", fail));
        reg.job(JobSpec::new("uji.bertingkat", nested));
        reg.job(JobSpec::new("uji.rekam", rekam));
        reg.job(JobSpec::new("uji.ulang_dengan_efek", ulang_dengan_efek));
        reg.job(JobSpec::new("uji.after_commit_macet", after_commit_macet));
        reg.job(JobSpec::new("uji.hapus_bertahap", hapus_bertahap));
        let q = RedisJobQueue::from_registry(&reg, 1);
        reg.job_queue(Arc::new(q));
        let config = AppConfig {
            sites: PathBuf::from(sites),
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

    async fn clean(sq: &SiteQueue) {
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
            kwargs,
        }
    }

    fn fast() -> ExecOptions {
        ExecOptions {
            retry_unit: Duration::from_millis(5),
        }
    }

    fn uniq(tag: &str) -> String {
        format!("{tag}-{}", std::process::id())
    }

    /// `execute_job`: ulang deadlock dengan user yang sama (`test_job_retry_preserves_user`), batas 5 ulang lalu
    /// Error Log, timeout -> failed + Error Log, exception lain -> Error Log, method tidak terdaftar -> ImportError.
    #[tokio::test]
    async fn eksekusi_retry_user_timeout_galat() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS tidak diset, dilewati");
            return;
        };
        let rec = RecLog::default();
        let t = uniq("retry1");
        let e = env("uji.deadlock_sekali", &t, "user_limited@example.com", 60);
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert_eq!(out.outcome, Outcome::Finished);
        assert_eq!(out.retries, 1);
        assert_eq!(
            seen(&t),
            [
                "call n=1 user=user_limited@example.com none=true job=uji.deadlock_sekali",
                "call n=2 user=user_limited@example.com none=true job=uji.deadlock_sekali",
            ]
        );
        assert!(rec.0.lock().unwrap().is_empty());

        let t = uniq("retry6");
        let e = env("uji.selalu_deadlock", &t, "Administrator", 60);
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert!(matches!(out.outcome, Outcome::Failed(_)));
        assert_eq!(out.retries, MAX_RETRY_FOR_TEST);
        assert_eq!(seen(&t).len(), 6);
        let logged = rec.0.lock().unwrap().clone();
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "uji.selalu_deadlock");
        assert_eq!(logged[0].2, format!("karat.localhost||{t}"));

        let t = uniq("timeout");
        let e = env("uji.lambat", &t, "Administrator", 1);
        let started = Instant::now();
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert!(started.elapsed() < Duration::from_secs(5));
        let Outcome::Failed(exc) = &out.outcome else {
            panic!("bukan failed")
        };
        assert!(
            exc.contains("Task exceeded maximum timeout value (1 seconds)"),
            "{exc}"
        );
        assert_eq!(rec.0.lock().unwrap().len(), 2);

        let t = uniq("gagal");
        let out = execute::execute(
            &state,
            site.clone(),
            &env("uji.gagal", &t, "Administrator", 60),
            &rec,
            fast(),
        )
        .await;
        let Outcome::Failed(exc) = &out.outcome else {
            panic!("bukan failed")
        };
        assert!(exc.contains("division by zero"), "{exc}");
        let out = execute::execute(
            &state,
            site.clone(),
            &env("uji.tidak_ada", &uniq("x"), "Administrator", 60),
            &rec,
            fast(),
        )
        .await;
        let Outcome::Failed(exc) = &out.outcome else {
            panic!("bukan failed")
        };
        assert!(exc.contains("ImportError"), "{exc}");
        let titles: Vec<String> = rec.0.lock().unwrap().iter().map(|r| r.0.clone()).collect();
        assert_eq!(
            titles,
            [
                "uji.selalu_deadlock",
                "uji.lambat",
                "uji.gagal",
                "uji.tidak_ada"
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

    /// Worker `--burst`: job sukses, gagal (Error Log + failed), dan job bertingkat `enqueue_after_commit`
    /// (didorong sesudah ack lalu dijalankan pada putaran yang sama); antrean kosong lalu keluar.
    #[tokio::test]
    async fn worker_burst_sukses_gagal_bertingkat() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS tidak diset, dilewati");
            return;
        };
        let ok = uniq("w-ok");
        let bad = uniq("w-bad");
        let parent = uniq("w-induk");
        for e in [
            env("uji.rekam", &ok, "user_perm@example.com", 60),
            env("uji.gagal", &bad, "Administrator", 60),
            env("uji.bertingkat", &parent, "Administrator", 60),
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
            ["call n=1 user=user_perm@example.com none=true job=uji.rekam"]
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
            "keluar dari registri"
        );
        clean(&sq).await;
    }

    /// Reaper di worker (DEV-47): lease kedaluwarsa diantre ulang lalu dijalankan; sesudah `job_max_attempts`
    /// percobaan ditinggalkan -> failed + Error Log AbandonedJobError.
    #[tokio::test]
    async fn worker_reaper_antre_ulang_dan_abandon() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS tidak diset, dilewati");
            return;
        };
        let now = now_ms(state.clock.as_ref());
        let again = uniq("r-ulang");
        let mut e_again = env("uji.rekam", &again, "Administrator", 60);
        e_again.queue = QueueName::Long;
        push(&state, &site, &e_again).await;
        // Worker lain mati sesudah mengambil job (lease 1 ms sudah lewat).
        let d = sq
            .dequeue(&[QueueName::Long], now - 10, 1, "mati", "w-mati")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d.attempts, 1);
        let gone = uniq("r-abandon");
        push(&state, &site, &env("uji.rekam", &gone, "Administrator", 60)).await;
        for attempt in 1..=DEFAULT_MAX_ATTEMPTS {
            // `gone` (antrean default) diambil lalu ditinggalkan berulang; `again` (long) hanya diantre ulang reaper.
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
        assert_eq!(logged[0].0, "uji.rekam");
        assert!(logged[0].1.contains("AbandonedJobError"), "{logged:?}");
        let r = sq
            .record(&JobId(format!("karat.localhost||{gone}")))
            .await
            .unwrap();
        assert_eq!(r.status, Some(JobStatus::Failed));
        clean(&sq).await;
    }

    /// Direktori sementara per uji, dihapus saat drop.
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

    /// Tunggu sampai `tag` mencatat `what` (paling lama 20 detik).
    async fn wait_seen(tag: &str, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !seen(tag).iter().any(|w| w == what) {
            assert!(Instant::now() < deadline, "{tag}: {what} tidak tercatat");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Dorong `e` lalu pegang lease-nya seperti worker (`dequeue` bertoken).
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

    /// G2A-2 (K-M5-34): jalur ulang deadlock menjalankan item siap percobaan yang gagal sebelum `Ctx` dibuang:
    /// `after_rollback` (`database.py:Database.rollback` 1260-1279) serta `Job` dan `Fs` dari commit tengah yang
    /// sudah ter-commit. Sebelum perbaikan ketiga berkas tetap ada dan callback tidak pernah berjalan.
    #[tokio::test]
    async fn ulang_deadlock_menjalankan_after_rollback_dan_commit_tengah() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS tidak diset, dilewati");
            return;
        };
        let t = uniq("g2a2");
        let dir = TempDir::new(&t);
        let files = ["commit-job.txt", "commit-fs.txt", "rollback.txt"].map(|f| dir.touch(f));
        let mut e = env("uji.ulang_dengan_efek", &t, "Administrator", 60);
        e.kwargs
            .insert("dir".into(), json!(dir.0.to_string_lossy()));
        let rec = RecLog::default();
        let out = execute::execute(&state, site.clone(), &e, &rec, fast()).await;
        assert_eq!(out.outcome, Outcome::Finished);
        assert_eq!(out.retries, 1);
        for f in &files {
            assert!(!f.exists(), "{} masih ada", f.display());
        }
        assert!(rec.0.lock().unwrap().is_empty());
        clean(&sq).await;
    }

    /// G2A-1 (K-M5-34): antrean after-commit commit terakhir job berjalan sebelum ack. Saat callback after-commit
    /// berjalan, anak `enqueue_after_commit` sudah antre dan induk masih `started` dengan lease; worker yang diabort
    /// di situ (grace habis, proses mati) meninggalkan job `started` yang diantre ulang reaper (at-least-once, DEV-47).
    /// Sebelum perbaikan induk sudah `finished` (ack lebih dulu) sehingga efek yang terputus hilang permanen.
    #[tokio::test]
    async fn worker_abort_saat_after_commit_belum_ack() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS tidak diset, dilewati");
            return;
        };
        let t = uniq("g2a1-ack");
        let e = env("uji.after_commit_macet", &t, "Administrator", 60);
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
        wait_seen(&t, "callback mulai").await;
        assert_eq!(sq.status(&e.id).await.unwrap(), Some(JobStatus::Started));
        assert_eq!(
            sq.len(QueueName::Default).await.unwrap(),
            1,
            "anak sudah didorong sebelum ack"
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

    /// G2A-1 (K-M5-34, `delete_bulk`): di `Ctx` job callback `frappe.db.after_commit` berjalan di setiap commit
    /// tengah, jadi worker yang diabort sesudah dua dokumen ter-commit tidak meninggalkan berkas keduanya di disk
    /// (yatim: ulangan reaper tidak memanggil `on_trash` atas nama yang sudah terhapus). Sebelum perbaikan callback
    /// ditunda ke akhir job dan hilang bersama task.
    #[tokio::test]
    async fn worker_abort_commit_tengah_tidak_meninggalkan_berkas() {
        let _g = SERIAL.lock().await;
        let Some((state, site, sq)) = setup().await else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS tidak diset, dilewati");
            return;
        };
        let t = uniq("g2a1-berkas");
        let dir = TempDir::new(&t);
        let files: Vec<PathBuf> = (0..3)
            .map(|i| dir.touch(&format!("berkas-{i}.txt")))
            .collect();
        let mut e = env("uji.hapus_bertahap", &t, "Administrator", 60);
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
            "berkas dokumen ter-commit tertinggal"
        );
        assert!(files[2].exists());
        assert_eq!(sq.status(&e.id).await.unwrap(), Some(JobStatus::Started));
        clean(&sq).await;
    }
}
