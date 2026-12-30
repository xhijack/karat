//! Port of the frappe permission hooks of M5 S14 (S-PERM-01, FR-DESK-7, `docs/m5/plan.md` part 3.2 S14): Tag Link and
//! Document Follow.
//!
//! | DocType | `has_permission` | `permission_query_conditions` |
//! | --- | --- | --- |
//! | Tag Link | (none) | `desk/doctype/tag_link/tag_link.py:get_permission_query_conditions` |
//! | Document Follow | `email/doctype/document_follow/document_follow.py:has_permission` | `get_permission_query_conditions` |
//! | Communication | `core/doctype/communication/communication.py:has_permission` (M6 S12) | `core/doctype/communication/communication.py:get_permission_query_conditions_for_communication` |
//! | Workflow Action | `workflow/doctype/workflow_action/workflow_action.py:has_permission` (M6 S15) | `get_permission_query_conditions` |
//!
//! The query conditions of Communication and Workflow Action are also used by
//! `frappe.desk.notifications.get_notification_info` (R0B-2, K-M5-8), which counts both DocTypes with `frappe.get_list`
//! for every user who can read them (Communication: role All `if_owner`; Workflow Action: Desk User).

use super::{col, text};
use crate::{ADMINISTRATOR, HasPerm, has_permission, roles, sql};
use karat_core::ctx::MAX_NESTED;
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Asterisk, Condition, Expr, ExprTrait, Query};
use std::collections::{BTreeSet, HashSet};

const TAG_LINK_QUERY: &str =
    "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions";
const DF_HAS_PERMISSION: &str =
    "frappe.email.doctype.document_follow.document_follow.has_permission";
const DF_QUERY: &str =
    "frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions";
const COMMUNICATION_HAS_PERMISSION: &str =
    "frappe.core.doctype.communication.communication.has_permission";
const COMMUNICATION_QUERY: &str = "frappe.core.doctype.communication.communication.get_permission_query_conditions_for_communication";
const WORKFLOW_ACTION_HAS_PERMISSION: &str =
    "frappe.workflow.doctype.workflow_action.workflow_action.has_permission";
const WORKFLOW_ACTION_QUERY: &str =
    "frappe.workflow.doctype.workflow_action.workflow_action.get_permission_query_conditions";

/// Manifest paths of `has_permission` ported by this submodule.
pub const PORTED_HAS_PERMISSION: [&str; 3] = [
    DF_HAS_PERMISSION,
    COMMUNICATION_HAS_PERMISSION,
    WORKFLOW_ACTION_HAS_PERMISSION,
];

/// Manifest paths of `permission_query_conditions` ported by this submodule.
pub const PORTED_QUERY: [&str; 4] = [
    TAG_LINK_QUERY,
    DF_QUERY,
    COMMUNICATION_QUERY,
    WORKFLOW_ACTION_QUERY,
];

/// This submodule's `has_permission` implementation for the manifest `path` (None = not owned by this submodule).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    Some(match path {
        DF_HAS_PERMISSION => document_follow_has_permission,
        COMMUNICATION_HAS_PERMISSION => communication_has_permission,
        WORKFLOW_ACTION_HAS_PERMISSION => workflow_action_has_permission,
        _ => return None,
    })
}

/// This submodule's `permission_query_conditions` implementation for the manifest `path` (None = not owned by this
/// submodule).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    Some(match path {
        TAG_LINK_QUERY => tag_link_query,
        DF_QUERY => document_follow_query,
        COMMUNICATION_QUERY => communication_query,
        WORKFLOW_ACTION_QUERY => workflow_action_query,
        _ => return None,
    })
}

/// `user or frappe.session.user`.
fn user_or_session(ctx: &Ctx, user: &str) -> String {
    if user.is_empty() {
        ctx.user.clone()
    } else {
        user.to_owned()
    }
}

async fn is_system_manager(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    Ok(roles::get_roles(ctx, user)
        .await?
        .iter()
        .any(|r| r == "System Manager"))
}

/// `document_follow.py:has_permission(doc, ptype, user)`: System Manager everything; otherwise `doc.user == user`.
fn document_follow_allows(system_manager: bool, doc: &Document, user: &str) -> bool {
    system_manager || text(doc, "user").as_deref() == Some(user)
}

fn document_follow_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let sm = is_system_manager(ctx, &user).await?;
        Ok(document_follow_allows(sm, doc, &user))
    })
}

