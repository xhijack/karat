//! Transition checks (`frappe/model/workflow.py`): who may move a document to which state.
//!
//! Rules per path:
//!
//! - DEV-68: a save that changes the state, and a submit whose state is filled by `set_workflow_state_on_action`, check
//!   the role and the approval ([`has_approval_access`]); that submit needs a transition to the resulting state.
//! - DEV-95: a cancel needs a transition to a state with document status 2, when the Workflow has such a transition.

use super::{State, Transition, WorkflowDef, active, get_workflow};
use crate::{Action, AsDict, DocState, Metas, pyval};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `frappe.bold(x)`.
fn bold(v: &Value) -> String {
    format!("<strong>{}</strong>", pyval::cstr(v))
}

/// `doc.get(workflow_state_field)`, `None` when falsy.
fn state_of(doc: &Document, wf: &WorkflowDef) -> Option<Value> {
    doc.get(&wf.state_field)
        .filter(|v| pyval::truthy(v))
        .cloned()
}

fn is(value: &Value, state: &str) -> bool {
    pyval::as_str(value) == Some(state)
}

/// `has_approval_access(user, doc, transition)`: the document owner may only run transitions with
/// `allow_self_approval`.
pub fn has_approval_access(user: &str, doc: &Document, transition: &Transition) -> bool {
    user == "Administrator"
        || transition.allow_self_approval
        || doc.get("owner").and_then(pyval::as_str) != Some(user)
}

/// The transitions from state `current` whose role the session user holds.
async fn by_role<'w>(
    ctx: &mut Ctx,
    wf: &'w WorkflowDef,
    current: &Value,
) -> FrappeResult<Vec<&'w Transition>> {
    let user = ctx.user.clone();
    let roles = karat_perm::get_roles(ctx, &user).await?;
    Ok(wf
        .transitions
        .iter()
        .filter(|t| is(current, &t.state) && roles.contains(&t.allowed))
        .collect())
}

/// `get_transitions(doc, workflow, raise_exception)`: `doc` is already loaded from the DB. A transition with a
/// `condition` that gets as far as evaluation: D-4.
pub(crate) async fn possible<'w>(
    ctx: &mut Ctx,
    doc: &Document,
    wf: &'w WorkflowDef,
    raise_exception: bool,
) -> FrappeResult<Vec<&'w Transition>> {
    if doc.get("__islocal").is_some_and(pyval::truthy) {
        return Ok(Vec::new());
    }
    karat_perm::check_permission(ctx, doc, "read").await?;
    from_state(ctx, doc, wf, raise_exception).await
}

/// The part of [`possible`] after the read permission check.
async fn from_state<'w>(
    ctx: &mut Ctx,
    doc: &Document,
    wf: &'w WorkflowDef,
    raise_exception: bool,
) -> FrappeResult<Vec<&'w Transition>> {
    let Some(current) = state_of(doc, wf) else {
        if raise_exception {
            return Err(FrappeError::new(ExcType::WorkflowStateError, ""));
        }
        return Err(ctx.throw(ExcType::WorkflowStateError, "Workflow State not set"));
    };
    let found = by_role(ctx, wf, &current).await?;
    if found.iter().any(|t| !t.condition.is_empty()) {
        super::check_def(wf)?;
    }
    Ok(found)
}

/// `frappe.model.workflow.get_transitions` for a stored document that is already loaded: the transitions and their
/// `as_dict()`. The read permission is checked before the Workflow is looked up.
pub async fn get_transitions(
    ctx: &mut Ctx,
    doc: &Document,
    raise_exception: bool,
) -> FrappeResult<Vec<(Transition, Map<String, Json>)>> {
    karat_perm::check_permission(ctx, doc, "read").await?;
    let wf = get_workflow(ctx, &doc.doctype).await?;
    let metas = Metas::load(ctx, "Workflow Transition").await?;
    from_state(ctx, doc, &wf, raise_exception)
        .await?
        .into_iter()
        .map(|t| {
            Ok((
                t.clone(),
                crate::as_dict(&t.row, &metas, AsDict::default())?,
            ))
        })
        .collect()
}

/// `frappe.model.workflow.can_cancel_document(doctype)`: false when there is a transition to a state with document
/// status 2, because the cancel must go through that transition.
pub async fn can_cancel_document(ctx: &mut Ctx, doctype: &str) -> FrappeResult<bool> {
    let wf = get_workflow(ctx, doctype).await?;
    Ok(!wf.transitions.iter().any(|t| is_cancelling(&wf, t)))
}

fn is_cancelling(wf: &WorkflowDef, t: &Transition) -> bool {
    wf.states
        .iter()
        .any(|s| s.doc_status == "2" && s.state == t.next_state)
}

fn not_allowed(ctx: &mut Ctx, from: &Value, to: &Value) -> FrappeError {
    ctx.throw(
        ExcType::WorkflowPermissionError,
        format!(
            "Workflow State transition not allowed from {} to {}",
            bold(from),
            bold(to)
        ),
    )
}

