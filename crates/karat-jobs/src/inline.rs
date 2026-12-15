//! Antrean Inline (`KARAT_JOBS_BACKEND=inline`, bawaan sampai peralihan S10 `658f1a7`, kini pilihan dan antrean uji
//! DB; M5-D9 g): padanan `frappe.enqueue`
//! (`utils/background_jobs.py:enqueue`) yang menjalankan job **in-process sesudah commit**, sebelum respons, di
//! transaksi baru per job. Ini perilaku DEV-29 sekarang (runner after-commit M3-D4) untuk pemanggil `ctx.enqueue`:
//!
//! - langkah 1-13 lewat [`karat_core::jobs::run_enqueue`] (dedup, `create_job_id`, `now`, `_check_queue_size`,
//!   `enqueue_after_commit`), sama dengan antrean Redis S10;
//! - setiap job menjadi satu `AfterCommit::Job` di transaksi pemanggil: dijalankan runner `karat-http`
//!   (`after_commit::run_ready`) sesudah commit, FIFO, dengan `Ctx` berjembatan buatan runner yang dijadikan `Ctx` job
//!   (`after_commit_jobs::as_job_ctx`: tanpa request, `frappe.local.job`); commit bila sukses, rollback dan log bila
//!   gagal; antrean after-commit `Ctx` job (realtime, enqueue bertingkat) ditambahkan di belakang antrean runner,
//!   jadi urutan sama dengan worker FIFO upstream. Dibuang saat rollback;
//! - enqueue langsung juga diikat ke commit (DEV-29: upstream mendorong ke Redis sebelum commit dan job tetap jalan
//!   walau request rollback) dan menandai request `flags.commit` supaya GET/QUERY tidak membuangnya (preseden
//!   `update_last_synced_on`, `karat-desk/src/nav/widgets.rs`); hasilnya tetap `Some(job_id)`;
//! - status job: enqueue langsung `queued` sejak enqueue sampai dijalankan (id yang menunggu commit dicatat di `Ctx`
//!   pemanggil, karena upstream sudah menaruhnya di Redis), `started` selama berjalan. `enqueue_after_commit` belum
//!   `queued` sebelum commit (upstream `frappe.db.after_commit.add(enqueue_call)`: belum ada di Redis, jadi `get_job`
//!   dedup tidak melihatnya). Catatan "menunggu commit" terikat ke item `AfterCommit::Job`-nya (G1C-1 review G1,
//!   K-M5-20): dilepas saat item dibuang rollback (`database.py:rollback` -> `after_commit.reset()`) dan saat job mulai
//!   berjalan, sehingga dedup sesudah rollback atau sesudah job selesai di `Ctx` yang sama diterima seperti upstream
//!   (`background_jobs.py:enqueue` 164-180: hanya job `queued`/`started` di Redis yang menahan; job selesai dihapus
//!   lalu di-enqueue ulang). Job selesai/gagal langsung dibuang dari penyimpanan: satu-satunya pembacanya (dedup
//!   `enqueue`, `is_job_enqueued`) memperlakukan `finished`/`failed` sama dengan job yang tidak ada (`job.delete()` lalu
//!   enqueue ulang). Sisa beda waktu (sama dengan antrean Redis S10, runner di akhir request): job `enqueue_after_commit`
//!   yang sudah di-commit tengah handler belum terlihat `queued` sampai runner mendorongnya di akhir request. Daftar RQ
//!   Job tetap M7 (S-QUERY-04);
//! - envelope yang didorong langsung lewat `JobQueue::push` (bukan lewat `run_enqueue`) disimpan dan dijalankan oleh
//!   `after_push` ([`InlineQueue::drain_site`]);
//! - job gagal hanya dicatat `tracing::error!` seperti runner DEV-29 sekarang; Error Log `background_job` (DEV-37
//!   diperluas), retry deadlock, timeout, dan worker at-least-once milik S9/S10.