/// `communication.py:has_permission(doc, ptype, user)`: read follows the read permission of the referenced document. A
/// circular reference chain is rejected (upstream: `RecursionError`); other chains are followed to their end, as deep
/// as `MAX_NESTED` (DEV-80).
fn communication_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let reference = |field| text(doc, field).filter(|v| !v.is_empty());
        let (Some(doctype), Some(name)) =
            (reference("reference_doctype"), reference("reference_name"))
        else {
            return Ok(true);
        };
        if ptype != "read" {
            return Ok(true);
        }
        if doctype == "Communication" {
            if doc.name() == Some(name.as_str()) {
                return Ok(true);
            }
            if is_circular(ctx, &name).await? {
                return Ok(false);
            }
        }
        let user = user_or_session(ctx, user);
        let req = HasPerm::new(&doctype, "read")
            .name(&name)
            .user(&user)
            .quiet();
        has_permission(ctx, req).await
    })
}

/// The Communication reference chain that starts at `name` returns to a name it has already passed. A reference to
/// itself is the end. A chain longer than `MAX_NESTED` is not traced: [`has_permission`] rejects it.
async fn is_circular(ctx: &mut Ctx, name: &str) -> FrappeResult<bool> {
    let sql = "SELECT `reference_name` FROM `tabCommunication` WHERE `name` = ? \
               AND `reference_doctype` = 'Communication' AND `reference_name` != `name`";
    let mut seen = HashSet::new();
    let mut name = name.to_owned();
    for _ in 0..MAX_NESTED {
        let rows = karat_db::sql(&mut ctx.db, sql, &[name.as_str().into()]).await?;
        let Some(Value::Str(next)) = rows.first().and_then(|r| r.get("reference_name")) else {
            return Ok(false);
        };
        if !seen.insert(std::mem::replace(&mut name, next.clone())) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `document_follow.py:get_permission_query_conditions(user)`: System Manager without a condition; otherwise
/// `` `tabDocument Follow`.`user` = <user> ``.
fn document_follow_condition(system_manager: bool, user: &str) -> Option<PermCond> {
    (!system_manager)
        .then(|| PermCond::Expr(Condition::all().add(col("Document Follow", "user").eq(user))))
}

fn document_follow_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let sm = is_system_manager(ctx, &user).await?;
        Ok(document_follow_condition(sm, &user))
    })
}

/// `get_perms_for(roles, perm_doctype)` (`permissions.py` 591-598): rows with permlevel 0, docstatus 0, and a role in
/// `roles` (the callers only read the columns `parent` and `read`).
async fn perms_for(
    ctx: &mut Ctx,
    perm_doctype: &str,
    roles: &[String],
) -> FrappeResult<Vec<karat_db::Row>> {
    if roles.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = Query::select()
        .column(Asterisk)
        .from(sql::table(perm_doctype))
        .and_where(Expr::col("permlevel").eq(0))
        .and_where(Expr::col("docstatus").eq(0))
        .and_where(Expr::col("role").is_in(roles.iter().map(String::as_str)))
        .to_owned();
    let order = sql::default_order(ctx, perm_doctype).await?;
    sql::order_by(&mut stmt, order);
    Ok(karat_db::qb::select(&mut ctx.db, &stmt).await?)
}

/// `permissions.py:get_doctypes_with_read(user)` (503-504): `{p.parent for p in get_valid_perms(user=user) if
/// p.parent and p.read}`, where `get_valid_perms` (513-533) uses Custom DocPerm for DocTypes that have Custom
/// DocPerms and DocPerm for the rest. Python's set order is not visible (used in `IN (...)`).
pub async fn get_doctypes_with_read(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    let roles = roles::get_roles(ctx, user).await?;
    let perms = perms_for(ctx, "DocPerm", &roles).await?;
    let mut valid = perms_for(ctx, "Custom DocPerm", &roles).await?;
    let stmt = Query::select()
        .distinct()
        .column(Alias::new("parent"))
        .from(sql::table("Custom DocPerm"))
        .to_owned();
    let with_custom: BTreeSet<String> = karat_db::qb::select(&mut ctx.db, &stmt)
        .await?
        .iter()
        .filter_map(|r| r.get("parent").map(sql::py_str))
        .collect();
    for p in perms {
        let parent = p.get("parent").map(sql::py_str).unwrap_or_default();
        if !with_custom.contains(&parent) {
            valid.push(p);
        }
    }
    let mut out: BTreeSet<String> = BTreeSet::new();
    for p in &valid {
        let parent = match p.get("parent") {
            None | Some(Value::Null) => continue,
            Some(v) => sql::py_str(v),
        };
        if !parent.is_empty() && karat_core::meta::value_truthy(p.get("read")) {
            out.insert(parent);
        }
    }
    Ok(out.into_iter().collect())
}