/// The session user holds one of the `transitions` (from `from` to `to`) and may approve `doc`.
fn check_allowed(
    ctx: &mut Ctx,
    doc: &Document,
    transitions: &[&Transition],
    from: &Value,
    to: &Value,
) -> FrappeResult<()> {
    if transitions.is_empty() {
        return Err(not_allowed(ctx, from, to));
    }
    if transitions
        .iter()
        .any(|t| has_approval_access(&ctx.user, doc, t))
    {
        return Ok(());
    }
    Err(ctx.throw(ExcType::ValidationError, "Self approval is not allowed"))
}

/// `Document.validate_workflow()` (`model/document.py` 1135-1145): `workflow.validate_workflow(doc)`, then
/// `set_workflow_state_on_action` for actions other than saving a draft. The cancel rule is in [`check_cancel`].
pub(crate) async fn validate_workflow(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let Some(wf) = active(ctx, &st.doc.doctype).await? else {
        return Ok(());
    };
    let first = Value::from(wf.first_state()?);
    let current = st
        .doc_before_save
        .as_ref()
        .and_then(|d| state_of(d, &wf))
        .unwrap_or_else(|| first.clone());
    let next = state_of(&st.doc, &wf).unwrap_or(first);
    st.doc.set(wf.state_field.as_str(), next.clone());
    if !wf.states.iter().any(|s| is(&current, &s.state)) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!(
                "{} is not a valid Workflow State. Please update your Workflow and try again.",
                bold(&current)
            ),
        ));
    }
    if !pyval::py_eq(&current, &next) {
        // A new document may only start from the first state.
        let Some(before) = st.doc_before_save.as_ref() else {
            return Err(not_allowed(ctx, &current, &next));
        };
        let mut found = possible(ctx, before, &wf, false).await?;
        found.retain(|t| is(&next, &t.next_state));
        // DEV-68: the same rule as `apply_workflow`.
        check_allowed(ctx, before, &found, &current, &next)?;
    }
    if st.action == Some(Action::Save) {
        return Ok(());
    }
    set_state_on_action(st, &wf);
    let result = st.doc.get(&wf.state_field).cloned().unwrap_or(Value::Null);
    if st.action == Some(Action::Submit)
        && !pyval::py_eq(&result, &next)
        && !pyval::py_eq(&result, &current)
        && wf.transitions.iter().any(|t| is(&result, &t.next_state))
    {
        // DEV-68: the same rule as `apply_workflow`.
        let mut found = by_role(ctx, &wf, &current).await?;
        found.retain(|t| is(&result, &t.next_state));
        let doc = st.doc_before_save.as_ref().unwrap_or(&st.doc);
        check_allowed(ctx, doc, &found, &current, &result)?;
    }
    Ok(())
}

/// `set_workflow_state_on_action(doc, workflow_name, action)` for `submit` and `update_after_submit` (both `"1"`): a
/// state that already matches `docstatus` is left alone, otherwise the first state with document status 1.
fn set_state_on_action(st: &mut DocState, wf: &WorkflowDef) {
    let docstatus = st.doc.docstatus();
    let current = st.doc.get(&wf.state_field).cloned().unwrap_or(Value::Null);
    let fits = |s: &State| is(&current, &s.state) && s.docstatus() == docstatus;
    if wf.states.iter().any(fits) {
        return;
    }
    if let Some(s) = wf.states.iter().find(|s| s.doc_status == "1") {
        st.doc.set(wf.state_field.as_str(), s.state.as_str());
    }
}

/// DEV-95: when the Workflow has a transition to a state with document status 2, a cancel needs such a transition from
/// the stored state, held by the session user, with the same conditions as `apply_workflow`. A request that also
/// changes the state needs that transition to the state it sends, even when the Workflow has none. Without a cancel
/// transition and without a state change, only the cancel permission of the DocType applies (`can_cancel_document` is
/// true).
pub(crate) async fn check_cancel(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(wf) = active(ctx, &st.doc.doctype).await? else {
        return Ok(());
    };
    let before = st.doc_before_save.as_ref().unwrap_or(&st.doc);
    let stored = state_of(before, &wf);
    let requested = state_of(&st.doc, &wf);
    let changed = match (&stored, &requested) {
        (Some(a), Some(b)) => !pyval::py_eq(a, b),
        (a, b) => a.is_some() != b.is_some(),
    };
    let target = if changed {
        requested.unwrap_or(Value::Null)
    } else {
        match wf.transitions.iter().find(|t| is_cancelling(&wf, t)) {
            Some(t) => Value::from(t.next_state.as_str()),
            None => return Ok(()),
        }
    };
    let current = match stored {
        Some(s) => s,
        None => Value::from(wf.first_state()?),
    };
    let mut found = by_role(ctx, &wf, &current).await?;
    found.retain(|t| is_cancelling(&wf, t) && (!changed || is(&target, &t.next_state)));
    check_allowed(ctx, before, &found, &current, &target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(allow_self: bool) -> Transition {
        Transition {
            allow_self_approval: allow_self,
            ..Transition::default()
        }
    }

    #[test]
    fn approval_of_own_document() {
        let mut doc = Document::new("KT Submittable");
        doc.set("owner", "a@x.com");
        assert!(!has_approval_access("a@x.com", &doc, &t(false)));
        assert!(has_approval_access("a@x.com", &doc, &t(true)));
        assert!(has_approval_access("b@x.com", &doc, &t(false)));
        doc.set("owner", "Administrator");
        assert!(has_approval_access("Administrator", &doc, &t(false)));
    }
}
