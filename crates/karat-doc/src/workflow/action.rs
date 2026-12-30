//! Workflow Action (`frappe/workflow/doctype/workflow_action/workflow_action.py`): `process_workflow_actions` from
//! `doc_events["*"]` (`on_update`, `on_update_after_submit`, `on_cancel`, `on_trash`). Workflow emails are D-4
//! (S-DOC-24, rejected before the save).

use super::{WorkflowDef, active};
use crate::controller::Event;
use crate::{DocState, lifecycle, pyval};
use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Value as Json, json};

pub const DOCTYPE: &str = "Workflow Action";

/// `process_workflow_actions(doc, state)`.
pub(crate) async fn process_workflow_actions(
    ctx: &mut Ctx,
    st: &DocState,
    ev: Event,
) -> FrappeResult<()> {
    let doctype = st.doc.doctype.clone();
    let Some(wf) = active(ctx, &doctype).await? else {
        return Ok(());
    };
    let name = Value::Str(st.doc.get("name").map(pyval::cstr).unwrap_or_default());
    if ev == Event::OnTrash {
        // `clear_workflow_actions`: the `Workflow Action Permitted Role` rows are left behind, as upstream.
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabWorkflow Action` WHERE `reference_name` = ? AND `reference_doctype` = ?",
            &[name, Value::Str(doctype)],
        )
        .await?;
        return Ok(());
    }
    let state = st.doc.get(&wf.state_field).cloned().unwrap_or(Value::Null);
    // `is_workflow_action_already_created`: an open action for the same state.
    let open = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabWorkflow Action` WHERE `reference_name` = ? AND `reference_doctype` = ? \
         AND `workflow_state` <=> ? AND `status` = 'Open' LIMIT 1",
        &[name.clone(), Value::from(doctype.as_str()), state.clone()],
    )
    .await?;
    if !open.is_empty() {
        return Ok(());
    }
    complete_action(ctx, &wf, &doctype, &name, &state).await?;
    // `clear_doctype_notifications("Workflow Action")`.
    let key = format!("notification_count:{DOCTYPE}");
    crate::cache_keys::delete(ctx, &[key.as_str()]).await?;
    let roles = next_roles(&wf, &state);
    if roles.is_empty() {
        return Ok(());
    }
    // `create_workflow_actions_for_roles`.
    let rows: Vec<Json> = roles.iter().map(|r| json!({ "role": r })).collect();
    let values = IndexMap::from([
        ("reference_doctype".to_owned(), Value::Str(doctype)),
        ("reference_name".to_owned(), name),
        ("workflow_state".to_owned(), state),
        ("status".to_owned(), Value::from("Open")),
        ("permitted_roles".to_owned(), Value::Json(Json::Array(rows))),
    ]);
    let mut action = DocState::from_values(ctx, DOCTYPE, values).await?;
    action.flags.ignore_permissions = true;
    lifecycle::insert(ctx, &mut action).await
}

/// `get_next_possible_transitions`, then the set of their `allowed`: the transitions from `state` whose target state is
/// not optional.
fn next_roles<'w>(wf: &'w WorkflowDef, state: &Value) -> Vec<&'w str> {
    let mut roles = Vec::new();
    for t in &wf.transitions {
        let optional = wf
            .states
            .iter()
            .find(|s| s.state == t.next_state)
            .is_some_and(|s| s.is_optional_state);
        let role = t.allowed.as_str();
        if pyval::as_str(state) == Some(t.state.as_str()) && !optional && !roles.contains(&role) {
            roles.push(role);
        }
    }
    roles
}

/// `update_completed_workflow_actions(doc, workflow, workflow_state)`: one open Workflow Action for a role of the
/// session user that has a transition to `state` becomes `Completed`.
async fn complete_action(
    ctx: &mut Ctx,
    wf: &WorkflowDef,
    doctype: &str,
    name: &Value,
    state: &Value,
) -> FrappeResult<()> {
    let user = ctx.user.clone();
    let mine = karat_perm::get_roles(ctx, &user).await?;
    let roles: Vec<&str> = wf
        .transitions
        .iter()
        .filter(|t| pyval::as_str(state) == Some(t.next_state.as_str()))
        .map(|t| t.allowed.as_str())
        .filter(|r| mine.iter().any(|m| m == r))
        .collect();
    if roles.is_empty() {
        return Ok(());
    }
    // `get_workflow_action_by_role`.
    let mut params = vec![name.clone(), Value::from(doctype)];
    params.extend(roles.iter().map(|r| Value::from(*r)));
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT a.`name`, r.`role` FROM `tabWorkflow Action` a \
             JOIN `tabWorkflow Action Permitted Role` r ON a.`name` = r.`parent` \
             WHERE a.`reference_name` = ? AND a.`reference_doctype` = ? AND a.`status` = 'Open' \
             AND r.`role` IN ({}) ORDER BY r.`role` LIMIT 1",
            vec!["?"; roles.len()].join(", ")
        ),
        &params,
    )
    .await?;
    let Some(row) = rows.first() else {
        return Ok(());
    };
    let get = |f: &str| row.get(f).cloned().unwrap_or(Value::Null);
    let now = crate::defaults::now_str(ctx)?;
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabWorkflow Action` SET `status` = 'Completed', `completed_by` = ?, `completed_by_role` = ?, \
         `modified` = ?, `modified_by` = ? WHERE `name` = ?",
        &[
            Value::from(user.as_str()),
            get("role"),
            Value::Str(now),
            Value::from(user.as_str()),
            get("name"),
        ],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{State, Transition};
    use super::*;

    #[test]
    fn roles_without_optional_states_and_duplicates() {
        let t = |state: &str, next: &str, role: &str| Transition {
            state: state.into(),
            next_state: next.into(),
            allowed: role.into(),
            ..Transition::default()
        };
        let s = |state: &str, optional: bool| State {
            state: state.into(),
            is_optional_state: optional,
            ..State::default()
        };
        let wf = WorkflowDef {
            states: vec![s("A", false), s("B", false), s("C", true)],
            transitions: vec![
                t("A", "B", "R1"),
                t("A", "B", "R1"),
                t("A", "C", "R2"),
                t("B", "A", "R3"),
            ],
            ..WorkflowDef::default()
        };
        assert_eq!(next_roles(&wf, &Value::from("A")), ["R1"]);
        assert_eq!(next_roles(&wf, &Value::from("B")), ["R3"]);
        assert!(next_roles(&wf, &Value::from("C")).is_empty());
        assert!(next_roles(&wf, &Value::Null).is_empty());
    }
}
