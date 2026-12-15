//! Method scheduler dan Scheduled Job Type (M5 S11, FR-JOB-3, U5 K9, docs/m5/jobs.md 2.4-2.5):
//!
//! - `frappe.utils.scheduler.get_scheduler_status` (`utils/scheduler.py:259-262`): tanpa cek izin (semua user login,
//!   termasuk Website User; U5 K9 ditiru), `{"status": "inactive"|"active"}` menurut [`is_scheduler_inactive`];
//! - `frappe.utils.scheduler.activate_scheduler` (244-255): `frappe.only_for("Administrator")`, `maintenance_mode` ->
//!   `ValidationError`, `enable_scheduler()` bila [`is_scheduler_disabled`] (`set_single_value("System Settings",
//!   "enable_scheduler", 1)`), lalu `update_site_config("pause_scheduler", 0)` bila `pause_scheduler`;
//! - `frappe.core.doctype.rq_job.rq_job.get_custom_queues` (`rq_job.py:303-306`): `frappe.has_permission("RQ Job",
//!   throw=True)` lalu kunci `conf.workers`;
//! - `frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event` dan `skip_next_execution`
//!   (`scheduled_job_type.py:197-211`): `frappe.only_for("System Manager")` lalu badan di
//!   [`karat_doc::scheduled_job_type`];
//! - handler job `frappe.core.doctype.scheduled_job_type.scheduled_job_type.run_scheduled_job` (214-221).

