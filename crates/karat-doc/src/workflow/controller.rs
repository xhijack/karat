//! `Ported` Workflow controller (`frappe/workflow/doctype/workflow/workflow.py`) and the other workflow DocTypes, whose
//! classes are empty.
//!
//! - `validate`: `set_active` (other Workflows for the same DocType are turned off), `validate_docstatus`. An active
//!   Workflow that uses M7 parts is rejected first (S-DOC-24).
//! - `on_update`: drop the cache of the target DocType, create the Custom Field for the state when it does not exist
//!   (DDL, commits), then fill the state of documents where it is still empty.
//! - `on_trash`: drop the cache of the target DocType.

use super::{DOCTYPE, State, Transition, WorkflowDef, action, check_def, text};
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::custom::{clear_cache_for, custom_field};
use crate::{DocState, guard, lifecycle};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// Events claimed (Workflow manifest: `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate, Event::OnTrash];

/// DocTypes of the Workflow module with an empty `Document` class.
const PLAIN: [&str; 8] = [
    action::DOCTYPE,
    "Workflow Action Master",
    "Workflow Action Permitted Role",
    "Workflow Document State",
    "Workflow State",
    "Workflow Transition",
    "Workflow Transition Task",
    "Workflow Transition Tasks",
];

/// Controller Workflow.
pub struct WorkflowController;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(WorkflowController));
    for doctype in PLAIN {
        reg.plain(doctype);
    }
}

