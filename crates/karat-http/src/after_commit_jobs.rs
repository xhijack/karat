//! The [`AfterCommit::Enqueue`](karat_core::after_commit::AfterCommit::Enqueue) arm of the after-commit runner (M5-D1
//! a): `frappe.enqueue(..., enqueue_after_commit=True)` (`utils/background_jobs.py:enqueue` step 13) pushes the job to
//! the queue right after the commit (`frappe.db.after_commit.add(enqueue_call)`), without checking dedup/queue size
//! again.
//!
//! Body S5 (wave 1; the Redis queue is S10): the envelope is pushed to the [`JobQueue`] in `ctx.ext` (installed by
//! [`crate::bridge::install`] from [`crate::Registry::job_queue`]), then [`JobQueue::after_push`] gives the queue
//! a chance to run the job in-process (the Inline queue `KARAT_JOBS_BACKEND=inline`, behaviour DEV-29; the Redis queue:
//! no-op, the worker runs it). A failure is logged, not thrown, like other after-commit callbacks
//! (`database.py:run_after_transaction_callbacks`), including the deferred Error Log "Failed to run after transaction
//! callback" ([`crate::after_commit::callback_failed`], G2A-3).
//!
//! Also the builder of a job `Ctx` without a request ([`job_ctx_for`], counterpart of `execute_job` 179-261:
//! `frappe.init(site, is_job=True)`, `frappe.connect()`, `frappe.set_user(user)`, `frappe.local.job`) with the bridge
//! inheritance ([`inherit_bridges`]), used by the Inline queue of `karat-jobs`.

use crate::bridge::{AuthEvents, MethodCaller, MigrationGate, PermBridge, RealtimeSink};
use crate::state::ServerPaths;
use karat_core::after_commit::AfterCommitFlush;
use karat_core::jobs::{JobEnvelope, JobInfo, JobQueue};
use karat_core::{Ctx, RequestHead};
use std::sync::Arc;

/// Push `env` to the queue of the site of `ctx` (called by the runner [`crate::after_commit`] when the item becomes
/// ready), then [`JobQueue::after_push`].
pub async fn push_after_commit(ctx: &mut Ctx, env: JobEnvelope) {
    let queue = ctx.ext.get::<Arc<dyn JobQueue>>().cloned();
    let Some(queue) = queue else {
        tracing::error!(
            method = %env.method,
            job_id = %env.id,
            "enqueue_after_commit without an installed JobQueue; job dropped"
        );
        return;
    };
    let method = env.method.clone();
    if let Err(e) = queue.push(&ctx.site, env).await {
        // `database.py:run_after_transaction_callbacks`: an `enqueue_call` that fails ->
        // `frappe.log_error("Failed to run after transaction callback", defer_insert=True)`, the next callbacks still
        // run (G2A-3, K-M5-34).
        tracing::error!(method = %method, error = %e, "enqueue_after_commit job push failed");
        crate::after_commit::callback_failed(ctx, &e).await;
        return;
    }
    queue.after_push(ctx).await;
}

/// Copy the `v` of type `T` from `from.ext` to `to.ext` if present.
fn copy_ext<T: Clone + Send + Sync + 'static>(from: &Ctx, to: &mut Ctx) {
    if let Some(v) = from.ext.get::<T>() {
        to.ext.insert(v.clone());
    }
}

/// Inherit the bridges of `from` into `to`: everything installed by [`crate::bridge::install`] (PermBridge, AuthEvents,
/// RealtimeSink, AfterCommitFlush, JobQueue, MigrationGate), `api::Dispatcher::install` (MethodCaller, Dispatcher), and
/// the pipeline's `ServerPaths`. Counterpart of the job `Ctx` with bridges in `after_commit::run_ready_in` for callers
/// that do not hold an `AppState` (the Inline queue). A new bridge in `bridge::install` must be added here too (guarded
/// by the test `inherit_bridges_copies_every_bridge`).
pub fn inherit_bridges(from: &Ctx, to: &mut Ctx) {
    copy_ext::<Arc<dyn PermBridge>>(from, to);
    copy_ext::<Arc<dyn AuthEvents>>(from, to);
    copy_ext::<Arc<dyn RealtimeSink>>(from, to);
    copy_ext::<Arc<dyn AfterCommitFlush>>(from, to);
    copy_ext::<Arc<dyn JobQueue>>(from, to);
    copy_ext::<Arc<dyn MigrationGate>>(from, to);
    copy_ext::<Arc<dyn MethodCaller>>(from, to);
    copy_ext::<Arc<crate::api::Dispatcher>>(from, to);
    copy_ext::<Arc<ServerPaths>>(from, to);
}

