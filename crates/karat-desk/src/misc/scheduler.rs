//! Scheduler and Scheduled Job Type methods (M5 S11, FR-JOB-3, U5 K9, docs/m5/jobs.md 2.4-2.5):
//!
//! - `frappe.utils.scheduler.get_scheduler_status` (`utils/scheduler.py:259-262`): no permission check (every
//!   logged-in user, including Website Users; U5 K9 replicated), `{"status": "inactive"|"active"}` according to
//!   [`is_scheduler_inactive`]; a site whose gate is closed (FR-CLI-12) counts like `maintenance_mode`, here and in
//!   `activate_scheduler`;
//! - `frappe.utils.scheduler.activate_scheduler` (244-255): `frappe.only_for("Administrator")`, `maintenance_mode`
//!   -> `ValidationError`, `enable_scheduler()` if [`is_scheduler_disabled`] (`set_single_value("System Settings",
//!   "enable_scheduler", 1)`), then `update_site_config("pause_scheduler", 0)` if `pause_scheduler`;
//! - `frappe.core.doctype.rq_job.rq_job.get_custom_queues` (`rq_job.py:303-306`): `frappe.has_permission("RQ Job",
//!   throw=True)`, then the keys of `conf.workers`;
//! - `frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event` and `skip_next_execution`
//!   (`scheduled_job_type.py:197-211`): `frappe.only_for("System Manager")`, then the body in
//!   [`karat_doc::scheduled_job_type`];
//! - the job handler `frappe.core.doctype.scheduled_job_type.scheduled_job_type.run_scheduled_job` (214-221).

use karat_core::config::SiteConfig;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, SingleDoc, Value};
use karat_doc::scheduled_job_type as sjt_doc;
use karat_http::registry::{Args, JobSpec, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_http::{GateState, gate_state};
use karat_perm::check::HasPerm;
use serde_json::{Value as Json, json};

/// Dotted method paths.
pub const GET_SCHEDULER_STATUS: &str = "frappe.utils.scheduler.get_scheduler_status";
pub const ACTIVATE_SCHEDULER: &str = "frappe.utils.scheduler.activate_scheduler";
pub const GET_CUSTOM_QUEUES: &str = "frappe.core.doctype.rq_job.rq_job.get_custom_queues";
pub const EXECUTE_EVENT: &str =
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event";
pub const SKIP_NEXT_EXECUTION: &str =
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.skip_next_execution";

/// `is_scheduler_disabled()` (`utils/scheduler.py:170-180`): `conf.disable_scheduler` or `not
/// frappe.get_system_settings("enable_scheduler")` (System Settings cached for this request).
pub fn is_scheduler_disabled(ctx: &Ctx) -> bool {
    scheduler_disabled(&ctx.site.config, &ctx.system_settings)
}

/// `is_scheduler_inactive()` (`utils/scheduler.py:153-167`): `maintenance_mode`, `pause_scheduler`, or
/// [`is_scheduler_disabled`].
pub fn is_scheduler_inactive(ctx: &Ctx) -> bool {
    scheduler_inactive(&ctx.site.config, &ctx.system_settings)
}

/// The body of [`is_scheduler_disabled`] on the site config and System Settings.
pub fn scheduler_disabled(config: &SiteConfig, system_settings: &SingleDoc) -> bool {
    config.truthy("disable_scheduler") || !system_settings.truthy("enable_scheduler")
}

/// The body of [`is_scheduler_inactive`] on the site config and System Settings.
pub fn scheduler_inactive(config: &SiteConfig, system_settings: &SingleDoc) -> bool {
    config.truthy("maintenance_mode")
        || config.truthy("pause_scheduler")
        || scheduler_disabled(config, system_settings)
}

/// `@frappe.whitelist() def get_scheduler_status()`.
fn get_scheduler_status<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let status = if is_scheduler_inactive(ctx) || gate_state(ctx).await? != GateState::Open {
            "inactive"
        } else {
            "active"
        };
        Ok(Some(json!({ "status": status })))
    })
}

/// `@frappe.whitelist() def activate_scheduler()`.
fn activate_scheduler<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["Administrator"], false).await?;
        if ctx.site.config.truthy("maintenance_mode") || gate_state(ctx).await? != GateState::Open {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Scheduler can not be re-enabled when maintenance mode is active.",
            ));
        }
        if is_scheduler_disabled(ctx) {
            // `enable_scheduler()` -> `toggle_scheduler(True)`.
            let site = ctx.site.clone();
            let mut log = Vec::new();
            let mut env = karat_meta::query_env::CtxEnv::new(ctx);
            karat_db::query::dbutil::set_single_value(
                &mut env,
                &site,
                "System Settings",
                &[("enable_scheduler".to_owned(), Value::Int(1))],
                &karat_db::query::dbutil::SetOpts::default(),
                &mut log,
            )
            .await?;
        }
        if ctx.site.config.truthy("pause_scheduler") {
            update_site_config(ctx, "pause_scheduler", Json::from(0)).await?;
        }
        Ok(None)
    })
}

