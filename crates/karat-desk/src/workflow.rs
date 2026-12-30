//! Workflow HTTP methods (M6 S15, FR-DESK-11): `frappe/model/workflow.py` and
//! `workflow/doctype/workflow/workflow.py`. The engine and its permission checks are in [`karat_doc::workflow`];
//! this file only has arguments, responses, and bulk actions.
//!
//! `model/workflow.py` uses `from __future__ import annotations`, so its arguments are not validated by type
//! (`Any`).

use crate::bulk::{publish_progress, py_items, py_len};
use crate::client_write::{copy_read_dict, doc_from_dict, first_arg_error, get_doc2};
use indexmap::IndexMap;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{
    BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Message, MsgPrint, Value,
};
use karat_db::query::{ExecuteArgs, py, run_list};
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use karat_doc::{AsDict, DocState, pyval, workflow};
use karat_http::registry::JobSpec;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_meta::user_settings::json_loads_stdlib;
use karat_perm::{HasPerm, has_permission_or_throw};
use serde_json::{Map, Value as Json, json};

const NULL: Json = Json::Null;
/// Path job `frappe.enqueue(_bulk_workflow_action, ...)`.
const BULK_ACTION: &str = "frappe.model.workflow._bulk_workflow_action";

/// `frappe.get_doc(frappe.parse_json(doc))`, then `load_from_db()`: the document content always comes from the DB;
/// from the client only the name, `__islocal`, and `__onload` (read by form scripts after `apply_workflow`).
async fn load_doc(ctx: &mut Ctx, doc: &Json) -> FrappeResult<DocState> {
    let doc = karat_core::json::parse_json(doc)?;
    match doc {
        Json::Object(map) => {
            let sent = doc_from_dict(ctx, map).await?;
            let doctype = Json::String(sent.doc.doctype.clone());
            let name = sent.doc.get("name").map_or(NULL, Value::to_json);
            let mut st = get_doc2(ctx, &doctype, &name).await?;
            if sent.is_new() {
                st.doc.set("__islocal", Value::Int(1));
            }
            if let Some(onload) = sent.doc.get("__onload") {
                st.doc.set("__onload", onload.clone());
            }
            Ok(st)
        }
        Json::String(_) => get_doc2(ctx, &doc, &NULL).await,
        _ => Err(first_arg_error()),
    }
}

/// `get_transitions(doc, workflow=None, raise_exception=False)`. `workflow` can never be a document over HTTP.
fn get_transitions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let st = load_doc(ctx, args.get("doc").unwrap_or(&NULL)).await?;
        if st.is_new() {
            return Ok(Some(json!([])));
        }
        if let Some(wf) = args.get("workflow").filter(|w| py::truthy(w)) {
            karat_perm::check_permission(ctx, &st.doc, "read").await?;
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!(
                    "'{}' object has no attribute 'workflow_state_field'",
                    py::type_name(wf)
                ),
            ));
        }
        let raise = args.get("raise_exception").is_some_and(py::truthy);
        let rows = workflow::get_transitions(ctx, &st.doc, raise).await?;
        Ok(Some(
            rows.into_iter().map(|(_, row)| Json::Object(row)).collect(),
        ))
    })
}

/// `apply_workflow(doc, action)`.
fn apply_workflow<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut st = load_doc(ctx, args.get("doc").unwrap_or(&NULL)).await?;
        let action = args.str("action").unwrap_or_default();
        workflow::run_workflow_transition(ctx, &mut st, action).await?;
        let no_nulls = AsDict { no_nulls: true };
        Ok(Some(Json::Object(
            copy_read_dict(ctx, &st, no_nulls).await?,
        )))
    })
}

/// `can_cancel_document(doctype)`.
fn can_cancel_document<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default();
        // The name of a DocType that does not exist must not fill the definition cache.
        match karat_meta::get_meta(ctx, doctype).await {
            Ok(_) => {}
            Err(karat_meta::MetaError::NotFound { .. }) => {
                return Err(karat_doc::load::not_found(ctx, workflow::DOCTYPE, ""));
            }
            Err(e) => return Err(e.into()),
        }
        let can = workflow::can_cancel_document(ctx, doctype).await?;
        Ok(Some(Json::Bool(can)))
    })
}