use karat_core::after_commit::{AfterCommit, Job};
use karat_core::ctx::GUEST;
use karat_core::jobs::{
    EnqueueRequest, JobEnvelope, JobId, JobQueue, JobStatus, QueueName, run_enqueue,
};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// Satu job di penyimpanan Inline.
#[derive(Debug)]
struct Entry {
    /// Envelope untuk job yang didorong langsung (`push`); `None` untuk job `run_enqueue` (dibawa `AfterCommit::Job`).
    env: Option<JobEnvelope>,
    queue: QueueName,
    status: JobStatus,
}

/// Penyimpanan per site (kunci = nama site `frappe.local.site`).
#[derive(Debug, Default)]
struct SiteJobs {
    /// Urutan antre job yang didorong langsung (`at_front` di depan).
    queue: VecDeque<JobId>,
    /// Job `queued`/`started`.
    jobs: HashMap<JobId, Entry>,
    /// Ada drain `push` yang sedang berjalan untuk site ini (proses ini).
    draining: bool,
    /// Jumlah job yang sudah dijalankan (dibaca [`crate::testing::drain`]).
    executed: usize,
}

type State = Arc<Mutex<HashMap<String, SiteJobs>>>;

/// Id job yang di-enqueue langsung oleh `Ctx` ini dan masih menunggu commit atau runner (dedup di dalam satu request),
/// di `ctx.ext`, dengan jumlah item per id. Setiap catatan dimiliki satu [`PendingMark`] yang dibawa item
/// `AfterCommit::Job`-nya (G1C-1): item dibuang rollback = catatan lepas; job mulai berjalan = catatan lepas.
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

/// Satu catatan "menunggu commit" [`InlinePending`]; dilepas saat di-drop (item `AfterCommit::Job` dibuang rollback,
/// atau job mulai berjalan di [`run_job`]).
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

/// Antrean job in-process (lihat dokumen modul). Satu instans per proses, dipasang komposisi lewat
/// `Registry::job_queue` ([`crate::install`]).
#[derive(Debug)]
pub struct InlineQueue {
    specs: HashMap<String, Arc<JobSpec>>,
    site_count: usize,
    state: State,
}

fn lock(state: &State) -> MutexGuard<'_, HashMap<String, SiteJobs>> {
    // Setiap mutasi selesai di dalam satu kunci, jadi isi tetap konsisten walau thread lain panik.
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Tandai job `started` (dibuat bila belum ada: job `run_enqueue` baru tercatat saat mulai).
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

/// Job selesai/gagal: dibuang dari penyimpanan (lihat dokumen modul), hitungan naik.
fn mark_done(state: &State, site: &str, id: &JobId) {
    let mut sites = lock(state);
    let s = sites.entry(site.to_owned()).or_default();
    s.jobs.remove(id);
    s.executed += 1;
}

