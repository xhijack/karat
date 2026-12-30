//! User roles through the document: `add_roles`/`remove_roles` (`user.py` 826-838) and the module methods
//! `bulk_add_roles`/ `bulk_remove_roles` (`user.py` 1791-1882, `user_list.js:74`) with `_validate_bulk_role_args`,
//! `_assign_roles`, `_unassign_roles` (a `long` queue job for more than 20 users).

use super::row_str;
use crate::DocState;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::messages::MsgPrint;
use karat_core::{Ctx, ExcType, FrappeResult};
use serde_json::{Map, Value as Json};

/// Path job `_assign_roles`.
pub const ASSIGN_ROLES: &str = "frappe.core.doctype.user.user._assign_roles";
/// Path job `_unassign_roles`.
pub const UNASSIGN_ROLES: &str = "frappe.core.doctype.user.user._unassign_roles";

/// `add_roles(*roles)`: `append_roles(*roles)`, then `self.save()`.
pub async fn add_roles(ctx: &mut Ctx, st: &mut DocState, roles: &[String]) -> FrappeResult<()> {
    super::validate::append_roles(st, roles)?;
    Box::pin(crate::lifecycle::save(ctx, st)).await
}

/// `remove_roles(*roles)`: the rows of the given roles are dropped (the last row per role, like the dict `{d.role: d}`
/// that keeps the last row per role), then `self.save()`.
pub async fn remove_roles(ctx: &mut Ctx, st: &mut DocState, roles: &[String]) -> FrappeResult<()> {
    if let Some(table) = st.doc.children.get_mut("roles") {
        for role in roles {
            // `existing_roles = {d.role: d for d in self.get("roles")}`: the last row with that role.
            if let Some(idx) = table
                .iter()
                .rposition(|r| row_str(r, "role").as_deref() == Some(role.as_str()))
            {
                table.remove(idx);
            }
        }
    }
    Box::pin(crate::lifecycle::save(ctx, st)).await
}

/// `_validate_bulk_role_args(users, roles)` (1855-1868): str -> `frappe.parse_json`; not a list of str ->
/// `throw("Users must be a list of string identifiers.")` / `"Roles must be a list of string identifiers."`.
pub fn validate_bulk_role_args(
    ctx: &mut Ctx,
    users: &Json,
    roles: &Json,
) -> FrappeResult<(Vec<String>, Vec<String>)> {
    let users = karat_core::json::parse_json(users)?;
    let roles = karat_core::json::parse_json(roles)?;
    let Some(users) = str_list(&users) else {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Users must be a list of string identifiers.",
        ));
    };
    let Some(roles) = str_list(&roles) else {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Roles must be a list of string identifiers.",
        ));
    };
    Ok((users, roles))
}

