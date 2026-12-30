//! Cascading cancel or delete in the queue (M6 s33, K-M6-115), the part of `frappe/desk/form/linked_with.py` with
//! `enqueue_linked_docs_processing`, `process_linked_docs_in_background`, `linked_docs_job_message`, and
//! `notify_linked_docs_processed`. Used by the Cancel ([`super::linked_with`]) and Delete ([`super::linked_docs`])
//! actions for more than [`super::linked_with::MAX_SYNCHRONOUS_LINKED_DOCS`] documents, a truncated list, and a root
//! with `queue_in_background`.

use super::linked_docs::collect_deletion_blockers;
use super::linked_with::{
    Action, collect_cancellation_blockers, is_deferrable, keep_currently_linked,
    process_in_dependency_order,
};
use crate::search::translate::Translator;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::pystr::repr_str;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_http::registry::JobSpec;
use karat_http::{MethodResult, Registry};
use serde_json::{Map, Value as Json, json};

/// Path job.
pub const PROCESS_IN_BACKGROUND: &str =
    "frappe.desk.form.linked_with.process_linked_docs_in_background";

/// `enqueue_linked_docs_processing(docs, action, root_doctype, root_name, ignore, discover)`: `{"queued": True}`. A job
/// on the same root is not enqueued twice.
pub(super) async fn enqueue(
    ctx: &mut Ctx,
    docs: Vec<Json>,
    action: Action,
    root: (Option<&str>, Option<&str>),
    ignore: &Json,
    discover: bool,
) -> MethodResult {
    let mut req = EnqueueRequest::new(PROCESS_IN_BACKGROUND);
    req.queue = QueueName::Long;
    let root = match root {
        (Some(dt), Some(name)) if !dt.is_empty() && !name.is_empty() => {
            req.job_id = Some(job_id(action, dt, name));
            req.deduplicate = true;
            json!([dt, name])
        }
        _ => Json::Null,
    };
    let kwargs = [
        ("docs", Json::Array(docs)),
        ("action", json!(action.as_str())),
        ("root", root),
        ("discover", json!(discover)),
        ("ignore_doctypes_on_cancel_all", ignore.clone()),
    ];
    req.kwargs = kwargs.map(|(k, v)| (k.to_owned(), v)).into_iter().collect();
    ctx.enqueue(req).await?;
    Ok(Some(json!({"queued": true})))
}

/// `"linked_docs_" + sha256(str((action, root_doctype, root_name)))[:16]`.
fn job_id(action: Action, doctype: &str, name: &str) -> String {
    use sha2::Digest;
    let parts = [action.as_str(), doctype, name].map(repr_str).join(", ");
    let digest = sha2::Sha256::digest(format!("({parts})").as_bytes());
    let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("linked_docs_{hex}")
}

/// `process_linked_docs_in_background(docs, action, root, discover, ignore_doctypes_on_cancel_all)`, as the user who
/// enqueued it: all or nothing, root last, then the user is notified in their own language.
fn process<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let user = ctx.user.clone();
        if !user_enabled(ctx, &user).await? {
            return Ok(None);
        }
        let action = match kwargs.get("action").and_then(Json::as_str) {
            Some("cancel") => Action::Cancel,
            _ => Action::Delete,
        };
        // `utils/translations.py:_`: in a job, the language of the job user, not the language of `frappe.init`.
        ctx.lang = crate::boot::get_user_lang(ctx, &user).await?;
        let translator = Translator::load(ctx, "linked document notification").await?;
        let docs = documents(ctx, action, &kwargs).await?;
        let count = docs.len();
        let message_log = ctx.message_log.clone();
        let error = match process_in_dependency_order(ctx, docs, action, None).await {
            Ok(()) => None,
            Err(e)
                if is_deferrable(&e)
                    || matches!(
                        e.exc,
                        ExcType::QueryDeadlockError | ExcType::NotImplementedError
                    ) =>
            {
                // This job has not written anything before this point, so a full rollback equals a rollback to the
                // savepoint `linked_docs_job`, and the after-commit queue of that attempt (e.g. the removal of Dynamic
                // Links) is dropped with it.
                ctx.db.rollback_and_chain().await?;
                ctx.flush_after_commit().await;
                ctx.message_log = message_log;
                if e.exc == ExcType::NotImplementedError {
                    // A DocType that Karat cannot process yet: the user is notified, the cause stays in the Error Log.
                    karat_doc::error_log::log_error(ctx, PROCESS_IN_BACKGROUND, &e).await?;
                }
                Some(e)
            }
            Err(e) => return Err(e),
        };
        let message = job_message(&translator, action, count, error.as_ref());
        notify(ctx, &user, &message).await?;
        Ok(None)
    })
}