/// `get_common_transition_actions(docs, doctype)`: the actions that the session user may run on every document.
/// `owner` comes from the client, as upstream; the action itself is checked again when it runs.
fn get_common_transition_actions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let docs = match args.get("docs").unwrap_or(&NULL) {
            Json::String(s) => json_loads_stdlib(s)?,
            other => other.clone(),
        };
        let doctype = args.get("doctype").cloned().unwrap_or(NULL);
        if !(docs.is_array() || docs.is_object() || docs.is_string()) {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not iterable", py::type_name(&docs)),
            ));
        }
        let mut common: Vec<String> = Vec::new();
        for (i, doc) in py_items(&docs).into_iter().enumerate() {
            let Json::Object(mut doc) = doc else {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'get'", py::type_name(&doc)),
                ));
            };
            if !doc.get("doctype").is_some_and(py::truthy) {
                doc.insert("doctype".into(), doctype.clone());
            }
            let mut sent = Document::default();
            if let Some(owner) = doc.get("owner") {
                sent.set("owner", pyval::from_json(owner));
            }
            let st = load_doc(ctx, &Json::Object(doc)).await?;
            let found = if st.is_new() {
                Vec::new()
            } else {
                match workflow::get_transitions(ctx, &st.doc, true).await {
                    Ok(found) => found,
                    Err(e) if e.exc == ExcType::WorkflowStateError => break,
                    Err(e) => return Err(e),
                }
            };
            let mut actions: Vec<String> = Vec::new();
            for (t, _) in found {
                if workflow::has_approval_access(&ctx.user, &sent, &t)
                    && (i == 0 || (common.contains(&t.action) && !actions.contains(&t.action)))
                {
                    actions.push(t.action);
                }
            }
            if actions.is_empty() {
                return Ok(Some(json!([])));
            }
            common = actions;
        }
        Ok(Some(json!(common)))
    })
}

/// Fewer than this: synchronous.
const SYNC_LIMIT: usize = 20;
/// At most this many: a job.
const MAX_DOCUMENTS: usize = 500;

/// `bulk_workflow_approval(docnames, doctype, action)`.
fn bulk_workflow_approval<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let docnames = match args.get("docnames").unwrap_or(&NULL) {
            Json::String(s) => json_loads_stdlib(s)?,
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "the JSON object must be str, bytes or bytearray, not {}",
                        py::type_name(other)
                    ),
                ));
            }
        };
        let doctype = args.str("doctype").unwrap_or_default();
        let action = args.str("action").unwrap_or_default();
        let n = py_len(&docnames)?;
        if n < SYNC_LIMIT {
            bulk_action(ctx, &docnames, doctype, action).await?;
            return Ok(None);
        }
        if n > MAX_DOCUMENTS {
            return Err(ctx.throw_with(
                MsgPrint::new("Bulk approval only support up to 500 documents.")
                    .title("Too Many Documents")
                    .raise(ExcType::ValidationError),
            ));
        }
        ctx.msgprint(MsgPrint::new(format!("Bulk {action} is enqueued in background.")).alert())?;
        enqueue_bulk(ctx, docnames, doctype, action).await?;
        Ok(None)
    })
}

async fn enqueue_bulk(
    ctx: &mut Ctx,
    docnames: Json,
    doctype: &str,
    action: &str,
) -> FrappeResult<()> {
    let mut job = EnqueueRequest::new(BULK_ACTION);
    job.queue = QueueName::Short;
    job.timeout = Some(1000);
    job.at_front_when_starved = true;
    // Each document is committed on its own. A job repeated from the start would apply the action once more to
    // documents that have already changed state, and in a multi-level workflow with the same action name that means
    // approval on two levels.
    job.max_attempts = Some(1);
    job.kwargs = Map::from_iter([
        ("docnames".to_owned(), docnames),
        ("doctype".to_owned(), json!(doctype)),
        ("action".to_owned(), json!(action)),
    ]);
    ctx.enqueue(job).await?;
    Ok(())
}

