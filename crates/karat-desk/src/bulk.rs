//! `frappe/desk/doctype/bulk_update/bulk_update.py:submit_cancel_or_update_docs` and `_bulk_action` (W9, the Desk list
//! actions Submit/Cancel/Edit; FR-DESK-3/4).
//!
//! - Fewer than 20 names: a synchronous `_bulk_action`, returns the names that failed.
//! - 20..500 names: msgprint alert "Bulk operation is enqueued in background.", then `frappe.enqueue(_bulk_action,
//!   ..., queue="short", timeout=1000)` to the job queue (M5-D9 a), run by the worker.
//! - More than 500: `ValidationError` "Too Many Documents".
//!
//! `_bulk_action`: `frappe.get_doc` outside the `try` (a missing name stops the request after the earlier documents are
//! committed); per document submit (draft), cancel (submitted), or update (not cancelled; `child_table_updates`, then
//! `doc.update(data)`), another action/a status that does not match goes into the failed list without an error; commit,
//! then `publish_progress` to the room `task_progress:<task_id>` (or the user room). Exception: Error Log "Bulk action
//! failed" ([`karat_doc::error_log::log_error`], K-2, DEV-37), failed list, rollback. D-4 is not swallowed
//! (fail-closed).

use crate::client_write::get_doc2;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::messages::MsgPrint;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::py;
use karat_doc::{DocState, lifecycle, pyval};
use karat_http::registry::JobSpec;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};

/// `len(docnames) < 20`: synchronous.
const SYNC_LIMIT: usize = 20;
/// `len(docnames) <= 500`: job.
const MAX_DOCUMENTS: usize = 500;
/// Path job `frappe.enqueue(_bulk_action, ...)`.
const BULK_ACTION: &str = "frappe.desk.doctype.bulk_update.bulk_update._bulk_action";

/// Python's `len(x)` for the result of `frappe.parse_json`.
pub(crate) fn py_len(v: &Json) -> FrappeResult<usize> {
    match v {
        Json::Array(a) => Ok(a.len()),
        Json::Object(m) => Ok(m.len()),
        Json::String(s) => Ok(s.chars().count()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!("object of type '{}' has no len()", py::type_name(other)),
        )),
    }
}

/// `enumerate(x)`: a list per element, a dict per key, a str per character (already passed [`py_len`]).
pub(crate) fn py_items(v: &Json) -> Vec<Json> {
    match v {
        Json::Array(a) => a.clone(),
        Json::Object(m) => m.keys().map(|k| Json::String(k.clone())).collect(),
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        _ => Vec::new(),
    }
}

/// `x.items()` for a dict, otherwise `AttributeError`.
fn py_dict_items(v: &Json) -> FrappeResult<Vec<(String, Json)>> {
    match v {
        Json::Object(m) => Ok(m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        other => Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{}' object has no attribute 'items'", py::type_name(other)),
        )),
    }
}

/// Arguments of `_bulk_action` (also the job kwargs).
#[derive(Debug, Clone)]
struct BulkArgs {
    doctype: String,
    docnames: Json,
    action: String,
    data: Option<Json>,
    task_id: Option<String>,
}

impl BulkArgs {
    /// kwargs job `_bulk_action(doctype, docnames, action, data, task_id)`.
    fn into_kwargs(self) -> Map<String, Json> {
        let mut m = Map::new();
        m.insert("doctype".into(), Json::String(self.doctype));
        m.insert("docnames".into(), self.docnames);
        m.insert("action".into(), Json::String(self.action));
        m.insert("data".into(), self.data.unwrap_or(Json::Null));
        m.insert(
            "task_id".into(),
            self.task_id.map_or(Json::Null, Json::String),
        );
        m
    }

    /// Inverse of [`BulkArgs::into_kwargs`] in the worker.
    fn from_kwargs(kw: &Map<String, Json>) -> Self {
        let text = |k: &str| kw.get(k).and_then(Json::as_str).map(str::to_owned);
        Self {
            doctype: text("doctype").unwrap_or_default(),
            docnames: kw.get("docnames").cloned().unwrap_or(Json::Null),
            action: text("action").unwrap_or_else(|| "submit".to_owned()),
            data: kw.get("data").filter(|d| !d.is_null()).cloned(),
            task_id: text("task_id"),
        }
    }
}

/// Handler of the job `frappe.desk.doctype.bulk_update.bulk_update._bulk_action` (run by the worker).
fn bulk_action_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let bulk = BulkArgs::from_kwargs(&kwargs);
        Ok(Some(Json::Array(bulk_action(ctx, &bulk).await?)))
    })
}

/// Result of one document inside the `try`: the progress title (`""` if it goes into the failed list without an error)
/// and whether it failed.
struct Step {
    message: String,
    failed: bool,
}