impl InlineQueue {
    /// Antrean dengan salinan job terdaftar di `reg` (`Registry::jobs`; dipanggil sesudah semua crate fitur
    /// mendaftar) dan `site_count` untuk batas `_check_queue_size` (`_site_count`).
    pub fn from_registry(reg: &Registry, site_count: usize) -> Self {
        Self {
            specs: reg.jobs().map(|s| (s.method.clone(), s.clone())).collect(),
            site_count,
            state: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Jumlah job `queued` site `site` (di antrean `queue`, atau semua) yang sudah tercatat di penyimpanan
    /// (`q.count`).
    pub fn queued(&self, site: &str, queue: Option<QueueName>) -> usize {
        lock(&self.state).get(site).map_or(0, |s| {
            s.jobs
                .values()
                .filter(|e| e.status == JobStatus::Queued)
                .filter(|e| queue.is_none_or(|q| e.queue == q))
                .count()
        })
    }

    /// Jumlah job site `site` yang sudah dijalankan antrean ini.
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

    /// Satu `AfterCommit::Job` per job (lihat dokumen modul); `mark` (enqueue langsung) ikut dibawa item supaya
    /// catatan "menunggu commit" lepas bersama item.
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

    /// Mulai drain `push` site bila belum ada yang berjalan.
    fn try_begin(&self, site: &str) -> bool {
        let mut sites = lock(&self.state);
        let s = sites.entry(site.to_owned()).or_default();
        if s.draining {
            return false;
        }
        s.draining = true;
        true
    }

    /// Selesai drain; `true` bila antrean kosong. Diperiksa di bawah kunci yang sama supaya push yang melihat
    /// `draining` sesaat sebelum dilepas tidak tertinggal.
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

    /// Ambil job `push` antre berikutnya dan tandai `started`.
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

    /// Jalankan semua job yang didorong langsung lewat [`JobQueue::push`] untuk site `parent` sampai kosong, dengan
    /// `parent` sebagai induk `Ctx` job (`after_commit_jobs::job_ctx_for`, jembatan diwarisi). Drain bertingkat dan
    /// drain serentak request lain untuk site yang sama tidak memulai putaran kedua: putaran yang berjalan mengambil
    /// job barunya. Mengembalikan jumlah job yang dijalankan.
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

    /// Satu job `push` (port `execute_job` yang relevan untuk Inline): `Ctx` tanpa request sebagai peng-enqueue,
    /// handler terdaftar, commit bila sukses, rollback dan log bila gagal, lalu antrean after-commit `Ctx` job.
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
                    tracing::error!(method = %env.method, job_id = %env.id, error = %e, "commit job inline gagal");
                }
            }
            Err(err) => {
                tracing::error!(
                    method = %env.method,
                    job_id = %env.id,
                    exc_type = err.exc.name(),
                    error = %err,
                    "job inline gagal"
                );
                if let Err(e) = jctx.db.rollback_and_chain().await {
                    tracing::error!(method = %env.method, error = %e, "rollback job inline gagal");
                }
            }
        }
        karat_http::after_commit::run_ready(&mut jctx, &job_ctx_maker).await;
    }
}

/// Pembangun `Ctx` untuk item `AfterCommit::Job` milik `Ctx` job (runner `after_commit::run_ready`): `Ctx` job
/// runner (`after_commit::job_ctx`) dengan jembatan induk diwarisi.
pub(crate) fn job_ctx_maker(parent: &Ctx, user: &str) -> Ctx {
    let mut j = karat_http::after_commit::job_ctx(parent, user);
    karat_http::after_commit_jobs::inherit_bridges(parent, &mut j);
    j
}

/// Handler job terdaftar atas `jctx` (`frappe.call(method, **kwargs)` di `execute_job`); nilai kembali dibuang
/// (hasil RQ tidak disimpan Inline).
async fn call(
    spec: Option<Arc<JobSpec>>,
    jctx: &mut Ctx,
    method: &str,
    kwargs: Map<String, Json>,
) -> FrappeResult<()> {
    match spec {
        Some(spec) => (spec.handler)(jctx, kwargs).await.map(|_| ()),
        None => Err(unknown_job(method)),
    }
}

/// Badan `AfterCommit::Job` satu job `run_enqueue`: `Ctx` runner dijadikan `Ctx` job, status `started` (catatan
/// "menunggu commit" `mark` dilepas: sejak ini penyimpanan bersama yang mencatatnya), handler, lalu dibuang dari
/// penyimpanan. Commit/rollback dan log galat oleh runner (DEV-29).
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
        tracing::info!(method = %env.method, job_id = %env.id, "job inline selesai");
    }
    result
}

/// Lepas penanda `draining` bila putaran drain berhenti tanpa lewat [`InlineQueue::end`] (panik di handler).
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

/// `User.user_type` peng-enqueue untuk `Ctx` job (`frappe.set_user(user)`; `is_system_user` membaca
/// `get_cached_value("User", user, "user_type")`). Gagal dibaca: tetap `None`, dicatat.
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
        Err(e) => tracing::warn!(user = %user, error = %e, "user_type job tidak terbaca"),
    }
}