/// `tag_link.py:get_permission_query_conditions(user)` (35-45): Administrator `""` (no condition); without a readable
/// DocType `" 1 = 0 "`; otherwise `` `tabTag Link`.`document_type` in (<readable DocTypes>) ``.
fn tag_link_condition(user: &str, readable: &[String]) -> Option<PermCond> {
    if user == ADMINISTRATOR {
        return None;
    }
    if readable.is_empty() {
        return Some(PermCond::Expr(
            Condition::all().add(Expr::val(1).eq(Expr::val(0))),
        ));
    }
    Some(PermCond::Expr(Condition::all().add(
        col("Tag Link", "document_type").is_in(readable.iter().map(String::as_str)),
    )))
}

fn tag_link_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let readable = get_doctypes_with_read(ctx, &user).await?;
        Ok(tag_link_condition(&user, &readable))
    })
}

/// `communication.py:get_permission_query_conditions_for_communication(user)` (512-534): role `Super Email User`
/// or System Manager without a condition; without a User Email `` `tabCommunication`.communication_medium!='Email' ``
/// (rows with a NULL `communication_medium` are filtered out too, the same as SQL `!=`); otherwise
/// `` `tabCommunication`.email_account in ("<account>", ...) `` (`str.format` writes the account None as `"None"`).
fn communication_condition(privileged: bool, accounts: &[String]) -> Option<PermCond> {
    if privileged {
        return None;
    }
    let cond = if accounts.is_empty() {
        col("Communication", "communication_medium").ne("Email")
    } else {
        col("Communication", "email_account").is_in(accounts.iter().map(String::as_str))
    };
    Some(PermCond::Expr(Condition::all().add(cond)))
}

fn communication_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let roles = roles::get_roles(ctx, &user).await?;
        if roles
            .iter()
            .any(|r| r == "Super Email User" || r == "System Manager")
        {
            return Ok(None);
        }
        // `frappe.get_all("User Email", filters={"parent": user}, fields=["email_account"], distinct=True)`.
        let stmt = Query::select()
            .distinct()
            .column(Alias::new("email_account"))
            .from(sql::table("User Email"))
            .and_where(Expr::col("parent").eq(user.as_str()))
            .to_owned();
        let accounts: Vec<String> = karat_db::qb::select(&mut ctx.db, &stmt)
            .await?
            .iter()
            .map(|r| match r.get("email_account") {
                None | Some(Value::Null) => "None".to_owned(),
                Some(v) => sql::py_str(v),
            })
            .collect();
        Ok(communication_condition(false, &accounts))
    })
}

/// `workflow_action.py:get_permission_query_conditions(user)` (59-81): Administrator `""` (no condition); otherwise
/// `` `tabWorkflow Action`.`name` in (SELECT `tabWorkflow Action`.`name` FROM `tabWorkflow Action` JOIN `tabWorkflow
/// Action Permitted Role` ON ...`name`=...`parent` WHERE ...`role` IN (<roles>)) and `tabWorkflow
/// Action`.`status`='Open' `` (the subquery as pypika `get_sql()` renders it).
fn workflow_action_condition(user: &str, roles: &[String]) -> Option<PermCond> {
    if user == ADMINISTRATOR {
        return None;
    }
    let wa = Alias::new(karat_db::table_name("Workflow Action"));
    let wapr = Alias::new(karat_db::table_name("Workflow Action Permitted Role"));
    let permitted = Query::select()
        .column((wa.clone(), Alias::new("name")))
        .from(wa.clone())
        .inner_join(
            wapr.clone(),
            Expr::col((wa, Alias::new("name"))).equals((wapr.clone(), Alias::new("parent"))),
        )
        .and_where(Expr::col((wapr, Alias::new("role"))).is_in(roles.iter().map(String::as_str)))
        .to_owned();
    Some(PermCond::Expr(
        Condition::all()
            .add(col("Workflow Action", "name").in_subquery(permitted))
            .add(col("Workflow Action", "status").eq("Open")),
    ))
}

