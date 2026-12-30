//! Workflow (M6 S15, FR-DESK-11 without an evaluator): `frappe/model/workflow.py`,
//! `workflow/doctype/workflow/workflow.py`, and `workflow/doctype/workflow_action/workflow_action.py` (v16.63.1).
//!
//! - [`active`]: the active Workflow of a DocType (`get_workflow_name` + `get_workflow`), in the L1 cache with the
//!   `Meta` epoch shared with the guard configuration ([`guard::active_config`]). A DocType without a Workflow gets no
//!   extra query.
//! - [`transition`]: `get_transitions`, `validate_workflow`, `set_workflow_state_on_action`, and the cancel check
//!   (DEV-68, DEV-95). All save paths (REST, Desk, bulk, `frappe.client`) go through it by way of [`crate::lifecycle`].
//! - [`apply`]: `run_workflow_transition` and the transition tasks (S-DOC-27).
//! - [`action`]: `process_workflow_actions` (`doc_events["*"]`), Workflow Action per role.
//! - [`controller`]: the Workflow controller and its `Plain` DocTypes.
//!
//! Not ported yet (D-4 S-DOC-24, M7): the transition `condition`, `evaluate_as_expression`, and workflow emails. An
//! active Workflow that uses them rejects saving, submitting, and cancelling its documents ([`check_ported`], called by
//! [`crate::guard`] before the first write), and also saving the Workflow itself.

pub mod action;
pub mod apply;
pub mod controller;
pub mod transition;

pub use apply::run_workflow_transition;
pub use transition::{can_cancel_document, get_transitions, has_approval_access};

use crate::guard::{self, Source};
use crate::{dispatch, load, pyval};
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use std::sync::Arc;

pub const DOCTYPE: &str = "Workflow";

/// A `Workflow Document State` row.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub state: String,
    /// `doc_status` Select: `"0"`, `"1"`, `"2"`.
    pub doc_status: String,
    pub update_field: String,
    pub update_value: String,
    pub evaluate_as_expression: bool,
    pub is_optional_state: bool,
    pub send_email: bool,
}

/// A `Workflow Transition` row; `row` = the whole row for `transition.as_dict()`.
#[derive(Debug, Clone, Default)]
pub struct Transition {
    pub state: String,
    pub action: String,
    pub next_state: String,
    pub allowed: String,
    pub allow_self_approval: bool,
    pub condition: String,
    pub transition_tasks: String,
    pub row: Document,
}

/// Definition of one active Workflow.
#[derive(Debug, Clone, Default)]
pub struct WorkflowDef {
    pub name: String,
    pub state_field: String,
    pub send_email_alert: bool,
    pub states: Vec<State>,
    pub transitions: Vec<Transition>,
}

fn text(row: &Document, field: &str) -> String {
    row.get(field).map(pyval::cstr).unwrap_or_default()
}

fn flag(row: &Document, field: &str) -> bool {
    row.get(field).is_some_and(|v| crate::num::cint(v) != 0)
}

impl State {
    fn from_row(row: &Document) -> Self {
        Self {
            state: text(row, "state"),
            doc_status: text(row, "doc_status"),
            update_field: text(row, "update_field"),
            update_value: text(row, "update_value"),
            evaluate_as_expression: flag(row, "evaluate_as_expression"),
            is_optional_state: flag(row, "is_optional_state"),
            send_email: flag(row, "send_email"),
        }
    }

    /// `cint(state.doc_status)`.
    pub fn docstatus(&self) -> i64 {
        crate::num::cint(&Value::from(self.doc_status.as_str()))
    }
}

impl Transition {
    fn from_row(row: &Document) -> Self {
        Self {
            state: text(row, "state"),
            action: text(row, "action"),
            next_state: text(row, "next_state"),
            allowed: text(row, "allowed"),
            allow_self_approval: flag(row, "allow_self_approval"),
            condition: text(row, "condition"),
            transition_tasks: text(row, "transition_tasks"),
            row: row.clone(),
        }
    }
}

impl WorkflowDef {
    /// Definition from a Workflow document in memory (child rows already loaded).
    pub fn from_doc(doc: &Document) -> Self {
        let rows = |f: &str| doc.children.get(f).map(Vec::as_slice).unwrap_or_default();
        Self {
            name: text(doc, "name"),
            state_field: text(doc, "workflow_state_field"),
            send_email_alert: flag(doc, "send_email_alert"),
            states: rows("states").iter().map(State::from_row).collect(),
            transitions: rows("transitions")
                .iter()
                .map(Transition::from_row)
                .collect(),
        }
    }

    /// `workflow.states[0].state`.
    pub fn first_state(&self) -> FrappeResult<&str> {
        self.states
            .first()
            .map(|s| s.state.as_str())
            .ok_or_else(|| FrappeError::new(ExcType::IndexError, "list index out of range"))
    }

