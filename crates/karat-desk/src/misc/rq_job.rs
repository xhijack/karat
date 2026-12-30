//! The buttons of the RQ Job form and list (`core/doctype/rq_job/rq_job.py`, K-M7-5). The body is in
//! [`karat_doc::rq_job`]; `get_custom_queues` is in [`super::scheduler`].

use karat_core::{BoxFuture, Ctx};
use karat_http::registry::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};

/// Dotted method paths.
pub const STOP_JOB: &str = "frappe.core.doctype.rq_job.rq_job.stop_job";
pub const REMOVE_FAILED_JOBS: &str = "frappe.core.doctype.rq_job.rq_job.remove_failed_jobs";

/// `@frappe.whitelist() def stop_job(job_id: str)`.
fn stop_job<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_doc::rq_job::stop_job(ctx, args.str("job_id").unwrap_or_default()).await?;
        Ok(None)
    })
}

/// `@frappe.whitelist() def remove_failed_jobs()`.
fn remove_failed_jobs<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_doc::rq_job::remove_failed_jobs(ctx).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(STOP_JOB, stop_job).params(&[Param::required("job_id", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(REMOVE_FAILED_JOBS, remove_failed_jobs));
}
