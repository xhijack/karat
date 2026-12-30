//! Permissions of the Flow DocTypes (`frappe/flow/permissions.py`, S-PERM-01, K-M6-124). The Flow feature itself is not
//! a goal of Karat (`SPEC.md:73`), but its workspace and lists show up in Desk and are opened by System Managers.

use super::{col, text};
use crate::{ADMINISTRATOR, HasPerm, PermEnv, roles, sql};
use karat_core::{BoxFuture, Ctx, Document, FrappeError, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Condition, Expr, ExprTrait, Query, SelectStatement};
use serde_json::json;

const SESSION_HAS_PERMISSION: &str = "frappe.flow.permissions.has_session_permission";
const SESSION_QUERY: &str = "frappe.flow.permissions.session_query_conditions";
const MEMORY_HAS_PERMISSION: &str = "frappe.flow.permissions.has_memory_permission";
const MEMORY_QUERY: &str = "frappe.flow.permissions.memory_query_conditions";
const ROLE_HAS_PERMISSION: &str = "frappe.flow.permissions.has_role_permission";
const ROLE_QUERY: &str = "frappe.flow.permissions.role_query_conditions";
const SKILL_HAS_PERMISSION: &str = "frappe.flow.permissions.has_skill_permission";
const SKILL_QUERY: &str = "frappe.flow.permissions.skill_query_conditions";

pub const PORTED_HAS_PERMISSION: [&str; 4] = [
    SESSION_HAS_PERMISSION,
    MEMORY_HAS_PERMISSION,
    ROLE_HAS_PERMISSION,
    SKILL_HAS_PERMISSION,
];
pub const PORTED_QUERY: [&str; 4] = [SESSION_QUERY, MEMORY_QUERY, ROLE_QUERY, SKILL_QUERY];

pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    match path {
        SESSION_HAS_PERMISSION => Some(session_has_permission),
        MEMORY_HAS_PERMISSION => Some(memory_has_permission),
        ROLE_HAS_PERMISSION => Some(role_has_permission),
        SKILL_HAS_PERMISSION => Some(skill_has_permission),
        _ => None,
    }
}

pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    match path {
        SESSION_QUERY => Some(session_query),
        MEMORY_QUERY => Some(memory_query),
        ROLE_QUERY => Some(role_query),
        SKILL_QUERY => Some(skill_query),
        _ => None,
    }
}

fn user_or_session(ctx: &Ctx, user: &str) -> String {
    if user.is_empty() {
        ctx.user.clone()
    } else {
        user.to_owned()
    }
}

async fn is_system_manager(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let mine = roles::get_roles(ctx, user).await?;
    Ok(mine.iter().any(|r| r == "System Manager"))
}

fn is_set(doc: &Document, field: &str) -> bool {
    text(doc, field).is_some_and(|v| !matches!(v.as_str(), "" | "0"))
}

fn column_of(doctype: &str, column: &str) -> SelectStatement {
    Query::select()
        .column(Alias::new(column))
        .from(Alias::new(karat_db::table_name(doctype)))
        .to_owned()
}

/// A session started by a trigger belongs to a Flow User; a Flow Run follows its session.
async fn is_personal(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    if doc.doctype == "Flow Session" {
        return Ok(is_set(doc, "personal_trigger"));
    }
    let Some(session) = text(doc, "session") else {
        return Ok(false);
    };
    let stmt = column_of("Flow Session", "name")
        .and_where(Expr::col("name").eq(session))
        .and_where(Expr::col("personal_trigger").eq(1))
        .to_owned();
    Ok(!sql::pluck_stmt(ctx, &stmt).await?.is_empty())
}

fn session_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let owner = text(doc, "owner");
        if user == ADMINISTRATOR || owner.as_deref() == Some(user) {
            return Ok(true);
        }
        if ptype == "read" && text(doc, "general_access").as_deref() == Some("Everyone") {
            return Ok(true);
        }
        if !is_system_manager(ctx, user).await? {
            return Ok(false);
        }
        if owner.as_deref() == Some("Guest") {
            return Ok(true);
        }
        Ok(text(doc, "source").as_deref() == Some("Trigger") && !is_personal(ctx, doc).await?)
    })
}