use karat_core::config::SiteConfig;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, SingleDoc, Value};
use karat_doc::scheduled_job_type as sjt_doc;
use karat_http::registry::{Args, JobSpec, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::check::HasPerm;
use serde_json::{Value as Json, json};

/// Path bertitik method.
pub const GET_SCHEDULER_STATUS: &str = "frappe.utils.scheduler.get_scheduler_status";
pub const ACTIVATE_SCHEDULER: &str = "frappe.utils.scheduler.activate_scheduler";
pub const GET_CUSTOM_QUEUES: &str = "frappe.core.doctype.rq_job.rq_job.get_custom_queues";
pub const EXECUTE_EVENT: &str =
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event";
pub const SKIP_NEXT_EXECUTION: &str =
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.skip_next_execution";

/// `is_scheduler_disabled()` (`utils/scheduler.py:170-180`): `conf.disable_scheduler` atau `not
/// frappe.get_system_settings("enable_scheduler")` (System Settings ter-cache request ini).
pub fn is_scheduler_disabled(ctx: &Ctx) -> bool {
    scheduler_disabled(&ctx.site.config, &ctx.system_settings)
}

/// `is_scheduler_inactive()` (`utils/scheduler.py:153-167`): `maintenance_mode`, `pause_scheduler`, atau
/// [`is_scheduler_disabled`].
pub fn is_scheduler_inactive(ctx: &Ctx) -> bool {
    scheduler_inactive(&ctx.site.config, &ctx.system_settings)
}

/// Badan [`is_scheduler_disabled`] atas config site dan System Settings.
pub fn scheduler_disabled(config: &SiteConfig, system_settings: &SingleDoc) -> bool {
    config.truthy("disable_scheduler") || !system_settings.truthy("enable_scheduler")
}

/// Badan [`is_scheduler_inactive`] atas config site dan System Settings.
pub fn scheduler_inactive(config: &SiteConfig, system_settings: &SingleDoc) -> bool {
    config.truthy("maintenance_mode")
        || config.truthy("pause_scheduler")
        || scheduler_disabled(config, system_settings)
}

/// `@frappe.whitelist() def get_scheduler_status()`.
fn get_scheduler_status<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let status = if is_scheduler_inactive(ctx) {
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
        if ctx.site.config.truthy("maintenance_mode") {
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

/// `frappe.installer.update_site_config(key, value)` untuk site request ini.
async fn update_site_config(ctx: &Ctx, key: &'static str, value: Json) -> FrappeResult<()> {
    let paths = karat_http::ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths tidak terpasang (update_site_config)"))?;
    let site_dir = paths.sites.join(&ctx.site.name);
    // Kunci berkas `locks/site_config.lock` ditunggu sampai 30 detik: di thread blocking.
    karat_http::tasks::blocking(move || {
        karat_core::config::update_site_config(&site_dir, key, value)
    })
    .await?
    .map_err(FrappeError::internal)
}

/// `list((frappe.conf.workers or {}).keys())`: nilai falsy -> `[]`; dict -> key berurutan; nilai truthy lain ->
/// `AttributeError` (`'<type>' object has no attribute 'keys'`).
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

/// `@frappe.whitelist() def get_custom_queues()`: `frappe.has_permission("RQ Job", throw=True)` lalu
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

/// `@frappe.whitelist() def skip_next_execution(doc: str)`: `return doc.save()` (Document diserialkan `__json__` =
/// `as_dict(no_nulls=True)`).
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
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn config(v: Json) -> SiteConfig {
        match v {
            Json::Object(m) => SiteConfig(m),
            _ => SiteConfig::default(),
        }
    }

    /// System Settings dengan `enable_scheduler` (`None` = baris tidak ada).
    fn ss(enable_scheduler: Option<&str>) -> SingleDoc {
        let mut ss = SingleDoc::new("System Settings");
        if let Some(v) = enable_scheduler {
            ss.values
                .insert("enable_scheduler".into(), Some(v.to_owned()));
        }
        ss
    }

    /// `is_scheduler_inactive`/`is_scheduler_disabled` (`utils/scheduler.py:153-180`): nilai config memakai
    /// truthiness Python (`{}`/`0`/`""` falsy).
    #[test]
    fn status_scheduler_dari_config_dan_system_settings() {
        let on = ss(Some("1"));
        assert!(!scheduler_disabled(&config(json!({})), &on));
        assert!(!scheduler_inactive(&config(json!({})), &on));
        // Snapshot fixture: enable_scheduler 0 -> inactive (read/jobs/scheduler_status).
        assert!(scheduler_disabled(&config(json!({})), &ss(Some("0"))));
        assert!(scheduler_inactive(&config(json!({})), &ss(Some("0"))));
        assert!(
            scheduler_disabled(&config(json!({})), &ss(None)),
            "baris tidak ada = not None"
        );
        for key in ["maintenance_mode", "pause_scheduler"] {
            assert!(scheduler_inactive(&config(json!({ key: 1 })), &on), "{key}");
            assert!(
                !scheduler_disabled(&config(json!({ key: 1 })), &on),
                "{key} bukan disabled"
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
            "dict kosong falsy"
        );
    }

    /// `get_custom_queues`: `(frappe.conf.workers or {}).keys()`.
    #[test]
    fn custom_queues_kunci_workers() {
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

    // --- Uji DB (`KARAT_TEST_SITES`; tanpa itu dilewati). Prefix cache acak per uji (aturan A9). ---

    use karat_core::jobs::{JobEnvelope, JobId, QueueName};
    use karat_core::{Ctx as CoreCtx, Value};
    use karat_http::registry::{JobSpec, Registry, WebMatch};
    use std::sync::Arc;

    /// Penulis Error Log job worker (sama dengan `karat_cli::worker::DocErrorLog`).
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

    /// Jalur maintenance `run_scheduled_job` lewat eksekusi worker (`scheduled_job_type.py:run_scheduled_job`
    /// 214-221, `background_jobs.py:execute_job` 362-368; plan S11 syarat selesai): `InReadOnlyMode` dilempar di luar
    /// `try` -> rollback, Error Log ber-`method` path job dengan metadata `background_job` `scheduled: true`,
    /// commit, job `failed`; tanpa SJL dan tanpa `last_execution`. Error Log (MyISAM) dihapus sesudahnya.
    #[tokio::test]
    async fn run_scheduled_job_maintenance_lewat_worker_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES tidak di-set, dilewati");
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
            panic!("job tidak failed: {:?}", out.outcome)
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
        assert_eq!(rows.len(), 1, "satu Error Log job");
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
        // Tanpa SJL dan `last_execution`: exception dilempar sebelum `get_doc(...).execute()`.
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
        // Kunci prefix acak site job dibuang (aturan A9, K-M5-9).
        site.cache.delete_pattern("*").await.unwrap();
    }
}
