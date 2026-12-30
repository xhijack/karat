//! `run_workflow_transition` (`frappe/model/workflow.py`): run a workflow action on a document that is already loaded.

use super::transition::{has_approval_access, possible};
use super::{Transition, check_def, get_workflow};
use crate::{DocState, child, comment, lifecycle, load, submission_queue};
use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};

/// `utils/scheduler.py:is_scheduler_inactive()`.
pub(crate) fn is_scheduler_inactive(ctx: &Ctx) -> bool {
    let config = &ctx.site.config;
    config.truthy("maintenance_mode")
        || config.truthy("pause_scheduler")
        || config.truthy("disable_scheduler")
        || !ctx.system_settings.truthy("enable_scheduler")
}

/// `run_workflow_transition(doc, action)` after `load_from_db`: `st` = the document from the DB. The transition
/// permission is checked here and once more when the document is saved ([`super::transition::validate_workflow`]); the
/// lifecycle checks the write, submit, and cancel permissions of the DocType.
pub async fn run_workflow_transition(
    ctx: &mut Ctx,
    st: &mut DocState,
    action: &str,
) -> FrappeResult<()> {
    let wf = get_workflow(ctx, &st.doc.doctype).await?;
    // Before the first write, including the Submission Queue.
    check_def(&wf)?;
    // Actions with the same name: the last transition wins.
    let transition = possible(ctx, &st.doc, &wf, false)
        .await?
        .into_iter()
        .rfind(|t| t.action == action);
    let Some(transition) = transition else {
        return Err(ctx.throw(
            ExcType::WorkflowTransitionError,
            "Not a valid Workflow Action",
        ));
    };
    if !has_approval_access(&ctx.user, &st.doc, transition) {
        return Err(ctx.throw(ExcType::ValidationError, "Self approval is not allowed"));
    }
    st.doc
        .set(wf.state_field.as_str(), transition.next_state.as_str());
    let Some(next) = wf.states.iter().find(|s| s.state == transition.next_state) else {
        // `next(...)` without a result; `validate_docstatus` of Workflow rejects a definition like this.
        return Err(FrappeError::internal(format!(
            "Workflow {}: state {} does not exist",
            wf.name, transition.next_state
        )));
    };
    if !next.update_field.is_empty() {
        let value = if next.update_value.is_empty() {
            Value::Null
        } else {
            Value::from(next.update_value.as_str())
        };
        let values = IndexMap::from([(next.update_field.clone(), value)]);
        child::update_values(&mut st.doc, &st.metas, values)?;
    }
    check_tasks(ctx, transition).await?;

    let queue = st.meta().truthy("queue_in_background") && !is_scheduler_inactive(ctx);
    match (st.doc.docstatus(), next.docstatus()) {
        (0, 0) | (1, 1) => lifecycle::save(ctx, st).await?,
        (0, 1) if queue => {
            return submission_queue::queue_submission(ctx, &st.doc, "Submit", true).await;
        }
        (0, 1) => lifecycle::submit(ctx, st).await?,
        (1, 2) if queue => {
            return submission_queue::queue_submission(ctx, &st.doc, "Cancel", true).await;
        }
        (1, 2) => lifecycle::cancel(ctx, st).await?,
        _ => {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!("Illegal Document Status for {}", next.state),
            ));
        }
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doctype = st.doc.doctype.clone();
    comment::add_comment(
        ctx,
        &doctype,
        &name,
        "Workflow",
        Some(&next.state),
        None,
        None,
    )
    .await?;
    Ok(())
}

/// The enabled tasks of `transition.transition_tasks`, ordered by `idx`. All tasks are looked up first (the upstream
/// error for a reference that does not exist), and only then run. Only a synchronous Server Script can be answered as
/// upstream (403, Server Scripts are off); Webhook, app methods, and asynchronous tasks: D-4, before the first write.
async fn check_tasks(ctx: &mut Ctx, transition: &Transition) -> FrappeResult<()> {
    if transition.transition_tasks.is_empty() {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `task`, `link`, `asynchronous` FROM `tabWorkflow Transition Task` \
         WHERE `parent` = ? AND `enabled` = 1 ORDER BY `idx`",
        &[Value::from(transition.transition_tasks.as_str())],
    )
    .await?;
    let known = method_names(ctx).await?;
    let mut tasks = Vec::new();
    for row in &rows {
        let get = |f: &str| row.get(f).map(crate::pyval::cstr).unwrap_or_default();
        let (task, link) = (get("task"), get("link"));
        match task.as_str() {
            "Webhook" | "Server Script" => {
                let sql = format!("SELECT `name` FROM `tab{task}` WHERE `name` = ?");
                if karat_db::sql(&mut ctx.db, &sql, &[Value::from(link.as_str())])
                    .await?
                    .is_empty()
                {
                    return Err(load::not_found(ctx, &task, &link));
                }
            }
            _ if known.contains(&task) => {}
            _ => {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("There is no task called \"{task}\""),
                ));
            }
        }
        let asynchronous = row.get("asynchronous").is_some_and(crate::pyval::truthy);
        tasks.push((task, link, asynchronous));
    }
    // The first task that runs: synchronous ones first, as upstream.
    let Some((task, link, asynchronous)) = tasks.into_iter().min_by_key(|t| t.2) else {
        return Ok(());
    };
    if task == "Server Script" && !asynchronous {
        // `ServerScript.execute_workflow_task`.
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `script_type` FROM `tabServer Script` WHERE `name` = ?",
            &[Value::from(link.as_str())],
        )
        .await?;
        let script_type = rows.first().and_then(|r| r.get("script_type"));
        if script_type.and_then(crate::pyval::as_str) != Some("Workflow Task") {
            return Err(FrappeError::new(ExcType::DoesNotExistError, ""));
        }
        return Err(karat_core::server_script::not_enabled(ctx));
    }
    // STUB S-DOC-27: Webhook, the `workflow_methods` app hook, and asynchronous tasks.
    Err(FrappeError::not_implemented(format!(
        "Workflow Transition Task {task} {link}"
    )))
}

/// `[i["name"] for i in frappe.get_hooks("workflow_methods")]`.
pub async fn method_names(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    Ok(crate::guard::hooks(ctx)
        .await?
        .list("workflow_methods")
        .iter()
        .filter_map(|i| i.get("name").and_then(serde_json::Value::as_str))
        .map(str::to_owned)
        .collect())
}