/// `frappe.get_attr(method)` untuk method yang tidak didaftarkan lewat `Registry::job` (galat komposisi: setiap
/// pemanggil `ctx.enqueue` mendaftarkan handlernya).
fn unknown_job(method: &str) -> FrappeError {
    FrappeError::new(
        ExcType::ImportError,
        format!("Karat: job {method} tidak terdaftar (Registry::job)"),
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

    /// Simpan envelope sebagai `queued` (`at_front` di depan) untuk [`InlineQueue::drain_site`]. `job_id` yang sudah
    /// antre ditimpa tanpa entri antrean kedua (V1: hash RQ ditimpa).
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
            match self.specs.get(method).cloned() {
                Some(spec) => (spec.handler)(ctx, kwargs).await,
                None => Err(unknown_job(method)),
            }
        })
    }

    /// Enqueue langsung diikat ke commit (DEV-29, lihat dokumen modul) dan request ditandai `flags.commit`; id dicatat
    /// "menunggu commit" untuk dedup (upstream sudah di Redis), lepas bersama item `AfterCommit::Job`-nya.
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

    /// `enqueue_after_commit`: satu `AfterCommit::Job` tanpa catatan "menunggu commit" (G1C-1: upstream
    /// `frappe.db.after_commit.add(enqueue_call)` belum menaruh job di Redis, jadi dedup sebelum commit tidak
    /// melihatnya dan rollback membuangnya).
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

    /// Catatan eksekusi uji: (tag, kejadian). Setiap uji memakai tag sendiri (uji berjalan paralel).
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

    /// Mencatat user, request, dan `frappe.local.job`.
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

    /// Gagal dengan ValidationError.
    fn fail<'a>(
        _ctx: &'a mut Ctx,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            log(&tag_of(&kwargs), "fail".into());
            Err(FrappeError::new(ExcType::ValidationError, "gagal"))
        })
    }

    /// Meng-enqueue job `record` dari dalam job (enqueue bertingkat).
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

    fn ctx(method: &str) -> Ctx {
        // Pool lazy yang tidak pernah tersambung: handler uji tidak menyentuh DB dan commit tanpa transaksi terbuka
        // tidak membuka koneksi.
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

    /// Enqueue langsung dan `enqueue_after_commit` tertunda sampai commit (DEV-29), lalu dijalankan sekali dengan
    /// `Ctx` tanpa request sebagai peng-enqueue; enqueue langsung menandai `flags.commit` dan memberi id job.
    #[tokio::test]
    async fn job_dijalankan_sesudah_commit() {
        let mut c = ctx("GET");
        let q = testing::install(&mut c, &registry());
        let id = c
            .enqueue(req("karat.test.record", "commit", 1))
            .await
            .unwrap();
        assert!(id.is_some());
        assert!(
            c.flags.commit,
            "GET ditandai commit supaya job tidak dibuang"
        );
        let mut r = req("karat.test.record", "commit", 2);
        r.enqueue_after_commit = true;
        assert_eq!(c.enqueue(r).await.unwrap(), None);
        assert!(seen("commit").is_empty());
        assert_eq!(testing::drain(&mut c).await.unwrap(), 0, "belum commit");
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

    /// Rollback membuang job (DEV-29, `enqueue_after_commit`; `database.py:rollback` -> `after_commit.reset()`).
    #[tokio::test]
    async fn rollback_membuang_job() {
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

    /// G1C-1 (review G1, K-M5-20), `enqueue_after_commit` + dedup: belum `queued` sebelum commit (upstream
    /// `background_jobs.py:enqueue` 250-253 menunda `enqueue_call` ke `frappe.db.after_commit`, jadi `get_job` belum
    /// melihatnya), rollback membuangnya, dan enqueue dedup sesudah rollback diterima lalu jalan sekali sesudah commit.
    #[tokio::test]
    async fn dedup_sesudah_rollback_diterima_after_commit() {
        let mut c = ctx("POST");
        let q = testing::install(&mut c, &registry());
        assert_eq!(c.enqueue(dedup_req("g1c1-a", 1, true)).await.unwrap(), None);
        assert_eq!(status(&c, &q).await, None, "belum queued sebelum commit");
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

    /// G1C-1, enqueue langsung + dedup: `queued` sampai dijalankan (upstream sudah di Redis); rollback membuang job
    /// (DEV-29) dan catatan "menunggu commit"-nya, jadi enqueue dedup sesudahnya diterima dan job jalan sekali
    /// (upstream: job pertama tetap di Redis dan jalan sekali, yang kedua ditahan dedup; jumlah eksekusi sama).
    #[tokio::test]
    async fn dedup_sesudah_rollback_diterima_langsung() {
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
            "dedup di dalam request"
        );
        c.db.rollback_and_chain().await.unwrap();
        assert_eq!(status(&c, &q).await, None, "catatan lepas saat rollback");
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

    /// G1C-1: sesudah job selesai, `job_id` yang sama bisa di-enqueue lagi di `Ctx` yang sama (upstream
    /// `background_jobs.py:enqueue` 176-178: job finished/failed dihapus lalu di-enqueue ulang); juga untuk job gagal.
    #[tokio::test]
    async fn sesudah_selesai_job_id_sama_bisa_lagi() {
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
        assert_eq!(status(&c, &q).await, None, "selesai = tidak antre");
        assert!(
            c.enqueue(dedup_req("g1c1-c", 2, false))
                .await
                .unwrap()
                .is_some()
        );
        c.db.commit_and_chain().await.unwrap();
        assert_eq!(testing::drain(&mut c).await.unwrap(), 1);
        // Job gagal juga tidak menahan dedup berikutnya.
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

    /// G1C-1: dua `enqueue_after_commit` + dedup dengan `job_id` sama di satu transaksi keduanya ditunda (dedup
    /// sebelum commit tidak melihat yang pertama), lalu keduanya jalan sesudah commit: upstream memanggil
    /// `enqueue_call` dua kali (RQ `enqueue_job` mendorong id dua kali; apakah worker RQ menjalankannya dua kali
    /// diverifikasi S10 di OE, K-M5-22).
    #[tokio::test]
    async fn dua_after_commit_satu_transaksi_keduanya_ditunda() {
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

    /// Dedup di dalam satu request: job_id yang sama menunggu commit dihitung `queued` (upstream sudah di Redis).
    #[tokio::test]
    async fn dedup_dalam_request() {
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
        // Sesudah dijalankan job tidak lagi antre: enqueue dedup berikutnya diterima.
        let mut r = req("karat.test.record", "dedup", 3);
        r.job_id = Some("chart-last-synced:inline.localhost:x".into());
        r.deduplicate = true;
        assert!(c.enqueue(r).await.unwrap().is_some());
    }

    /// Job gagal hanya dicatat dan tidak menghentikan job berikutnya; method tidak terdaftar = gagal tercatat;
    /// enqueue bertingkat dari dalam job ikut dijalankan pada drain yang sama.
    #[tokio::test]
    async fn gagal_bertingkat_dan_tidak_terdaftar() {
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

    /// `at_front` menaruh job di depan antrean; `push` dengan id yang sama tidak menggandakan entri (V1).
    #[tokio::test]
    async fn at_front_dan_push_id_sama() {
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
        assert_eq!(c.enqueue(probe).await.unwrap(), None, "job a antre: dedup");
        assert_eq!(testing::drain(&mut c).await.unwrap(), 2);
        let s = seen("front");
        assert_eq!(s.len(), 2);
        assert!(s[0].starts_with("record n=2"), "{s:?}");
        assert!(s[1].starts_with("record n=3"), "envelope ditimpa: {s:?}");
    }

    /// `now=True`: handler dijalankan di `Ctx` pemanggil (request tetap ada), tanpa antrean.
    #[tokio::test]
    async fn now_di_ctx_pemanggil() {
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

    /// Tanpa antrean terpasang `drain` gagal bertipe.
    #[tokio::test]
    async fn drain_tanpa_antrean() {
        let mut c = ctx("POST");
        assert!(testing::drain(&mut c).await.is_err());
    }
}
