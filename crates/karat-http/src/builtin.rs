//! Built-in methods of the HTTP layer.

use crate::registry::{Args, JobSpec, MethodResult, MethodSpec, Registry};
use karat_core::{BoxFuture, Ctx, FrappeResult};
use serde_json::{Map, Value as Json};

/// `frappe/__init__.py:ping`: `@whitelist(allow_guest=True)`, returns `"pong"` (FR-SITE-4).
fn ping<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async { Ok(Some(Json::String("pong".into()))) })
}

/// [`ping`] as a job (`frappe.enqueue("frappe.ping")` from `system_health_report.py:fetch_background_jobs`).
fn ping_job<'a>(
    _ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async { Ok(Some(Json::String("pong".into()))) })
}

pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new("frappe.ping", ping_job));
    reg.method(MethodSpec::new("frappe.ping", ping).allow_guest());
    // `handler.py` imports `ping` into its globals, so `/api/method/ping` (without a dot) also reaches it.
    reg.alias("ping", "frappe.ping");
}