/// Handler job [`BULK_ACTION`].
fn bulk_action_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let text = |k: &str| kwargs.get(k).and_then(Json::as_str).unwrap_or_default();
        let docnames = kwargs.get("docnames").unwrap_or(&NULL);
        bulk_action(ctx, docnames, text("doctype"), text("action")).await?;
        Ok(None)
    })
}

/// Messages per document name, in insertion order (`defaultdict(list)`). No messages = the document succeeded
/// without a message.
type BulkLog = IndexMap<String, Vec<String>>;

/// `_bulk_workflow_action(docnames, doctype, action)`: each document is committed or rolled back on its own, the
/// results are sent through realtime. D-4 is not swallowed. If the worker is asked to stop, the untouched documents
/// are queued as a new job: this job is not repeated, and `--grace` can be shorter than what is left.
async fn bulk_action(
    ctx: &mut Ctx,
    docnames: &Json,
    doctype: &str,
    action: &str,
) -> FrappeResult<()> {
    let names = py_items(docnames);
    let mut failed = BulkLog::new();
    let mut successful = BulkLog::new();
    ctx.clear_messages();
    for (i, docname) in names.iter().enumerate() {
        if i > 0 && ctx.job_stopping() {
            let rest = &names[i..];
            // The error is not passed on: a busy error (503) would repeat this job from the start.
            if let Err(e) = enqueue_bulk(ctx, json!(rest), doctype, action).await {
                tracing::error!(error = %e, left = rest.len(), "cannot enqueue the rest of the bulk action");
                for docname in rest {
                    let key = pyval::cstr(&pyval::from_json(docname));
                    failed.entry(key).or_default().push(e.to_string());
                }
            }
            break;
        }
        let key = pyval::cstr(&pyval::from_json(docname));
        // `show_progress`.
        if names.len() >= 5 {
            let percent = (i + 1) as f64 * 100.0 / names.len() as f64;
            publish_progress(ctx, percent, &format!("Applying: {action}"), docname, None).await;
        }
        if let Err(mut e) = apply_one(ctx, doctype, docname, action).await {
            ctx.absorb_pending_message(&mut e);
            ctx.db
                .rollback_and_chain()
                .await
                .map_err(FrappeError::from)?;
            if e.exc == ExcType::NotImplementedError {
                return Err(e);
            }
            let title = format!("Workflow {action} threw an error for {doctype} {key}");
            let args = LogErrorArgs {
                title: Some(&title),
                reference_doctype: Some(workflow::DOCTYPE),
                reference_name: Some(action),
                exc: Some(&e),
                ..LogErrorArgs::default()
            };
            let messages = std::mem::take(&mut ctx.message_log);
            log_error_with(ctx, args).await?;
            if messages.is_empty() {
                let mut text = e.exc.name().to_owned();
                if !e.message.is_empty() {
                    text.push_str(&format!(" : {}", e.message));
                }
                failed.entry(key).or_default().push(text);
                continue;
            }
            ctx.message_log = messages;
        }
        let messages = std::mem::take(&mut ctx.message_log);
        if messages.is_empty() {
            successful.entry(key).or_default().push(String::new());
            continue;
        }
        for m in messages {
            let text = message_text(&m);
            let log = if m.raise_exception || text.contains("Error") {
                &mut failed
            } else {
                &mut successful
            };
            log.entry(key.clone()).or_default().push(text);
        }
    }
    let indicator = match (failed.is_empty(), successful.is_empty()) {
        (false, false) => "orange",
        (false, true) => "red",
        (true, _) => "green",
    };
    print_workflow_log(ctx, &failed, "Failed Transactions", doctype, indicator).await;
    print_workflow_log(
        ctx,
        &successful,
        "Successful Transactions",
        doctype,
        indicator,
    )
    .await;
    Ok(())
}

/// The body of `try` for one document, including its commit.
async fn apply_one(ctx: &mut Ctx, doctype: &str, docname: &Json, action: &str) -> FrappeResult<()> {
    let mut st = get_doc2(ctx, &json!(doctype), docname).await?;
    workflow::run_workflow_transition(ctx, &mut st, action).await?;
    ctx.db.commit_and_chain().await.map_err(FrappeError::from)?;
    ctx.flush_after_commit().await;
    Ok(())
}