fn workflow_action_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let roles = roles::get_roles(ctx, &user).await?;
        Ok(workflow_action_condition(&user, &roles))
    })
}

/// `workflow_action.py:has_permission(doc, user)`: Administrator, or `user` holds one of the `permitted_roles`. Applies
/// to every ptype, also write. The role rows are read from the DB when `doc` was loaded without children, like the lazy
/// property upstream.
fn workflow_action_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        if user == ADMINISTRATOR {
            return Ok(true);
        }
        let rows = match doc.children.get("permitted_roles") {
            Some(rows) => rows.clone(),
            None => {
                let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
                crate::check::load_children(ctx, doc, &meta).await?
            }
        };
        let roles = roles::get_roles(ctx, user).await?;
        Ok(rows
            .iter()
            .filter_map(|r| text(r, "role"))
            .any(|r| roles.contains(&r)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::MysqlQueryBuilder;

    fn render(cond: &PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("not an Expr");
        };
        Query::select()
            .column(Alias::new("name"))
            .from(Alias::new("t"))
            .cond_where(c.clone())
            .to_string(MysqlQueryBuilder)
    }

    #[test]
    fn communication_conditions() {
        assert!(communication_condition(true, &[]).is_none());
        assert_eq!(
            render(&communication_condition(false, &[]).unwrap()),
            "SELECT `name` FROM `t` WHERE `tabCommunication`.`communication_medium` <> 'Email'"
        );
        assert_eq!(
            render(&communication_condition(false, &["a".to_owned(), "None".to_owned()]).unwrap()),
            "SELECT `name` FROM `t` WHERE `tabCommunication`.`email_account` IN ('a', 'None')"
        );
    }

    #[test]
    fn workflow_action_conditions() {
        assert!(workflow_action_condition(ADMINISTRATOR, &[]).is_none());
        assert_eq!(
            render(
                &workflow_action_condition("u@x", &["All".to_owned(), "KT User".to_owned()])
                    .unwrap()
            ),
            "SELECT `name` FROM `t` WHERE `tabWorkflow Action`.`name` IN (SELECT `tabWorkflow Action`.`name` \
             FROM `tabWorkflow Action` INNER JOIN `tabWorkflow Action Permitted Role` ON `tabWorkflow Action`.`name` = \
             `tabWorkflow Action Permitted Role`.`parent` WHERE `tabWorkflow Action Permitted Role`.`role` IN ('All', \
             'KT User')) AND `tabWorkflow Action`.`status` = 'Open'"
        );
    }

    fn df(user: Option<&str>) -> Document {
        let mut d = Document::new("Document Follow");
        d.set("name", Value::from("df-1"));
        d.set("user", user.map_or(Value::Null, Value::from));
        d
    }

    #[test]
    fn document_follow_permission_per_user() {
        assert!(document_follow_allows(
            true,
            &df(Some("a@x.com")),
            "b@x.com"
        ));
        assert!(document_follow_allows(
            false,
            &df(Some("a@x.com")),
            "a@x.com"
        ));
        assert!(!document_follow_allows(
            false,
            &df(Some("a@x.com")),
            "b@x.com"
        ));
        assert!(!document_follow_allows(false, &df(None), "b@x.com"));
        assert!(document_follow_condition(true, "a@x.com").is_none());
        assert!(document_follow_condition(false, "a@x.com").is_some());
    }

    #[test]
    fn tag_link_conditions() {
        assert!(tag_link_condition(ADMINISTRATOR, &[]).is_none());
        assert!(matches!(
            tag_link_condition("a@x.com", &[]),
            Some(PermCond::Expr(_))
        ));
        assert!(matches!(
            tag_link_condition("a@x.com", &["KT Simple".to_owned()]),
            Some(PermCond::Expr(_))
        ));
    }

    #[test]
    fn hooks_registered() {
        assert!(has_permission_hook(DF_HAS_PERMISSION).is_some());
        assert!(has_permission_hook(WORKFLOW_ACTION_HAS_PERMISSION).is_some());
        assert!(has_permission_hook(TAG_LINK_QUERY).is_none());
        assert!(query_conditions_hook(TAG_LINK_QUERY).is_some());
        assert!(query_conditions_hook(DF_QUERY).is_some());
        assert!(query_conditions_hook(COMMUNICATION_QUERY).is_some());
        assert!(query_conditions_hook(WORKFLOW_ACTION_QUERY).is_some());
        assert!(has_permission_hook(COMMUNICATION_QUERY).is_none());
    }
}
