//! `frappe.desk.doctype.system_health_report.system_health_report.get_job_status` (K-M6-128): the status of the
//! test job created by [`karat_doc::system_health_report::load_from_db`], called by the form every second until it
//! finishes.

use karat_core::{BoxFuture, Ctx};
use karat_http::registry::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

/// Dotted method path.
pub const GET_JOB_STATUS: &str =
    "frappe.desk.doctype.system_health_report.system_health_report.get_job_status";

/// `@frappe.whitelist() def get_job_status(job_id: str | None = None)`.
fn get_job_status<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let status = karat_doc::system_health_report::get_job_status(ctx, args.str("job_id")).await;
        Ok(status.map(Json::from))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(GET_JOB_STATUS, get_job_status).params(&[Param::with_default(
            "job_id",
            ParamType::Union(&[Atom::Str, Atom::None]),
        )]),
    );
}
