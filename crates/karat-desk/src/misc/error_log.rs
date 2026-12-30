//! Endpoints and bridges for Error Log and global search (M5 S9, M5-D16, FR-JOB-1, FR-JOB-2):
//!
//! - `frappe.core.doctype.error_log.error_log.clear_error_logs` (`only_for("System Manager")`, then
//!   `frappe.db.truncate("Error Log")` = `sql_ddl`: commit first, then `TRUNCATE` without a commit after it);
//! - `frappe.core.doctype.error_log.error_log.get_fingerprint_stats(fingerprint: str)`
//!   (`has_permission("Error Log", throw=True)`, summary and 30-day timeline, `@http_cache(max_age=300)`:
//!   `Cache-Control: private,max-age=300` only for a GET whose path contains the method name);
//! - Error Log snapshots for 5xx: `karat_http::pipeline::register_error_snapshot` is set to
//!   [`karat_doc::error_log::log_error_snapshot`] (`karat-doc` depends on `karat-http`);
//! - the job handlers `frappe.utils.global_search.sync_global_search` (scheduled job, scheduled by S20) and
//!   `frappe.utils.global_search.rebuild_for_doctype` (enqueued by Customize Form, S16).

use axum::http::{HeaderValue, header};
use karat_core::{BoxFuture, Ctx, FrappeError, Value};
use karat_http::registry::{Args, JobSpec, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::check::HasPerm;
use serde_json::{Map, Value as Json, json};

/// Dotted paths of the Error Log methods.
const CLEAR_ERROR_LOGS: &str = "frappe.core.doctype.error_log.error_log.clear_error_logs";
const GET_FINGERPRINT_STATS: &str = "frappe.core.doctype.error_log.error_log.get_fingerprint_stats";

/// Dotted paths of the global search jobs.
pub const SYNC_GLOBAL_SEARCH: &str = "frappe.utils.global_search.sync_global_search";
pub const REBUILD_FOR_DOCTYPE: &str = "frappe.utils.global_search.rebuild_for_doctype";

/// `Cache-Control` of `@http_cache(max_age=5 * 60)` (not `public`).
const FINGERPRINT_CACHE_CONTROL: &str = "private,max-age=300";

/// `@frappe.whitelist() def clear_error_logs()`.
fn clear_error_logs<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        // `frappe/database/database.py:Database.truncate` -> `sql_ddl`: `self.commit()` (after-commit callbacks run
        // too), then the DDL (M5-D10 b: all DDL goes through the one `karat_db::schema::sql_ddl`, which also opens the
        // transaction again after the DDL, like mysqlclient with `autocommit=False`).
        karat_db::schema::sql_ddl(ctx, "truncate `tabError Log`").await?;
        Ok(None)
    })
}

/// Row values as response JSON (`datetime`/`date` -> `str()` text, same as `frappe.as_json`).
fn cell(row: &karat_db::Row, key: &str) -> Json {
    row.get(key).map_or(Json::Null, Value::to_json)
}

/// `@frappe.whitelist() @http_cache(max_age=5 * 60) def get_fingerprint_stats(fingerprint: str) -> dict`.
fn get_fingerprint_stats<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let fingerprint = args.str("fingerprint").unwrap_or_default().to_owned();
        karat_perm::errors::has_permission_or_throw(ctx, HasPerm::new("Error Log", "read")).await?;
        let fp = [Value::from(fingerprint.as_str())];
        let summary = karat_db::sql(
            &mut ctx.db,
            "SELECT COUNT(*) `count`,MIN(`creation`) `first_seen`,MAX(`creation`) `last_seen` \
             FROM `tabError Log` WHERE `fingerprint`=?",
            &fp,
        )
        .await?;
        let timeline = karat_db::sql(
            &mut ctx.db,
            "SELECT DATE(`creation`) `day`,COUNT(*) `count` FROM `tabError Log` WHERE `fingerprint`=? \
             AND `creation`>=NOW()-INTERVAL 30 DAY GROUP BY DATE(`creation`) ORDER BY DATE(`creation`)",
            &fp,
        )
        .await?;
        let row = summary.first().cloned().unwrap_or_default();
        // `summary.count or 0`.
        let count = match row.get("count") {
            Some(v) if karat_doc::pyval::truthy(v) => v.to_json(),
            _ => Json::from(0),
        };
        let timeline: Vec<Json> = timeline
            .iter()
            .map(|r| {
                let mut m = Map::new();
                m.insert("day".into(), cell(r, "day"));
                m.insert("count".into(), cell(r, "count"));
                Json::Object(m)
            })
            .collect();
        let out = json!({
            "count": count,
            "first_seen": cell(&row, "first_seen"),
            "last_seen": cell(&row, "last_seen"),
            "timeline": timeline,
        });
        // `http_cache`: only GET, and only when the path contains the qualified function name.
        if ctx.request.method == "GET" && ctx.request.path.contains(GET_FINGERPRINT_STATS) {
            ctx.response_headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(FINGERPRINT_CACHE_CONTROL),
            );
        }
        Ok(Some(out))
    })
}

/// Snapshot Error Log 5xx (`app.py:handle_exception` -> `log_error_snapshot`).
fn error_snapshot<'a>(ctx: &'a mut Ctx, err: &'a FrappeError) -> BoxFuture<'a, ()> {
    Box::pin(karat_doc::error_log::log_error_snapshot(ctx, err))
}

/// Job `sync_global_search()` (no arguments; `frappe.get_attr(method)(**kwargs)` with empty kwargs).
fn sync_global_search_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        karat_doc::global_search::sync_global_search(ctx).await?;
        Ok(None)
    })
}

/// Job `rebuild_for_doctype(doctype)`; missing argument -> the CPython `TypeError`, as in upstream's `execute_job`.
fn rebuild_for_doctype_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let Some(doctype) = kwargs.get("doctype") else {
            return Err(FrappeError::new(
                karat_core::ExcType::TypeError,
                "rebuild_for_doctype() missing 1 required positional argument: 'doctype'",
            ));
        };
        let doctype = karat_core::pystr::truthy(doctype)
            .then(|| doctype.as_str().map(str::to_owned))
            .flatten()
            .unwrap_or_default();
        karat_doc::global_search::rebuild_for_doctype(ctx, &doctype).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(CLEAR_ERROR_LOGS, clear_error_logs));
    reg.method(
        MethodSpec::new(GET_FINGERPRINT_STATS, get_fingerprint_stats)
            .params(&[Param::required("fingerprint", ParamType::Str)]),
    );
    reg.job(JobSpec::new(SYNC_GLOBAL_SEARCH, sync_global_search_job));
    reg.job(JobSpec::new(REBUILD_FOR_DOCTYPE, rebuild_for_doctype_job));
    karat_http::pipeline::register_error_snapshot(error_snapshot);
}
