//! The whitelisted timeline I methods (M5 S14, FR-DESK-7, `docs/m5/plan.md` section 3.2 S14), one module per
//! upstream file:
//!
//! - [`assign_to`]: `frappe/desk/form/assign_to.py` (`add`, `add_multiple`, `remove`, `remove_multiple`, `close`) and
//!   `todo.py:new_todo`.
//! - [`follow`]: `frappe/desk/form/document_follow.py` (`update_follow`, `follow_document`, `unfollow_document`).
//! - [`share`]: `frappe/share.py` (`add`, `set_permission`, `get_users`).
//! - [`form_utils`]: `frappe/desk/form/utils.py` (`add_comment`, `update_comment`, `update_comment_publicity`,
//!   `get_next`; M5 S19).
//! - [`tag`]: `frappe/desk/doctype/tag/tag.py` (`add_tag`, `add_tags`, `remove_tag`, `get_tags`, `get_tagged_docs`,
//!   `get_documents_for_tag`, `get_tags_list_for_awesomebar`; M5 S19, DEV-50).
//! - [`like`]: `frappe/desk/like.py` (`toggle_like`; M5 S19).
//!
//! Queue job: `frappe.desk.doctype.notification_log.notification_log.make_notification_logs`
//! ([`karat_doc::notification_log::make_notification_logs`], enqueued by `enqueue_create_notification`).

pub mod assign_to;
pub mod follow;
pub mod form_utils;
pub mod like;
pub mod share;
pub mod tag;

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
    form_utils::register(reg);
    like::register(reg);
    share::register(reg);
    tag::register(reg);
    reg.job(JobSpec::new(MAKE_NOTIFICATION_LOGS, make_notification_logs));
}