/// Job documents in processing order: the enqueued list is refreshed, or searched again without a limit (`discover`),
/// then the root.
async fn documents(
    ctx: &mut Ctx,
    action: Action,
    kwargs: &Map<String, Json>,
) -> FrappeResult<Vec<Map<String, Json>>> {
    let objects = |docs: Vec<Json>| -> Vec<Map<String, Json>> {
        docs.into_iter()
            .filter_map(|d| match d {
                Json::Object(m) => Some(m),
                _ => None,
            })
            .collect()
    };
    let queued = match kwargs.get("docs") {
        Some(Json::Array(docs)) => objects(docs.clone()),
        _ => Vec::new(),
    };
    let Some([Json::String(dt), Json::String(name)]) = kwargs
        .get("root")
        .and_then(Json::as_array)
        .map(Vec::as_slice)
    else {
        return Ok(queued);
    };
    let none = Json::Null;
    let ignore = kwargs.get("ignore_doctypes_on_cancel_all").unwrap_or(&none);
    let mut docs = if !kwargs.get("discover").is_some_and(py::truthy) {
        keep_currently_linked(
            ctx,
            queued,
            action,
            (dt.as_str(), name.as_str()),
            ignore,
            None,
        )
        .await?
        .unwrap_or_default()
    } else if action == Action::Cancel {
        objects(
            collect_cancellation_blockers(ctx, dt, name, ignore, None)
                .await?
                .0,
        )
    } else {
        objects(
            collect_deletion_blockers(ctx, dt, name, None)
                .await?
                .unwrap_or_default(),
        )
    };
    let root = [("doctype", json!(dt)), ("name", json!(name))];
    docs.push(root.map(|(k, v)| (k.to_owned(), v)).into_iter().collect());
    Ok(docs)
}

/// `frappe.db.get_value("User", user, "enabled")`.
async fn user_enabled(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let sql = "SELECT `enabled` FROM `tabUser` WHERE `name` = ?";
    let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(user)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("enabled"))
        .is_some_and(karat_doc::pyval::truthy))
}

/// `linked_docs_job_message(action, count, error)`.
fn job_message(
    translator: &Translator,
    action: Action,
    count: usize,
    error: Option<&FrappeError>,
) -> String {
    let text = match (action, error.is_some()) {
        (Action::Cancel, false) => "Cancelled {0} linked documents.",
        (Action::Cancel, true) => "Could not cancel {0} linked documents: {1}",
        (Action::Delete, false) => "Deleted {0} linked documents.",
        (Action::Delete, true) => "Could not delete {0} linked documents: {1}",
    };
    let reason = error.map_or("", |e| e.message.as_str());
    translator
        .tr(text)
        .replace("{0}", &count.to_string())
        .replace("{1}", reason)
}

/// `notify_linked_docs_processed(message)`: a direct message and a Notification Log, both after the commit.
async fn notify(ctx: &mut Ctx, user: &str, message: &str) -> FrappeResult<()> {
    let msg = RealtimeMsg::new("msgprint", json!({"message": message, "alert": true}));
    karat_http::bridge::publish_realtime(ctx, msg.user(user), PublishMode::AfterCommit).await;
    let doc = json!({"type": "Alert", "subject": message});
    karat_doc::collab::notification::enqueue_create_notification(ctx, &[user.to_owned()], &doc)
        .await
}

/// Register the job.
pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(PROCESS_IN_BACKGROUND, process));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Value from Python: `hashlib.sha256(str((action, doctype, name)).encode()).hexdigest()[:16]`.
    #[test]
    fn id_job_per_root() {
        assert_eq!(
            job_id(Action::Delete, "KT Simple", "s33-akar"),
            "linked_docs_68a2f0710f6bac85"
        );
        assert_eq!(
            job_id(Action::Cancel, "KT Simple", "it's"),
            "linked_docs_d8a07156759fd4e6"
        );
    }

    #[test]
    fn success_and_failure_messages() {
        let tr = Translator::identity();
        assert_eq!(
            job_message(&tr, Action::Cancel, 3, None),
            "Cancelled 3 linked documents."
        );
        let e = FrappeError::new(ExcType::ValidationError, "blocked {0}");
        assert_eq!(
            job_message(&tr, Action::Delete, 52, Some(&e)),
            "Could not delete 52 linked documents: blocked {0}"
        );
    }
}
