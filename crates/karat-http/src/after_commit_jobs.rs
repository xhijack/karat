//! Lengan [`AfterCommit::Enqueue`](karat_core::after_commit::AfterCommit::Enqueue) runner after-commit (M5-D1 a):
//! `frappe.enqueue(..., enqueue_after_commit=True)` (`utils/background_jobs.py:enqueue` langkah 13) mendorong job ke
//! antrean tepat sesudah commit (`frappe.db.after_commit.add(enqueue_call)`), tanpa cek dedup/ukuran antrean ulang.
//!
//! Badan S5 (gelombang 1; antrean Redis S10): envelope didorong ke [`JobQueue`] di `ctx.ext` (dipasang
//! [`crate::bridge::install`] dari [`crate::Registry::job_queue`]), lalu [`JobQueue::after_push`] memberi antrean
//! kesempatan menjalankan job in-process (antrean Inline `KARAT_JOBS_BACKEND=inline`, perilaku DEV-29; antrean Redis:
//! no-op, worker yang menjalankan). Kegagalan dicatat, tidak dilempar, seperti callback after-commit lain
//! (`database.py:run_after_transaction_callbacks`), termasuk Error Log deferred "Failed to run after transaction
//! callback" ([`crate::after_commit::callback_failed`], G2A-3).
//!
//! Juga pembangun `Ctx` job tanpa request ([`job_ctx_for`], padanan `execute_job` 179-261: `frappe.init(site,
//! is_job=True)`, `frappe.connect()`, `frappe.set_user(user)`, `frappe.local.job`) beserta pewarisan jembatan
//! ([`inherit_bridges`]), dipakai antrean Inline `karat-jobs`.

use crate::bridge::{AuthEvents, MethodCaller, PermBridge, RealtimeSink};
use crate::state::ServerPaths;
use karat_core::after_commit::AfterCommitFlush;
use karat_core::jobs::{JobEnvelope, JobInfo, JobQueue};
use karat_core::{Ctx, RequestHead};
use std::sync::Arc;

/// Dorong `env` ke antrean site `ctx` (dipanggil runner [`crate::after_commit`] saat item menjadi siap), lalu
/// [`JobQueue::after_push`].
pub async fn push_after_commit(ctx: &mut Ctx, env: JobEnvelope) {
    let queue = ctx.ext.get::<Arc<dyn JobQueue>>().cloned();
    let Some(queue) = queue else {
        tracing::error!(
            method = %env.method,
            job_id = %env.id,
            "enqueue_after_commit tanpa JobQueue terpasang; job dibuang"
        );
        return;
    };
    let method = env.method.clone();
    if let Err(e) = queue.push(&ctx.site, env).await {
        // `database.py:run_after_transaction_callbacks`: `enqueue_call` yang gagal -> `frappe.log_error("Failed to run
        // after transaction callback", defer_insert=True)`, callback berikutnya tetap jalan (G2A-3, K-M5-34).
        tracing::error!(method = %method, error = %e, "dorong job enqueue_after_commit gagal");
        crate::after_commit::callback_failed(ctx, &e).await;
        return;
    }
    queue.after_push(ctx).await;
}

/// Salin `v` bertipe `T` dari `from.ext` ke `to.ext` bila ada.
fn copy_ext<T: Clone + Send + Sync + 'static>(from: &Ctx, to: &mut Ctx) {
    if let Some(v) = from.ext.get::<T>() {
        to.ext.insert(v.clone());
    }
}

/// Wariskan jembatan `from` ke `to`: semua yang dipasang [`crate::bridge::install`] (PermBridge, AuthEvents,
/// RealtimeSink, AfterCommitFlush, JobQueue), `api::Dispatcher::install` (MethodCaller, Dispatcher), dan
/// `ServerPaths` pipeline. Padanan `Ctx` job berjembatan di `after_commit::run_ready_in` untuk pemanggil yang tidak
/// memegang `AppState` (antrean Inline). Jembatan baru di `bridge::install` wajib ditambahkan di sini juga
/// (dijaga uji `inherit_bridges_menyalin_semua_jembatan`).
pub fn inherit_bridges(from: &Ctx, to: &mut Ctx) {
    copy_ext::<Arc<dyn PermBridge>>(from, to);
    copy_ext::<Arc<dyn AuthEvents>>(from, to);
    copy_ext::<Arc<dyn RealtimeSink>>(from, to);
    copy_ext::<Arc<dyn AfterCommitFlush>>(from, to);
    copy_ext::<Arc<dyn JobQueue>>(from, to);
    copy_ext::<Arc<dyn MethodCaller>>(from, to);
    copy_ext::<Arc<crate::api::Dispatcher>>(from, to);
    copy_ext::<Arc<ServerPaths>>(from, to);
}