impl DocController for WorkflowController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => {
                    clear_cache_for(ctx, Some(&text(&st.doc, "document_type"))).await?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "WorkflowController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

async fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let def = WorkflowDef::from_doc(&st.doc);
    let document_type = text(&st.doc, "document_type");
    if super::flag(&st.doc, "is_active") {
        check_def(&def)?;
        // `set_active`.
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabWorkflow` SET `is_active` = 0 WHERE `document_type` = ?",
            &[Value::from(document_type.as_str())],
        )
        .await?;
    }
    let submittable = karat_meta::get_meta(ctx, &document_type)
        .await?
        .truthy("is_submittable");
    match docstatus_error(&def, &document_type, submittable) {
        Some(msg) => Err(ctx.throw(ExcType::ValidationError, msg)),
        None => Ok(()),
    }
}

/// `validate_docstatus`: the message of the first violation.
fn docstatus_error(def: &WorkflowDef, document_type: &str, submittable: bool) -> Option<String> {
    if !submittable && let Some(s) = def.states.iter().find(|s| s.docstatus() != 0) {
        return Some(format!(
            "Workflow State '{}' has Document Status {}, but DocType '{document_type}' is not submittable. \
             Only Document Status 0 (Draft) is allowed for non-submittable DocTypes.",
            s.state, s.doc_status
        ));
    }
    let find = |t: &Transition, field: &str| -> Result<&State, String> {
        let name = text(&t.row, field);
        def.states.iter().find(|s| s.state == name).ok_or_else(|| {
            let empty = t.row.get(field).is_none_or(Value::is_null);
            let shown = if empty { "None" } else { name.as_str() };
            format!("{shown} not a valid State")
        })
    };
    for t in &def.transitions {
        let (from, to) = match (find(t, "state"), find(t, "next_state")) {
            (Ok(a), Ok(b)) => (a.docstatus(), b.docstatus()),
            (Err(e), _) | (_, Err(e)) => return Some(e),
        };
        let idx = text(&t.row, "idx");
        if from == 2 {
            return Some(format!(
                "Cannot change state of Cancelled Document. Transition row {idx}"
            ));
        }
        if from == 1 && to == 0 {
            return Some(format!(
                "Submitted Document cannot be converted back to draft. Transition row {idx}"
            ));
        }
        if from == 0 && to == 2 {
            return Some(format!(
                "Cannot cancel before submitting. See Transition {idx}"
            ));
        }
    }
    None
}

async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let def = WorkflowDef::from_doc(&st.doc);
    let document_type = text(&st.doc, "document_type");
    clear_cache_for(ctx, Some(&document_type)).await?;
    let meta = karat_meta::get_meta(ctx, &document_type).await?;
    if meta.get_field(&def.state_field).is_none() {
        create_state_field(ctx, st, &document_type, &def.state_field).await?;
    }
    // `update_default_workflow_status`: the first state per document status for documents without a state.
    let field = karat_db::quote_ident(&def.state_field);
    let sql = format!(
        "UPDATE {} SET {field} = ? WHERE ({field} IS NULL OR {field} = '') AND `docstatus` = ?",
        karat_db::quote_ident(&karat_db::table_name(&document_type))
    );
    let mut done: Vec<&str> = Vec::new();
    for s in &def.states {
        if done.contains(&s.doc_status.as_str()) {
            continue;
        }
        done.push(&s.doc_status);
        let params = [
            Value::from(s.state.as_str()),
            Value::from(s.doc_status.as_str()),
        ];
        karat_db::execute(&mut ctx.db, &sql, &params).await?;
    }
    Ok(())
}

/// `create_custom_field_for_workflow_state` when that field is not in the meta. Saving a Custom Field commits (DDL), so
/// the side documents that the Workflow save writes afterwards are checked first (like
/// `custom_field::precheck_writes_after_ddl`).
async fn create_state_field(
    ctx: &mut Ctx,
    st: &DocState,
    document_type: &str,
    fieldname: &str,
) -> FrappeResult<()> {
    let mut later = Vec::new();
    if st.doc_before_save.is_some() && st.meta().truthy("track_changes") {
        later.push("Version");
    }
    if st.flags.in_insert && guard::follows_created_documents(ctx).await? {
        later.push("Document Follow");
    }
    guard::precheck_after_ddl(ctx, &later, &[]).await?;
    let mut values: IndexMap<String, Value> = [
        ("dt", document_type),
        ("fieldname", fieldname),
        ("label", &py_title(&fieldname.replace('_', " "))),
        ("fieldtype", "Link"),
        ("options", "Workflow State"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), Value::from(v)))
    .collect();
    for check in ["__islocal", "hidden", "allow_on_submit", "no_copy"] {
        values.insert(check.to_owned(), Value::Int(1));
    }
    let mut cf = DocState::from_values(ctx, custom_field::DOCTYPE, values).await?;
    lifecycle::save(ctx, &mut cf).await?;
    ctx.msgprint(MsgPrint::new(format!(
        "Created Custom Field {fieldname} in {document_type}"
    )))
}

/// `str.title()`.
fn py_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        if inside {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        inside = c.is_alphabetic();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Document;

    #[test]
    fn state_field_title() {
        assert_eq!(py_title("workflow state"), "Workflow State");
        assert_eq!(py_title("status2 kt ABC"), "Status2 Kt Abc");
    }

    fn def(states: &[(&str, &str)], transitions: &[(&str, &str)]) -> WorkflowDef {
        WorkflowDef {
            states: states
                .iter()
                .map(|(s, d)| State {
                    state: (*s).into(),
                    doc_status: (*d).into(),
                    ..State::default()
                })
                .collect(),
            transitions: transitions
                .iter()
                .enumerate()
                .map(|(i, (a, b))| {
                    let mut row = Document::new("Workflow Transition");
                    row.set("idx", i as i64 + 1);
                    // "-" = the column is NULL.
                    for (field, v) in [("state", *a), ("next_state", *b)] {
                        let v = if v == "-" { Value::Null } else { v.into() };
                        row.set(field, v);
                    }
                    Transition::from_row(&row)
                })
                .collect(),
            ..WorkflowDef::default()
        }
    }

    #[test]
    fn validate_docstatus() {
        let s = [("A", "0"), ("B", "1"), ("C", "2")];
        let msg = |t: &[(&str, &str)]| docstatus_error(&def(&s, t), "KT Submittable", true);
        assert_eq!(msg(&[("A", "A"), ("A", "B"), ("B", "B"), ("B", "C")]), None);
        assert_eq!(msg(&[("A", "X")]).as_deref(), Some("X not a valid State"));
        assert_eq!(msg(&[("Y", "X")]).as_deref(), Some("Y not a valid State"));
        assert_eq!(
            msg(&[("A", "-")]).as_deref(),
            Some("None not a valid State")
        );
        assert_eq!(msg(&[("", "A")]).as_deref(), Some(" not a valid State"));
        assert_eq!(
            msg(&[("A", "B"), ("C", "C")]).as_deref(),
            Some("Cannot change state of Cancelled Document. Transition row 2")
        );
        assert_eq!(
            msg(&[("B", "A")]).as_deref(),
            Some("Submitted Document cannot be converted back to draft. Transition row 1")
        );
        assert_eq!(
            msg(&[("A", "C")]).as_deref(),
            Some("Cannot cancel before submitting. See Transition 1")
        );
        assert!(docstatus_error(&def(&s, &[]), "KT Simple", false).is_some());
        assert_eq!(
            docstatus_error(&def(&[("A", "0")], &[]), "KT Simple", false),
            None
        );
    }
}