/// `frappe.installer.update_site_config(key, value)` for the site of this request.
async fn update_site_config(ctx: &Ctx, key: &'static str, value: Json) -> FrappeResult<()> {
    let paths = karat_http::ServerPaths::of(ctx).ok_or_else(|| {
        FrappeError::internal("ServerPaths is not installed (update_site_config)")
    })?;
    let site_dir = paths.sites.join(&ctx.site.name);
    // The file lock `locks/site_config.lock` is waited for up to 30 seconds: on a blocking thread.
    karat_http::tasks::blocking(move || {
        karat_core::config::update_site_config(&site_dir, key, value)
    })
    .await?
    .map_err(FrappeError::internal)
}

/// `list((frappe.conf.workers or {}).keys())`: falsy value -> `[]`; dict -> the keys in order; any other truthy
/// value -> `AttributeError` (`'<type>' object has no attribute 'keys'`).
pub fn custom_queues(config: &SiteConfig) -> FrappeResult<Json> {
    let keys = match config.get("workers") {
        None => Vec::new(),
        Some(v) if !karat_core::pystr::truthy(v) => Vec::new(),
        Some(Json::Object(m)) => m.keys().map(|k| Json::String(k.clone())).collect(),
        Some(other) => {
            let tp = karat_doc::pyval::py_type_name(&karat_doc::pyval::from_json(other));
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{tp}' object has no attribute 'keys'"),
            ));
        }
    };
    Ok(Json::Array(keys))
}

/// `@frappe.whitelist() def get_custom_queues()`: `frappe.has_permission("RQ Job", throw=True)`, then
/// [`custom_queues`].
fn get_custom_queues<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::errors::has_permission_or_throw(ctx, HasPerm::new("RQ Job", "read")).await?;
        Ok(Some(custom_queues(&ctx.site.config)?))
    })
}

/// `@frappe.whitelist() def execute_event(doc: str)`.
fn execute_event<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let raw = args.str("doc").unwrap_or_default().to_owned();
        Ok(Some(sjt_doc::execute_event(ctx, &raw).await?))
    })
}