/// List side of [`session_has_permission`], without `general_access` as upstream.
fn session_condition(doctype: &str, user: &str, system_manager: bool) -> Condition {
    let owned = col(doctype, "owner").eq(user);
    if !system_manager {
        return Condition::all().add(owned);
    }
    let not_personal = if doctype == "Flow Session" {
        col(doctype, "personal_trigger").eq(0)
    } else {
        let personal = column_of("Flow Session", "name")
            .and_where(Expr::col("personal_trigger").eq(1))
            .to_owned();
        col(doctype, "session").not_in_subquery(personal)
    };
    Condition::any()
        .add(owned)
        .add(
            Condition::all()
                .add(col(doctype, "source").eq("Trigger"))
                .add(not_personal),
        )
        .add(col(doctype, "owner").eq("Guest"))
}

fn session_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let system_manager = is_system_manager(ctx, &user).await?;
        let cond = session_condition(doctype, &user, system_manager);
        Ok(Some(PermCond::Expr(cond)))
    })
}

fn memory_has_permission<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        Ok(text(doc, "scope").as_deref() != Some("User")
            || user == ADMINISTRATOR
            || text(doc, "user").as_deref() == Some(user))
    })
}

fn memory_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let cond = Condition::any()
            .add(col("Flow Agent Memory", "scope").ne("User"))
            .add(col("Flow Agent Memory", "user").eq(user));
        Ok(Some(PermCond::Expr(cond)))
    })
}

/// Without role rows, everyone who may read the DocType; with role rows, only holders of one of them.
fn role_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let mine = roles::get_roles(ctx, user).await?;
        if mine.iter().any(|r| r == "System Manager") {
            return Ok(true);
        }
        let rows = match doc.children.get("roles") {
            Some(rows) => rows.clone(),
            None => {
                let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
                crate::check::load_children_by_field(ctx, doc, &meta)
                    .await?
                    .shift_remove("roles")
                    .unwrap_or_default()
            }
        };
        let mut wanted = rows.iter().filter_map(|r| text(r, "role")).peekable();
        Ok(wanted.peek().is_none() || wanted.any(|r| mine.contains(&r)))
    })
}

fn role_condition(doctype: &str, mine: &[String]) -> Condition {
    let with_roles = column_of("Has Role", "parent")
        .and_where(Expr::col("parenttype").eq(doctype))
        .to_owned();
    let held = with_roles
        .clone()
        .and_where(Expr::col("role").is_in(mine.iter().map(String::as_str)))
        .to_owned();
    Condition::any()
        .add(col(doctype, "name").not_in_subquery(with_roles))
        .add(col(doctype, "name").in_subquery(held))
}

fn role_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let mine = roles::get_roles(ctx, &user).await?;
        if mine.iter().any(|r| r == "System Manager") {
            return Ok(None);
        }
        Ok(Some(PermCond::Expr(role_condition(doctype, &mine))))
    })
}

/// Active skills that are global or installed in an agent that `user` may read.
fn skill_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        if is_system_manager(ctx, user).await? {
            return Ok(true);
        }
        if !is_set(doc, "enabled") {
            return Ok(false);
        }
        if is_set(doc, "is_global") {
            return Ok(true);
        }
        let stmt = column_of("Flow Agent Skill", "parent")
            .and_where(Expr::col("skill").eq(text(doc, "name").unwrap_or_default()))
            .to_owned();
        for agent in sql::pluck_stmt(ctx, &stmt).await? {
            let req = HasPerm::new("Flow Agent", "read")
                .name(&agent)
                .user(user)
                .quiet();
            if crate::has_permission(ctx, req).await? {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

fn skill_condition(agents: Vec<String>) -> Condition {
    let bound = column_of("Flow Agent Skill", "skill")
        .and_where(Expr::col("parent").is_in(agents))
        .to_owned();
    Condition::all()
        .add(col("Flow Skill", "enabled").eq(1))
        .add(
            Condition::any()
                .add(col("Flow Skill", "is_global").eq(1))
                .add(col("Flow Skill", "name").in_subquery(bound)),
        )
}

fn skill_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if is_system_manager(ctx, &user).await? {
            return Ok(None);
        }
        // `frappe.get_list("Flow Agent", pluck="name", user=user)`.
        let args = ExecuteArgs::new().set("fields", json!(["name"]));
        let mut env = PermEnv::new(ctx, Some(&user));
        let rows = DatabaseQuery {
            doctype: "Flow Agent",
        }
        .execute_dicts(&mut env, &args)
        .await
        .map_err(FrappeError::from)?;
        let agents = rows
            .iter()
            .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
            .collect();
        Ok(Some(PermCond::Expr(skill_condition(agents))))
    })
}