fn str_list(v: &Json) -> Option<Vec<String>> {
    match v {
        Json::Array(items) => items
            .iter()
            .map(|i| i.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

/// Direction of the bulk operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkOp {
    Add,
    Remove,
}

impl BulkOp {
    fn job(self) -> &'static str {
        match self {
            BulkOp::Add => ASSIGN_ROLES,
            BulkOp::Remove => UNASSIGN_ROLES,
        }
    }
}

/// `bulk_add_roles`/`bulk_remove_roles` (1791-1852): `frappe.has_permission("User", "write", throw=True)`,
/// argument validation, empty -> None; more than 500 users -> throw; more than 20 -> enqueue `long` after commit
/// and the alert "queued"; otherwise synchronous and a green alert.
pub async fn bulk_roles(ctx: &mut Ctx, users: &Json, roles: &Json, op: BulkOp) -> FrappeResult<()> {
    karat_perm::has_permission_or_throw(ctx, karat_perm::HasPerm::new(super::DOCTYPE, "write"))
        .await?;
    let (users, roles) = validate_bulk_role_args(ctx, users, roles)?;
    if users.is_empty() || roles.is_empty() {
        return Ok(());
    }
    let n = users.len();
    if n > 500 {
        let msg = match op {
            BulkOp::Add => "Bulk role assignment is limited to 500 users at a time.",
            BulkOp::Remove => "Bulk role unassignment is limited to 500 users at a time.",
        };
        return Err(ctx.throw(ExcType::ValidationError, msg));
    }
    if n > 20 {
        let mut req = EnqueueRequest::new(op.job());
        req.queue = QueueName::Long;
        req.enqueue_after_commit = true;
        let mut kwargs = Map::new();
        kwargs.insert("users".into(), Json::from(users.clone()));
        kwargs.insert("roles".into(), Json::from(roles.clone()));
        req.kwargs = kwargs;
        ctx.enqueue(req).await?;
        let msg = match op {
            BulkOp::Add => {
                format!("Role assignment for {n} users has been queued in the background.")
            }
            BulkOp::Remove => {
                format!("Role removal for {n} users has been queued in the background.")
            }
        };
        return ctx.msgprint(MsgPrint::new(msg).alert());
    }
    run_bulk(ctx, &users, &roles, op).await?;
    let msg = match op {
        BulkOp::Add => format!("Roles successfully added to {n} users."),
        BulkOp::Remove => format!("Roles successfully removed from {n} users."),
    };
    ctx.msgprint(MsgPrint::new(msg).alert().indicator("green"))
}

/// `_assign_roles(users, roles)` / `_unassign_roles(users, roles)`: `frappe.get_doc("User", user_id)`, then
/// `add_roles(*roles)` / `remove_roles(*roles)` per user.
pub async fn run_bulk(
    ctx: &mut Ctx,
    users: &[String],
    roles: &[String],
    op: BulkOp,
) -> FrappeResult<()> {
    for user in users {
        let Some(loaded) = crate::load::get_doc(ctx, super::DOCTYPE, user, false).await? else {
            return Err(crate::load::not_found(ctx, super::DOCTYPE, user));
        };
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        match op {
            BulkOp::Add => add_roles(ctx, &mut st, roles).await?,
            BulkOp::Remove => remove_roles(ctx, &mut st, roles).await?,
        }
    }
    Ok(())
}

/// Job arguments `users`/`roles` (list of str).
pub fn job_args(kwargs: &Map<String, Json>) -> FrappeResult<(Vec<String>, Vec<String>)> {
    let get = |k: &str| {
        kwargs.get(k).and_then(str_list).ok_or_else(|| {
            karat_core::FrappeError::new(
                ExcType::TypeError,
                format!("missing 1 required positional argument: '{k}'"),
            )
        })
    };
    Ok((get("users")?, get("roles")?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `_validate_bulk_role_args`: `frappe.parse_json` for text, then a list of texts.
    #[tokio::test]
    async fn bulk_arguments() {
        let mut ctx = crate::error_log::tests::mem_ctx();
        let mut parse = |users: Json, roles: Json| {
            validate_bulk_role_args(&mut ctx, &users, &roles).map_err(|e| e.exc)
        };
        let list = |v: &str| vec![v.to_owned()];
        assert_eq!(
            parse(json!("[\"a\"]"), json!(["b"])),
            Ok((list("a"), list("b")))
        );
        assert_eq!(
            parse(json!("\"a\""), json!([])),
            Err(ExcType::ValidationError)
        );
        assert_eq!(
            parse(json!([1]), json!("x")),
            Err(ExcType::OrjsonJSONDecodeError)
        );
        let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
        assert_eq!(
            parse(json!(over), json!([])),
            Err(ExcType::OrjsonJSONDecodeError)
        );
    }

    #[test]
    fn list_of_text() {
        assert_eq!(
            str_list(&json!(["a", "b"])),
            Some(vec!["a".into(), "b".into()])
        );
        assert_eq!(str_list(&json!(["a", 1])), None);
        assert_eq!(str_list(&json!("a")), None);
    }
}