/// `child_table_updates`: per child DocType, the first Table field whose `options` match; every child row
/// gets the values of the fields that are in the child meta (`child_meta.has_field`).
async fn apply_child_updates(ctx: &mut Ctx, st: &mut DocState, updates: &Json) -> FrappeResult<()> {
    for (child_doctype, field_updates) in py_dict_items(updates)? {
        let table_fieldname = st
            .meta()
            .table_fields(true)
            .into_iter()
            .find(|f| f.options() == Some(child_doctype.as_str()))
            .and_then(|f| f.fieldname().map(str::to_owned));
        let Some(table_fieldname) = table_fieldname else {
            continue;
        };
        let Some(rows) = st.doc.children.get(&table_fieldname) else {
            continue;
        };
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        let count = rows.len();
        for i in 0..count {
            for (fieldname, value) in py_dict_items(&field_updates)? {
                if child_meta.get_field(&fieldname).is_some()
                    && let Some(row) = st
                        .doc
                        .children
                        .get_mut(&table_fieldname)
                        .and_then(|r| r.get_mut(i))
                {
                    row.set(&fieldname, pyval::from_json(&value));
                }
            }
        }
    }
    Ok(())
}

/// Content of the `try` for one `_bulk_action` document (without the commit).
async fn bulk_one(
    ctx: &mut Ctx,
    st: &mut DocState,
    args: &BulkArgs,
    data: Option<&Json>,
    child_table_updates: Option<&Json>,
) -> FrappeResult<Step> {
    let docstatus = st
        .doc
        .get("docstatus")
        .map_or(0, |v| karat_core::meta::value_cint(Some(v)));
    let doctype = &args.doctype;
    let message = match args.action.as_str() {
        "submit" if docstatus == 0 => {
            if st.meta().truthy("queue_in_background")
                && !crate::misc::scheduler::is_scheduler_inactive(ctx)
            {
                // `queue_submission(doc, action)` (M5 S20).
                karat_doc::submission_queue::queue_submission(ctx, &st.doc, &args.action, true)
                    .await?;
                format!("Queuing {doctype} for Submission")
            } else {
                lifecycle::submit(ctx, st).await?;
                format!("Submitting {doctype}")
            }
        }
        "cancel" if docstatus == 1 => {
            lifecycle::cancel(ctx, st).await?;
            format!("Cancelling {doctype}")
        }
        "update" if docstatus != 2 => {
            if let Some(updates) = child_table_updates.filter(|u| py::truthy(u)) {
                apply_child_updates(ctx, st, updates).await?;
            }
            if let Some(d) = data.filter(|d| py::truthy(d)) {
                let values = py_dict_items(d)?
                    .into_iter()
                    .map(|(k, v)| (k, pyval::from_json(&v)))
                    .collect();
                karat_doc::child::update_values(&mut st.doc, &st.metas, values)?;
            }
            lifecycle::save(ctx, st).await?;
            format!("Updating {doctype}")
        }
        _ => {
            return Ok(Step {
                message: String::new(),
                failed: true,
            });
        }
    };
    Ok(Step {
        message,
        failed: false,
    })
}

/// `frappe.publish_progress(percent, title, description, task_id)` (`realtime/__init__.py:publish_progress`):
/// `{"percent", "title", "description"}`, the session user, room `task_progress:<task_id>` if there is a `task_id`.
pub(crate) async fn publish_progress(
    ctx: &mut Ctx,
    percent: f64,
    title: &str,
    description: &Json,
    task_id: Option<&str>,
) {
    let message = json!({ "percent": percent, "title": title, "description": description });
    let mut msg = RealtimeMsg::new("progress", message).user(ctx.user.clone());
    if let Some(t) = task_id {
        msg = msg.task_id(t);
    }
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
}