/// `@frappe.whitelist() def skip_next_execution(doc: str)`: `return doc.save()` (the Document is serialized with
/// `__json__` = `as_dict(no_nulls=True)`).
fn skip_next_execution<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let raw = args.str("doc").unwrap_or_default().to_owned();
        let st = sjt_doc::skip_next_execution(ctx, &raw).await?;
        let out = karat_doc::as_dict(&st.doc, &st.metas, karat_doc::AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(out)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(GET_SCHEDULER_STATUS, get_scheduler_status));
    reg.method(MethodSpec::new(ACTIVATE_SCHEDULER, activate_scheduler));
    reg.method(MethodSpec::new(GET_CUSTOM_QUEUES, get_custom_queues));
    reg.method(
        MethodSpec::new(EXECUTE_EVENT, execute_event)
            .params(&[Param::required("doc", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(SKIP_NEXT_EXECUTION, skip_next_execution)
            .params(&[Param::required("doc", ParamType::Str)]),
    );
    reg.job(JobSpec::new(
        sjt_doc::RUN_SCHEDULED_JOB,
        sjt_doc::run_scheduled_job,
    ));
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Rule A9 (K-M5-9) on the failure path (proposal G3-fix-b, review G3 section 4.5): on drop, also when a test
    /// panics before its normal cleanup, the guard deletes all `<prefix>|*` keys in the Redis at `url` (the pattern of
    /// the `Work` guard in `karat-cli/tests/backup_restore.rs`). It uses a new Redis client on its own thread and
    /// runtime: the test client is bound to the test runtime, and that `current_thread` runtime is blocked until this
    /// drop ends.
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

        /// The site config's `redis_cache` Redis (same default as `karat_db::Sites`, `_apply_common_env_overrides`).
        pub(crate) fn for_site(config: &karat_core::SiteConfig, prefix: &str) -> Self {
            Self::new(
                config
                    .str("redis_cache")
                    .unwrap_or("redis://127.0.0.1:13311"),
                prefix,
            )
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

    /// Negative test for A9 (proposal G3-fix-b): a test that panics after writing keys with a random prefix leaves no
    /// keys in the shared Karat Redis when it holds [`A9Keys`]; without the guard the keys stay behind (proof that this
    /// test catches the failure path). The panic happens inside a `current_thread` runtime, same as `#[tokio::test]`.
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
                "karat_test_a9_desk_{}_{}",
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

    fn config(v: Json) -> SiteConfig {
        match v {
            Json::Object(m) => SiteConfig(m),
            _ => SiteConfig::default(),
        }
    }

    /// System Settings with `enable_scheduler` (`None` = no row).
    fn ss(enable_scheduler: Option<&str>) -> SingleDoc {
        let mut ss = SingleDoc::new("System Settings");
        if let Some(v) = enable_scheduler {
            ss.values
                .insert("enable_scheduler".into(), Some(v.to_owned()));
        }
        ss
    }

    /// `is_scheduler_inactive`/`is_scheduler_disabled` (`utils/scheduler.py:153-180`): config values use
    /// Python truthiness (`{}`/`0`/`""` falsy).
    #[test]
    fn scheduler_status_from_config_and_system_settings() {
        let on = ss(Some("1"));
        assert!(!scheduler_disabled(&config(json!({})), &on));
        assert!(!scheduler_inactive(&config(json!({})), &on));
        // Snapshot fixture: enable_scheduler 0 -> inactive (read/jobs/scheduler_status).
        assert!(scheduler_disabled(&config(json!({})), &ss(Some("0"))));
        assert!(scheduler_inactive(&config(json!({})), &ss(Some("0"))));
        assert!(
            scheduler_disabled(&config(json!({})), &ss(None)),
            "missing row = not None"
        );
        for key in ["maintenance_mode", "pause_scheduler"] {
            assert!(scheduler_inactive(&config(json!({ key: 1 })), &on), "{key}");
            assert!(
                !scheduler_disabled(&config(json!({ key: 1 })), &on),
                "{key} is not disabled"
            );
            assert!(
                !scheduler_inactive(&config(json!({ key: 0 })), &on),
                "{key} 0 falsy"
            );
        }
        let c = config(json!({ "disable_scheduler": "yes" }));
        assert!(scheduler_disabled(&c, &on));
        assert!(scheduler_inactive(&c, &on));
        assert!(
            !scheduler_disabled(&config(json!({ "disable_scheduler": {} })), &on),
            "an empty dict is falsy"
        );
    }

    /// `get_custom_queues`: `(frappe.conf.workers or {}).keys()`.
    #[test]
    fn custom_queues_are_workers_keys() {
        assert_eq!(custom_queues(&config(json!({}))).unwrap(), json!([]));
        assert_eq!(
            custom_queues(&config(json!({ "workers": null }))).unwrap(),
            json!([])
        );
        assert_eq!(
            custom_queues(&config(json!({ "workers": [] }))).unwrap(),
            json!([])
        );
        assert_eq!(
            custom_queues(&config(
                json!({ "workers": { "berat": { "timeout": 5000 }, "ringan": {} } })
            ))
            .unwrap(),
            json!(["berat", "ringan"])
        );
        let e = custom_queues(&config(json!({ "workers": ["a"] }))).unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError);
        assert_eq!(e.message, "'list' object has no attribute 'keys'");
        let e = custom_queues(&config(json!({ "workers": "a" }))).unwrap_err();
        assert_eq!(e.message, "'str' object has no attribute 'keys'");
    }

    // --- DB tests (`KARAT_TEST_SITES`; skipped without it). A random cache prefix per test (rule A9). ---

    use karat_core::jobs::{JobEnvelope, JobId, QueueName};
    use karat_core::{Ctx as CoreCtx, Value};
    use karat_http::registry::{JobSpec, Registry, WebMatch};
    use std::sync::Arc;

    /// The Error Log writer of the job worker (same as `karat_cli::worker::DocErrorLog`).
    struct DocErrorLog;

    impl karat_http::jobs_bridge::JobErrorLog for DocErrorLog {
        fn log_error<'a>(
            &'a self,
            ctx: &'a mut CoreCtx,
            title: &'a str,
            err: &'a FrappeError,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(karat_doc::error_log::log_error(ctx, title, err))
        }
    }

    struct GuestSession;

    impl karat_http::SessionLayer for GuestSession {
        fn resume<'a>(&'a self, _ctx: &'a mut CoreCtx) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn web_any<'a>(
        ctx: &'a mut CoreCtx,
    ) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
        Box::pin(async move { Err(ctx.not_implemented("uji")) })
    }

    /// The maintenance path of `run_scheduled_job` through worker execution (`scheduled_job_type.py:run_scheduled_job`
    /// 214-221, `background_jobs.py:execute_job` 362-368; plan S11 done criteria): `InReadOnlyMode` is raised outside
    /// the `try` -> rollback, an Error Log whose `method` is the job path with `background_job` metadata
    /// `scheduled: true`, commit, job `failed`; no SJL and no `last_execution`. The Error Log (MyISAM) is deleted
    /// afterwards.
    #[tokio::test]
    async fn run_scheduled_job_maintenance_via_worker_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let mut reg = Registry::new();
        reg.session_layer(Arc::new(GuestSession));
        reg.web(WebMatch::Any, web_any);
        reg.job(JobSpec::new(
            sjt_doc::RUN_SCHEDULED_JOB,
            sjt_doc::run_scheduled_job,
        ));
        let config = karat_http::AppConfig {
            sites: std::path::PathBuf::from(sites),
            db_max_connections: 4,
            ..karat_http::AppConfig::default()
        };
        let state = karat_http::AppState::new(config, reg).unwrap();
        let base = state.sites.get("karat.localhost").await.unwrap();
        let prefix = format!(
            "karat_test_s11mm_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let _a9 = A9Keys::for_site(&base.config, &prefix);
        let mut conf = base.config.clone();
        conf.0.insert("maintenance_mode".into(), Json::from(1));
        let site = Arc::new(karat_core::Site::new(
            base.name.clone(),
            conf,
            base.pool.clone(),
            karat_core::cache::SiteCache::new(base.cache.backend().clone(), &prefix),
            base.epochs.clone(),
        ));
        let job_id = format!(
            "karat.localhost||scheduled_job||rcqmv46jgm-uji-s11-{}",
            std::process::id()
        );
        let mut kwargs = serde_json::Map::new();
        kwargs.insert("scheduled_job_type".into(), Json::from("rcqmv46jgm"));
        kwargs.insert(
            "job_type".into(),
            Json::from("frappe.model.utils.user_settings.sync_user_settings"),
        );
        let env = JobEnvelope {
            id: JobId(job_id.clone()),
            site: "karat.localhost".into(),
            method: sjt_doc::RUN_SCHEDULED_JOB.into(),
            queue: QueueName::Long,
            timeout: 300,
            event: None,
            job_name: Some(sjt_doc::RUN_SCHEDULED_JOB.into()),
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs,
        };
        let out = karat_jobs::execute::execute(
            &state,
            site.clone(),
            &env,
            &DocErrorLog,
            karat_jobs::execute::ExecOptions::default(),
        )
        .await;
        let karat_jobs::queue::Outcome::Failed(exc) = &out.outcome else {
            panic!("the job is not failed: {:?}", out.outcome)
        };
        assert!(
            exc.contains("Scheduled jobs can't run in maintenance mode."),
            "{exc}"
        );
        assert_eq!(out.retries, 0);

        let ss = karat_db::singles::get_detached(&base, "System Settings")
            .await
            .unwrap();
        let mut ctx = CoreCtx::new(
            base.clone(),
            karat_core::RequestHead::for_test("POST", "/api/method/uji", &[]),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        let cstr =
            |r: &karat_db::Row, k: &str| r.get(k).map(karat_doc::pyval::cstr).unwrap_or_default();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `method`, `error`, `metadata` FROM `tabError Log` WHERE `metadata` LIKE ?",
            &[Value::from(format!("%{job_id}%"))],
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), 1, "one job Error Log");
        let r = &rows[0];
        assert_eq!(
            cstr(r, "method"),
            sjt_doc::RUN_SCHEDULED_JOB,
            "frappe.log_error(title=method_name)"
        );
        let error = cstr(r, "error");
        assert!(error.contains("InReadOnlyMode"), "{error}");
        let meta: Json = serde_json::from_str(&cstr(r, "metadata")).unwrap();
        assert_eq!(meta["type"], "background_job");
        assert_eq!(meta["job_id"], job_id.as_str());
        assert_eq!(meta["job_name"], sjt_doc::RUN_SCHEDULED_JOB);
        assert_eq!(meta["scheduled"], true);
        assert_eq!(
            meta["job_type"], "frappe.model.utils.user_settings.sync_user_settings",
            "{meta}"
        );
        assert_eq!(meta["user"], "Administrator");
        // No SJL and no `last_execution`: the exception is raised before `get_doc(...).execute()`.
        let sjl = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabScheduled Job Log` WHERE `scheduled_job_type`='rcqmv46jgm'",
            &[],
        )
        .await
        .unwrap();
        assert!(sjl.is_empty(), "{sjl:?}");
        let last = karat_db::sql(
            &mut ctx.db,
            "SELECT `last_execution` FROM `tabScheduled Job Type` WHERE `name`='rcqmv46jgm'",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(last[0].get("last_execution"), Some(&Value::Null));
        let name = r.get("name").cloned().unwrap_or(Value::Null);
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabError Log` WHERE `name`=?",
            &[name],
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        // The keys with the job site's random prefix are dropped (rule A9, K-M5-9).
        site.cache.delete_pattern("*").await.unwrap();
    }
}