/// Pasang jembatan pipeline ke `Ctx` latar yang dibangun di luar siklus request (`karat_cli::SiteRunner`, worker
/// S10): `ServerPaths`, [`crate::bridge::install`], dan `api::Dispatcher::install`, sama dengan `pipeline.rs` dan
/// `after_commit::run_ready_in`.
pub fn install_background(state: &crate::AppState, ctx: &mut Ctx) {
    ctx.ext.insert(state.paths.clone());
    crate::bridge::install(&state.registry, ctx);
    crate::api::Dispatcher::install(state, ctx);
}

/// `Ctx` job untuk `env` (port bagian awal `execute_job`): site, jam, dan System Settings dari `parent`; user =
/// peng-enqueue (`frappe.set_user(user)`), `user_type` disalin dari `parent` bila user sama (selain itu `None`, dibaca
/// pelaksana dari DB); jembatan diwarisi ([`inherit_bridges`]); lalu [`as_job_ctx`].
pub fn job_ctx_for(parent: &Ctx, env: &JobEnvelope) -> Ctx {
    let mut job = Ctx::new(
        parent.site.clone(),
        RequestHead::none(),
        parent.clock.clone(),
        parent.system_settings.clone(),
    );
    let user_type = if env.user == parent.user {
        parent.user_type.clone()
    } else {
        None
    };
    job.set_user(env.user.clone(), user_type);
    inherit_bridges(parent, &mut job);
    // Job Inline in-process dari request mode maintenance baca-saja tetap baca-saja (S21); worker Redis membangun
    // `parent` sendiri tanpa mode itu, seperti `execute_job` RQ.
    crate::pipeline::inherit_read_only(parent, &mut job);
    as_job_ctx(&mut job, env);
    job
}