/// Install the pipeline bridges into a background `Ctx` built outside the request cycle (`karat_cli::SiteRunner`,
/// worker S10): `ServerPaths`, [`crate::bridge::install`], and `api::Dispatcher::install`, same as `pipeline.rs` and
/// `after_commit::run_ready_in`.
pub fn install_background(state: &crate::AppState, ctx: &mut Ctx) {
    ctx.ext.insert(state.paths.clone());
    crate::bridge::install(&state.registry, ctx);
    crate::api::Dispatcher::install(state, ctx);
}

/// The job `Ctx` for `env` (port of the first part of `execute_job`): site, clock, and System Settings from `parent`;
/// user = the enqueuer (`frappe.set_user(user)`), `user_type` is copied from `parent` if the user is the same
/// (otherwise `None`, read from the DB by the executor); bridges are inherited ([`inherit_bridges`]); then
/// [`as_job_ctx`].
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
    // An in-process Inline job from a request in read-only maintenance mode stays read-only (S21); the Redis worker
    // builds its own `parent` without that mode, like RQ's `execute_job`.
    crate::pipeline::inherit_read_only(parent, &mut job);
    as_job_ctx(&mut job, env);
    job
}

/// Turn `job` (a new `Ctx`, e.g. made by the runner `after_commit::run_ready`) into the job `Ctx` of `env` like
/// `execute_job`: request `None` ([`RequestHead::none`]: there is no `frappe.request`), empty `form_dict`, empty IP,
/// language `conf.lang or "en"` (`frappe.init`; the language of the job's user is M7, S-MISC-05), and
/// `frappe.local.job` ([`JobInfo`], read by `Ctx::job`). The user is not changed.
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
        // The lazy pool never connects in this test.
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

    /// Test queue: records the pushes and the `after_push` calls.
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
                    return Err(FrappeError::internal("redis is down"));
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

    struct Closed;
    impl MigrationGate for Closed {
        fn check<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
        ) -> BoxFuture<'a, karat_core::FrappeResult<crate::GateState>> {
            Box::pin(async { Ok(crate::GateState::Held) })
        }
        fn state<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
        ) -> BoxFuture<'a, Arc<karat_core::patch_state::MigrationState>> {
            Box::pin(async { Arc::default() })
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
            max_attempts: None,
            kwargs,
        }
    }

    /// The pipeline bridges (`bridge::install`, `Dispatcher::install`, `ServerPaths`) are inherited completely by the
    /// job `Ctx`; a new bridge in `install` without a line in `inherit_bridges` fails this test.
    #[tokio::test]
    async fn inherit_bridges_copies_every_bridge() {
        let mut reg = Registry::new();
        reg.session_layer(Arc::new(Guest));
        reg.web(WebMatch::Any, web_any);
        reg.realtime_sink(crate::after_commit::discard_sink());
        reg.job_queue(Arc::new(Rec::default()));
        reg.migration_gate(Arc::new(Closed));
        let state = AppState::new(AppConfig::default(), reg).unwrap();
        let mut parent = ctx("Administrator");
        install_background(&state, &mut parent);
        let job = job_ctx_for(&parent, &env("Administrator"));
        // One addition in the job Ctx: JobInfo.
        assert_eq!(
            format!("{:?}", job.ext),
            format!("RequestExt {{ len: {} }}", parent_len(&parent) + 1)
        );
        assert!(job.ext.get::<Arc<dyn JobQueue>>().is_some());
        assert!(job.ext.get::<Arc<dyn MethodCaller>>().is_some());
        assert!(job.ext.get::<Arc<ServerPaths>>().is_some());
        assert!(job.ext.get::<Arc<dyn AfterCommitFlush>>().is_some());
        assert!(job.ext.get::<Arc<dyn MigrationGate>>().is_some());
    }

    fn parent_len(c: &Ctx) -> usize {
        let s = format!("{:?}", c.ext);
        s.trim_start_matches("RequestExt { len: ")
            .trim_end_matches(" }")
            .parse()
            .unwrap()
    }

    /// `execute_job`: no request, the enqueuing user (`user_type` is only copied if the user is the same),
    /// `frappe.local.job`.
    #[tokio::test]
    async fn job_ctx_without_request_and_job_info() {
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
        // A `Ctx` made by the runner (`after_commit::job_ctx` copies the request, IP, language) is turned into a job
        // `Ctx`.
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

    /// `push_after_commit`: push, then `after_push`; without a queue it is dropped with a log; a failed push = no
    /// `after_push`, not thrown.
    #[tokio::test]
    async fn push_after_commit_pushes_then_after_push() {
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