    /// The part that is not ported yet, `None` when everything is ported.
    pub fn unported(&self) -> Option<&'static str> {
        if self.transitions.iter().any(|t| !t.condition.is_empty()) {
            return Some("transition with a condition");
        }
        if self.states.iter().any(|s| {
            s.evaluate_as_expression && !s.update_field.is_empty() && !s.update_value.is_empty()
        }) {
            return Some("evaluate_as_expression");
        }
        if self.send_email_alert && self.states.iter().any(|s| s.send_email) {
            return Some("email workflow");
        }
        None
    }
}

struct DefCache(EpochMap<Arc<WorkflowDef>>);

impl Default for DefCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// The active Workflow for `doctype`; also `None` while frappe is being installed (`document.py:validate_workflow`
/// 1139).
///
/// A miss is read like [`guard::active_config`] ([`guard::config_sql`]).
/// A Workflow change drops this cache in every process through `clear_cache(doctype=document_type)` of its controller.
pub async fn active(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<Arc<WorkflowDef>>> {
    if dispatch::muted(&ctx.flags, Source::Workflow)
        || !guard::active_config(ctx, doctype)
            .await?
            .has(Source::Workflow)
    {
        return Ok(None);
    }
    let cache = ctx.site.ext.get_or_default::<DefCache>();
    if let Some(found) = cache.0.get(&ctx.site.epochs, doctype) {
        return Ok(Some(found));
    }
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let own_writes = ctx.db.has_meta_writes();
    // `frappe.db.get_value("Workflow", {"document_type": doctype, "is_active": 1}, "name")`.
    let rows = guard::config_sql(
        ctx,
        "SELECT `name`, `workflow_state_field`, `send_email_alert` FROM `tabWorkflow` \
         WHERE `document_type` = ? AND `is_active` = 1 ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(fields) = rows.into_iter().next() else {
        return Ok(None);
    };
    let mut doc = Document {
        doctype: DOCTYPE.into(),
        fields,
        ..Document::default()
    };
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    for (field, child) in [
        ("states", "Workflow Document State"),
        ("transitions", "Workflow Transition"),
    ] {
        let sql = format!(
            "SELECT * FROM `tab{child}` WHERE `parent` = ? AND `parenttype` = 'Workflow' \
             AND `parentfield` = '{field}' ORDER BY `idx` ASC"
        );
        let rows = guard::config_sql(ctx, &sql, std::slice::from_ref(&name)).await?;
        let rows = rows
            .into_iter()
            .map(|fields| Document {
                doctype: child.into(),
                fields,
                ..Document::default()
            })
            .collect();
        doc.children.insert(field.into(), rows);
    }
    let def = Arc::new(WorkflowDef::from_doc(&doc));
    if !own_writes {
        cache
            .0
            .insert(&ctx.site.epochs, stamp, doctype.to_owned(), def.clone());
    }
    Ok(Some(def))
}

/// `get_workflow(doctype)`: without an active Workflow `DoesNotExistError` `Workflow  not found`.
pub async fn get_workflow(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<WorkflowDef>> {
    match active(ctx, doctype).await? {
        Some(wf) => Ok(wf),
        None => Err(load::not_found(ctx, DOCTYPE, "")),
    }
}

/// D-4 when the Workflow `wf` uses M7 parts.
pub(crate) fn check_def(wf: &WorkflowDef) -> FrappeResult<()> {
    match wf.unported() {
        // STUB S-DOC-24: `condition`, `evaluate_as_expression`, and workflow emails (`frappe.safe_eval`,
        // `frappe.sendmail`).
        Some(what) => Err(FrappeError::not_implemented(format!(
            "Workflow {}: {what}",
            wf.name
        ))),
        None => Ok(()),
    }
}

/// [`check_def`] for the active Workflow of `doctype` (guard before save, submit, and cancel).
pub(crate) async fn check_ported(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    match active(ctx, doctype).await? {
        Some(wf) => check_def(&wf),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wf(send: bool, condition: &str, expr: bool, email: bool) -> WorkflowDef {
        WorkflowDef {
            send_email_alert: send,
            states: vec![State {
                state: "Draft".into(),
                doc_status: "0".into(),
                update_field: "title".into(),
                update_value: "1 + 1".into(),
                evaluate_as_expression: expr,
                send_email: email,
                ..State::default()
            }],
            transitions: vec![Transition {
                condition: condition.into(),
                ..Transition::default()
            }],
            ..WorkflowDef::default()
        }
    }

    #[test]
    fn parts_not_yet_ported() {
        assert_eq!(wf(true, "", false, false).unported(), None);
        assert_eq!(wf(false, "", false, true).unported(), None);
        assert_eq!(
            wf(false, "doc.qty > 1", false, false).unported(),
            Some("transition with a condition")
        );
        assert_eq!(
            wf(false, "", true, false).unported(),
            Some("evaluate_as_expression")
        );
        assert_eq!(wf(true, "", false, true).unported(), Some("email workflow"));
        // `evaluate_workflow_value`: without a value there is nothing to evaluate.
        let mut w = wf(false, "", true, false);
        w.states[0].update_value.clear();
        assert_eq!(w.unported(), None);
    }

    #[test]
    fn empty_states_like_index_error() {
        let e = WorkflowDef::default().first_state().map(str::to_owned);
        assert!(matches!(e, Err(e) if e.exc == ExcType::IndexError));
    }
}