/// Jadikan `job` (`Ctx` baru, mis. buatan runner `after_commit::run_ready`) `Ctx` job `env` seperti `execute_job`:
/// request `None` ([`RequestHead::none`]: `frappe.request` tidak ada), `form_dict` kosong, IP kosong, bahasa
/// `conf.lang or "en"` (`frappe.init`; bahasa user job M7, S-MISC-05), dan `frappe.local.job` ([`JobInfo`], dibaca
/// `Ctx::job`). User tidak diubah.
pub fn as_job_ctx(job: &mut Ctx, env: &JobEnvelope) {
    job.request = RequestHead::none();
    job.form_dict.clear();
    job.request_ip = None;
    job.lang = job
        .site
        .config
        .str("lang")
        .filter(|s| !s.is_empty())
        .unwrap_or("en")
        .to_owned();
    job.ext.insert(JobInfo {
        id: env.id.clone(),
        site: env.site.clone(),
        method: env.method.clone(),
        job_name: env.job_name.clone(),
        queue: env.queue,
        kwargs: env.kwargs.clone(),
        user: env.user.clone(),
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::registry::{Registry, WebMatch};
    use crate::{AppConfig, AppState};
    use karat_core::jobs::{EnqueueRequest, JobId, QueueName};
    use karat_core::{BoxFuture, FrappeError, FrappeResult, Site};
    use serde_json::Map;
    use std::sync::Mutex;

    fn ctx(user: &str) -> Ctx {
        // Pool lazy tidak pernah tersambung dalam uji ini.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        let mut c = Ctx::new(
            site,
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        );
        c.set_user(user, Some("System User".into()));
        c
    }

    struct Guest;
    impl crate::SessionLayer for Guest {
        fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn web_any<'a>(
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
        Box::pin(async move { Err(ctx.not_implemented("uji")) })
    }

    /// Antrean uji: mencatat push dan panggilan `after_push`.
    #[derive(Default)]
    struct Rec {
        pushed: Mutex<Vec<String>>,
        after: Mutex<usize>,
        fail_push: bool,
    }

    impl JobQueue for Rec {
        fn enqueue<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _req: EnqueueRequest,
        ) -> BoxFuture<'a, FrappeResult<Option<JobId>>> {
            Box::pin(async { Ok(None) })
        }
        fn push<'a>(
            &'a self,
            _site: &'a Site,
            env: JobEnvelope,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async move {
                if self.fail_push {
                    return Err(FrappeError::internal("redis mati"));
                }
                self.pushed.lock().unwrap().push(env.method);
                Ok(())
            })
        }
        fn after_push<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, ()> {
            *self.after.lock().unwrap() += 1;
            Box::pin(async {})
        }
    }

    fn env(user: &str) -> JobEnvelope {
        let mut kwargs = Map::new();
        kwargs.insert("doctype".into(), serde_json::json!("KT Simple"));
        JobEnvelope {
            id: JobId("test.localhost||x".into()),
            site: "test.localhost".into(),
            method: "frappe.x.job".into(),
            queue: QueueName::Short,
            timeout: 300,
            event: None,
            job_name: Some("frappe.x.job".into()),
            is_async: true,
            at_front: false,
            user: user.into(),
            kwargs,
        }
    }

    /// Jembatan pipeline (`bridge::install`, `Dispatcher::install`, `ServerPaths`) diwarisi utuh oleh `Ctx` job;
    /// jembatan baru di `install` tanpa baris di `inherit_bridges` menggagalkan uji ini.
    #[tokio::test]
    async fn inherit_bridges_menyalin_semua_jembatan() {
        let mut reg = Registry::new();
        reg.session_layer(Arc::new(Guest));
        reg.web(WebMatch::Any, web_any);
        reg.realtime_sink(crate::after_commit::discard_sink());
        reg.job_queue(Arc::new(Rec::default()));
        let state = AppState::new(AppConfig::default(), reg).unwrap();
        let mut parent = ctx("Administrator");
        install_background(&state, &mut parent);
        let job = job_ctx_for(&parent, &env("Administrator"));
        // Satu tambahan di Ctx job: JobInfo.
        assert_eq!(
            format!("{:?}", job.ext),
            format!("RequestExt {{ len: {} }}", parent_len(&parent) + 1)
        );
        assert!(job.ext.get::<Arc<dyn JobQueue>>().is_some());
        assert!(job.ext.get::<Arc<dyn MethodCaller>>().is_some());
        assert!(job.ext.get::<Arc<ServerPaths>>().is_some());
        assert!(job.ext.get::<Arc<dyn AfterCommitFlush>>().is_some());
    }

    fn parent_len(c: &Ctx) -> usize {
        let s = format!("{:?}", c.ext);
        s.trim_start_matches("RequestExt { len: ")
            .trim_end_matches(" }")
            .parse()
            .unwrap()
    }

    /// `execute_job`: tanpa request, user peng-enqueue (`user_type` hanya disalin bila user sama), `frappe.local.job`.
    #[tokio::test]
    async fn job_ctx_tanpa_request_dan_job_info() {
        let parent = ctx("Administrator");
        let job = job_ctx_for(&parent, &env("Administrator"));
        assert!(job.request.is_none());
        assert!(!parent.request.is_none());
        assert_eq!(job.user, "Administrator");
        assert_eq!(job.user_type.as_deref(), Some("System User"));
        assert!(job.form_dict.is_empty());
        let info = job.job().unwrap();
        assert_eq!(info.method, "frappe.x.job");
        assert_eq!(info.queue, QueueName::Short);
        assert_eq!(info.kwargs["doctype"], "KT Simple");
        assert_eq!(info.id.as_str(), "test.localhost||x");
        // `Ctx` buatan runner (`after_commit::job_ctx` menyalin request, IP, bahasa) dijadikan `Ctx` job.
        let mut runner = crate::after_commit::job_ctx(&parent, "Administrator");
        runner.request_ip = Some("10.0.0.1".into());
        runner.lang = "id".into();
        runner.form_dict.insert("x".into(), serde_json::json!(1));
        as_job_ctx(&mut runner, &env("Administrator"));
        assert!(runner.request.is_none());
        assert!(runner.request_ip.is_none() && runner.form_dict.is_empty());
        assert_eq!(runner.lang, "en");
        assert_eq!(runner.job().unwrap().method, "frappe.x.job");
        let other = job_ctx_for(&parent, &env("user_limited@example.com"));
        assert_eq!(other.user, "user_limited@example.com");
        assert_eq!(other.user_type, None);
        assert!(parent.job().is_none());
    }

    /// `push_after_commit`: dorong lalu `after_push`; tanpa antrean dibuang dengan log; push gagal = tanpa
    /// `after_push`, tidak dilempar.
    #[tokio::test]
    async fn push_after_commit_mendorong_lalu_after_push() {
        let mut c = ctx("Administrator");
        push_after_commit(&mut c, env("Administrator")).await;
        let q = Arc::new(Rec::default());
        c.ext.insert::<Arc<dyn JobQueue>>(q.clone());
        push_after_commit(&mut c, env("Administrator")).await;
        assert_eq!(*q.pushed.lock().unwrap(), ["frappe.x.job"]);
        assert_eq!(*q.after.lock().unwrap(), 1);
        let bad = Arc::new(Rec {
            fail_push: true,
            ..Rec::default()
        });
        c.ext.insert::<Arc<dyn JobQueue>>(bad.clone());
        push_after_commit(&mut c, env("Administrator")).await;
        assert_eq!(*bad.after.lock().unwrap(), 0);
    }
}