/// `_bulk_action(doctype, docnames, action, data, task_id)`: list of the names that failed.
async fn bulk_action(ctx: &mut Ctx, args: &BulkArgs) -> FrappeResult<Vec<Json>> {
    let data = match &args.data {
        Some(d) if py::truthy(d) => Some(karat_core::json::parse_json(d)?),
        other => other.clone(),
    };
    // `data.get("child_table_updates") if data else None` (outside the `try`).
    let child_table_updates = match &data {
        Some(Json::Object(m)) if !m.is_empty() => m.get("child_table_updates").cloned(),
        Some(d) if py::truthy(d) => {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'get'", py::type_name(d)),
            ));
        }
        _ => None,
    };
    let names = py_items(&args.docnames);
    let total = names.len();
    let mut failed = Vec::new();
    for (i, docname) in names.iter().enumerate() {
        // `frappe.get_doc(doctype, docname)` outside the `try`.
        let mut st = get_doc2(ctx, &Json::String(args.doctype.clone()), docname).await?;
        let res = match bulk_one(
            ctx,
            &mut st,
            args,
            data.as_ref(),
            child_table_updates.as_ref(),
        )
        .await
        {
            Ok(step) => {
                if step.failed {
                    failed.push(docname.clone());
                }
                match ctx.db.commit_and_chain().await {
                    Ok(()) => {
                        ctx.flush_after_commit().await;
                        let percent = (i + 1) as f64 / total as f64 * 100.0;
                        publish_progress(
                            ctx,
                            percent,
                            &step.message,
                            docname,
                            args.task_id.as_deref(),
                        )
                        .await;
                        Ok(())
                    }
                    // `except Exception` catches a failed commit (a name can be recorded twice, as upstream).
                    Err(e) => Err(FrappeError::from(e)),
                }
            }
            Err(e) => Err(e),
        };
        if let Err(mut e) = res {
            ctx.absorb_pending_message(&mut e);
            if e.exc == ExcType::NotImplementedError {
                ctx.db
                    .rollback_and_chain()
                    .await
                    .map_err(FrappeError::from)?;
                return Err(e);
            }
            karat_doc::error_log::log_error(ctx, "Bulk action failed", &e).await?;
            failed.push(docname.clone());
            ctx.db
                .rollback_and_chain()
                .await
                .map_err(FrappeError::from)?;
        }
    }
    Ok(failed)
}

/// `@frappe.whitelist(methods=["POST"]) def submit_cancel_or_update_docs(doctype: str, docnames: str | list[str],
/// action: str = "submit", data: str | dict[str, Any] | None = None, task_id: str | None = None)`.
fn submit_cancel_or_update_docs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut docnames = args.get("docnames").cloned().unwrap_or(Json::Null);
        if docnames.is_string() {
            docnames = karat_core::json::parse_json(&docnames)?;
        }
        let n = py_len(&docnames)?;
        let bulk = BulkArgs {
            doctype: args.str("doctype").unwrap_or_default().to_owned(),
            docnames,
            action: args.str("action").unwrap_or("submit").to_owned(),
            data: args.get("data").filter(|d| !d.is_null()).cloned(),
            task_id: args.str("task_id").map(str::to_owned),
        };
        if n < SYNC_LIMIT {
            return Ok(Some(Json::Array(bulk_action(ctx, &bulk).await?)));
        }
        if n <= MAX_DOCUMENTS {
            ctx.msgprint(MsgPrint::new("Bulk operation is enqueued in background.").alert())?;
            // `frappe.enqueue(_bulk_action, doctype=..., docnames=..., action=..., data=..., task_id=...,
            // queue="short", timeout=1000)`: enqueued directly, run by the worker.
            let mut job = EnqueueRequest::new(BULK_ACTION);
            job.queue = QueueName::Short;
            job.timeout = Some(1000);
            job.kwargs = bulk.into_kwargs();
            ctx.enqueue(job).await?;
            return Ok(None);
        }
        Err(ctx.throw_with(
            MsgPrint::new("Bulk operations only support up to 500 documents.")
                .title("Too Many Documents")
                .raise(ExcType::ValidationError),
        ))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs",
            submit_cancel_or_update_docs,
        )
        .methods(&["POST"])
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required(
                "docnames",
                ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]),
            ),
            Param::with_default("action", ParamType::Str),
            Param::optional("data", ParamType::Union(&[Atom::Str, Atom::DictStrAny])),
            Param::optional("task_id", ParamType::Str),
        ]),
    );
    reg.job(JobSpec::new(BULK_ACTION, bulk_action_job));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn len_and_iteration_like_python() {
        assert_eq!(py_len(&json!(["a", "b"])).unwrap(), 2);
        assert_eq!(py_len(&json!({"a": 1})).unwrap(), 1);
        assert_eq!(py_len(&json!("abé")).unwrap(), 3);
        assert_eq!(
            py_len(&json!(5)).unwrap_err().exception_line(),
            "TypeError: object of type 'int' has no len()"
        );
        assert_eq!(
            py_len(&Json::Null).unwrap_err().exception_line(),
            "TypeError: object of type 'NoneType' has no len()"
        );
        assert_eq!(
            py_items(&json!({"x": 1, "y": 2})),
            vec![json!("x"), json!("y")]
        );
        assert_eq!(py_items(&json!("ab")), vec![json!("a"), json!("b")]);
        assert_eq!(
            py_dict_items(&json!([1])).unwrap_err().exception_line(),
            "AttributeError: 'list' object has no attribute 'items'"
        );
    }
}
