//! Method whitelisted timeline I (M5 S14, FR-DESK-7, `docs/m5/plan.md` bagian 3.2 S14), satu modul per file upstream:
//!
//! - [`assign_to`]: `frappe/desk/form/assign_to.py` (`add`, `add_multiple`, `remove`, `remove_multiple`, `close`) dan
//!   `todo.py:new_todo`.
//! - [`follow`]: `frappe/desk/form/document_follow.py` (`update_follow`, `follow_document`, `unfollow_document`).
//! - [`share`]: `frappe/share.py` (`add`, `set_permission`, `get_users`).
//!
//! Job antrean: `frappe.desk.doctype.notification_log.notification_log.make_notification_logs`
//! ([`karat_doc::notification_log::make_notification_logs`], di-enqueue `enqueue_create_notification`).

pub mod assign_to;
pub mod follow;
pub mod share;

use karat_core::{BoxFuture, Ctx, FrappeError};
use karat_doc::collab::notification::MAKE_NOTIFICATION_LOGS;
use karat_http::registry::JobSpec;
use serde_json::{Map, Value as Json};

/// Handler job `make_notification_logs(doc, users)`.
fn make_notification_logs<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let (doc, users) = karat_doc::notification_log::job_args(&kwargs)?;
        karat_doc::notification_log::make_notification_logs(ctx, &doc, &users).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut karat_http::Registry) {
    assign_to::register(reg);
    follow::register(reg);
    share::register(reg);
    reg.job(JobSpec::new(MAKE_NOTIFICATION_LOGS, make_notification_logs));
}