fn message_text(m: &Message) -> String {
    match &m.message {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `print_workflow_log(messages, title, doctype, indicator)`: `frappe.msgprint(..., realtime=True)` to the session
/// user.
async fn print_workflow_log(
    ctx: &mut Ctx,
    log: &BulkLog,
    title: &str,
    doctype: &str,
    indicator: &str,
) {
    if log.is_empty() {
        return;
    }
    let mut msg = format!("<p><strong>{title}</strong></p><ul>");
    for (docname, texts) in log {
        msg.push_str("<li>");
        msg.push_str(&karat_core::urls::get_link_to_form(
            ctx,
            doctype,
            Some(docname),
            None,
        ));
        for text in texts.iter().filter(|t| !t.is_empty()) {
            msg.push_str(&format!("<div>{text}</div>"));
        }
        msg.push_str("</li>");
    }
    msg.push_str("</ul>");
    let out = MsgPrint::new(msg)
        .title("Workflow Status")
        .indicator(indicator)
        .minimizable()
        .build()
        .to_json();
    let msg = RealtimeMsg::new("msgprint", out).user(ctx.user.clone());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
}

/// `get_workflow_state_count(doctype, workflow_state_field, states)`: the number of documents per state outside
/// `states`.
fn get_workflow_state_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default();
        let field = args.str("workflow_state_field").unwrap_or_default();
        has_permission_or_throw(ctx, HasPerm::new(doctype, "read")).await?;
        has_permission_or_throw(ctx, HasPerm::new(workflow::DOCTYPE, "write")).await?;
        let states = karat_core::json::parse_json(args.get("states").unwrap_or(&NULL))?;
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        if !meta.valid_columns().iter().any(|c| c == field) {
            return Ok(None);
        }
        let query = ExecuteArgs::new()
            .set("fields", json!([field, { "COUNT": "*", "as": "count" }]))
            .set("filters", json!({ field: ["not in", states] }))
            .set("group_by", json!(field));
        let rows = run_list(&mut CtxEnv::new(ctx), doctype, query).await?;
        let rows = rows
            .iter()
            .filter(|r| r.get(field).is_some_and(pyval::truthy))
            .map(|r| {
                let row = r.iter().map(|(k, v)| (k.clone(), v.to_json()));
                Json::Object(row.collect())
            })
            .collect();
        Ok(Some(Json::Array(rows)))
    })
}

/// `get_workflow_methods()`: the names from the `workflow_methods` hook, then `DEFAULT_WORKFLOW_TASKS`.
fn get_workflow_methods<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut names = workflow::apply::method_names(ctx).await?;
        names.extend(["Webhook".to_owned(), "Server Script".to_owned()]);
        Ok(Some(json!(names)))
    })
}

pub fn register(reg: &mut Registry) {
    let any = |name| Param::required(name, ParamType::Any);
    reg.method(
        MethodSpec::new("frappe.model.workflow.get_transitions", get_transitions).params(&[
            any("doc"),
            Param::optional("workflow", ParamType::Any),
            Param::with_default("raise_exception", ParamType::Any),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.model.workflow.apply_workflow", apply_workflow)
            .params(&[any("doc"), any("action")]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.model.workflow.can_cancel_document",
            can_cancel_document,
        )
        .params(&[any("doctype")]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.model.workflow.get_common_transition_actions",
            get_common_transition_actions,
        )
        .params(&[any("docs"), any("doctype")]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.model.workflow.bulk_workflow_approval",
            bulk_workflow_approval,
        )
        .methods(&["POST"])
        .params(&[any("docnames"), any("doctype"), any("action")]),
    );
    reg.job(JobSpec::new(BULK_ACTION, bulk_action_job));
    reg.method(
        MethodSpec::new(
            "frappe.workflow.doctype.workflow.workflow.get_workflow_state_count",
            get_workflow_state_count,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("workflow_state_field", ParamType::Str),
            Param::required(
                "states",
                ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]),
            ),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.workflow.doctype.workflow.workflow.get_workflow_methods",
            get_workflow_methods,
        )
        .methods(&["GET"]),
    );
}
