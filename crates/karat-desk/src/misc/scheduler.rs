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

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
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
    if ctx.site.config.truthy("disable_scheduler") {
        return true;
    }
    !ctx.system_settings.truthy("enable_scheduler")
}

/// `is_scheduler_inactive()` (`utils/scheduler.py:153-167`): `maintenance_mode`, `pause_scheduler`, atau
/// [`is_scheduler_disabled`].
pub fn is_scheduler_inactive(ctx: &Ctx) -> bool {
    ctx.site.config.truthy("maintenance_mode")
        || ctx.site.config.truthy("pause_scheduler")
        || is_scheduler_disabled(ctx)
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

/// `@frappe.whitelist() def get_custom_queues()`: `list((frappe.conf.workers or {}).keys())`.
fn get_custom_queues<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::errors::has_permission_or_throw(ctx, HasPerm::new("RQ Job", "read")).await?;
        let keys = match ctx.site.config.get("workers") {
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
        Ok(Some(Json::Array(keys)))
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
