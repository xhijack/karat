//! Port of the frappe permission hooks of M2/M3 (FR-PERM-6, M2-D16, docs/m2/perm.md 2.8): User, Notification Log,
//! Kanban Board, ToDo, Note. Split off from `hooks.rs` without a change in behaviour (M4 S1 plan); the registry and the
//! D-4 fallback are in [`super`].
//!
//! | DocType | `has_permission` | `permission_query_conditions` |
//! | --- | --- | --- |
//! | User | `core/doctype/user/user.py:has_permission` | `user.py:get_permission_query_conditions` |
//! | Notification Log | `desk/doctype/notification_log/notification_log.py:has_permission` | `get_permission_query_conditions` |
//! | Kanban Board | `desk/doctype/kanban_board/kanban_board.py:has_permission` | `get_permission_query_conditions` |
//! | ToDo | `desk/doctype/todo/todo.py:has_permission` | `get_permission_query_conditions` |
//! | Note | `desk/doctype/note/note.py:has_permission` | `get_permission_query_conditions` |

use super::{col, text};
use crate::{ADMINISTRATOR, roles};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Condition, ExprTrait};

/// `core/doctype/user/user.py:STANDARD_USERS`.
pub const STANDARD_USERS: [&str; 2] = ["Guest", "Administrator"];

const USER_HAS_PERMISSION: &str = "frappe.core.doctype.user.user.has_permission";
const USER_QUERY: &str = "frappe.core.doctype.user.user.get_permission_query_conditions";
const NL_HAS_PERMISSION: &str =
    "frappe.desk.doctype.notification_log.notification_log.has_permission";
const NL_QUERY: &str =
    "frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions";
const KANBAN_HAS_PERMISSION: &str = "frappe.desk.doctype.kanban_board.kanban_board.has_permission";
const KANBAN_QUERY: &str =
    "frappe.desk.doctype.kanban_board.kanban_board.get_permission_query_conditions";
const TODO_HAS_PERMISSION: &str = "frappe.desk.doctype.todo.todo.has_permission";
const TODO_QUERY: &str = "frappe.desk.doctype.todo.todo.get_permission_query_conditions";
const NOTE_HAS_PERMISSION: &str = "frappe.desk.doctype.note.note.has_permission";
const NOTE_QUERY: &str = "frappe.desk.doctype.note.note.get_permission_query_conditions";

/// Manifest paths of `has_permission` ported by this submodule.
pub const PORTED_HAS_PERMISSION: [&str; 5] = [
    USER_HAS_PERMISSION,
    NL_HAS_PERMISSION,
    KANBAN_HAS_PERMISSION,
    TODO_HAS_PERMISSION,
    NOTE_HAS_PERMISSION,
];

/// Manifest paths of `permission_query_conditions` ported by this submodule.
pub const PORTED_QUERY: [&str; 5] = [USER_QUERY, NL_QUERY, KANBAN_QUERY, TODO_QUERY, NOTE_QUERY];

/// This submodule's `has_permission` implementation for the manifest `path` (None = not owned by this submodule).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    Some(match path {
        USER_HAS_PERMISSION => user_has_permission,
        NL_HAS_PERMISSION => notification_log_has_permission,
        KANBAN_HAS_PERMISSION => kanban_board_has_permission,
        TODO_HAS_PERMISSION => todo_has_permission,
        NOTE_HAS_PERMISSION => note_has_permission,
        _ => return None,
    })
}

/// This submodule's `permission_query_conditions` implementation for the manifest `path` (None = not owned by this
/// submodule).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    Some(match path {
        USER_QUERY => user_query,
        NL_QUERY => notification_log_query,
        KANBAN_QUERY => kanban_board_query,
        TODO_QUERY => todo_query,
        NOTE_QUERY => note_query,
        _ => return None,
    })
}

/// `user.py:has_permission(doc, user)`: anyone but Administrator may not read/change the standard users.
pub fn user_allows(doc: &Document, user: &str) -> bool {
    let name = doc.name().unwrap_or_default();
    !(user != ADMINISTRATOR && STANDARD_USERS.contains(&name))
}

fn user_has_permission<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move { Ok(user_allows(doc, user)) })
}

/// `user.py:get_permission_query_conditions(user)`: Administrator `""`; others
/// `` (`tabUser`.name not in ('Guest', 'Administrator')) ``.
pub fn user_condition(user: &str) -> Option<PermCond> {
    if user == ADMINISTRATOR {
        return None;
    }
    Some(PermCond::Expr(
        Condition::all().add(col("User", "name").is_not_in(STANDARD_USERS)),
    ))
}

fn user_query<'a>(
    _ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move { Ok(user_condition(user)) })
}

/// `notification_log.py:has_permission(doc, ptype, user)`: Administrator or `for_user == user`.
pub fn notification_log_allows(doc: &Document, user: &str) -> bool {
    user == ADMINISTRATOR || text(doc, "for_user").as_deref() == Some(user)
}

fn notification_log_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = if user.is_empty() {
            ctx.user.as_str()
        } else {
            user
        };
        Ok(notification_log_allows(doc, user))
    })
}

/// `notification_log.py:get_permission_query_conditions(for_user)`: Administrator `None`; others
/// `` (`tabNotification Log`.for_user = <user>) ``.
pub fn notification_log_condition(user: &str) -> Option<PermCond> {
    if user == ADMINISTRATOR {
        return None;
    }
    Some(PermCond::Expr(
        Condition::all().add(col("Notification Log", "for_user").eq(user)),
    ))
}

fn notification_log_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = if user.is_empty() {
            ctx.user.as_str()
        } else {
            user
        };
        Ok(notification_log_condition(user))
    })
}

/// `kanban_board.py:has_permission(doc, ptype, user)`: a public board (`private == 0`; NULL is not public),
/// Administrator, or the owner.
pub fn kanban_board_allows(doc: &Document, user: &str) -> bool {
    let public = matches!(doc.get("private"), Some(Value::Int(0)))
        || matches!(doc.get("private"), Some(Value::Float(f)) if *f == 0.0);
    public || user == ADMINISTRATOR || text(doc, "owner").as_deref() == Some(user)
}

fn kanban_board_has_permission<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move { Ok(kanban_board_allows(doc, user)) })
}

/// `kanban_board.py:get_permission_query_conditions(user)`: Administrator `""`; others
/// `` (`tabKanban Board`.private=0 or `tabKanban Board`.owner=<user>) ``.
pub fn kanban_board_condition(user: &str) -> Option<PermCond> {
    if user == ADMINISTRATOR {
        return None;
    }
    Some(PermCond::Expr(
        Condition::any()
            .add(col("Kanban Board", "private").eq(0))
            .add(col("Kanban Board", "owner").eq(user)),
    ))
}

fn kanban_board_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = if user.is_empty() {
            ctx.user.as_str()
        } else {
            user
        };
        Ok(kanban_board_condition(user))
    })
}

/// Does `frappe.permissions.get_doctype_roles("ToDo", access_type)` minus the automatic roles intersect with the user's
/// roles?
async fn has_todo_role(ctx: &mut Ctx, user: &str, access_type: &str) -> FrappeResult<bool> {
    let meta = karat_meta::get_meta(ctx, "ToDo").await?;
    let todo_roles: Vec<String> = roles::get_doctype_roles(&meta, access_type)
        .into_iter()
        .filter(|r| !roles::AUTOMATIC_ROLES.contains(&r.as_str()))
        .collect();
    let mine = roles::get_roles(ctx, user).await?;
    Ok(mine.iter().any(|r| todo_roles.contains(r)))
}

/// Branch of `todo.py:has_permission` without a ToDo role: the user is `allocated_to`, `assigned_by`, or `owner`.
pub fn todo_involves(doc: &Document, user: &str) -> bool {
    ["allocated_to", "assigned_by", "owner"]
        .iter()
        .any(|f| text(doc, f).as_deref() == Some(user))
}

/// `todo.py:has_permission(doc, ptype, user)`: a ToDo role (not automatic) with the right `ptype`, or
/// [`todo_involves`].
fn todo_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = if user.is_empty() {
            ctx.user.clone()
        } else {
            user.to_owned()
        };
        if has_todo_role(ctx, &user, ptype).await? {
            return Ok(true);
        }
        Ok(todo_involves(doc, &user))
    })
}

/// Condition of `todo.py:get_permission_query_conditions` for a user without a ToDo role:
/// `` (`tabToDo`.allocated_to = u or `tabToDo`.assigned_by = u or `tabToDo`.owner = u) ``.
pub fn todo_condition(user: &str) -> PermCond {
    PermCond::Expr(
        Condition::any()
            .add(col("ToDo", "allocated_to").eq(user))
            .add(col("ToDo", "assigned_by").eq(user))
            .add(col("ToDo", "owner").eq(user)),
    )
}

/// `todo.py:get_permission_query_conditions(user)`: a user with a ToDo role (read, not automatic) `None`; others
/// [`todo_condition`].
fn todo_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = if user.is_empty() {
            ctx.user.clone()
        } else {
            user.to_owned()
        };
        if has_todo_role(ctx, &user, "read").await? {
            return Ok(None);
        }
        Ok(Some(todo_condition(&user)))
    })
}

/// `note.py:has_permission(doc, user)`: `bool(doc.public or doc.owner == user)`.
pub fn note_allows(doc: &Document, user: &str) -> bool {
    karat_core::meta::value_truthy(doc.get("public")) || text(doc, "owner").as_deref() == Some(user)
}

fn note_has_permission<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move { Ok(note_allows(doc, user)) })
}

/// `note.py:get_permission_query_conditions(user)`: `` (`tabNote`.owner = <user> or `tabNote`.public = 1) ``,
/// also for Administrator.
pub fn note_condition(user: &str) -> PermCond {
    PermCond::Expr(
        Condition::any()
            .add(col("Note", "owner").eq(user))
            .add(col("Note", "public").eq(1)),
    )
}

fn note_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = if user.is_empty() {
            ctx.user.as_str()
        } else {
            user
        };
        Ok(Some(note_condition(user)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{Alias, MysqlQueryBuilder, Query};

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
    fn ports_registered_for_manifest_paths() {
        let hooks = karat_sdk::hooks::get_hooks(&karat_sdk::hooks::KNOWN_APPS).unwrap();
        let hp = hooks.dict("has_permission").unwrap();
        let q = hooks.dict("permission_query_conditions").unwrap();
        for (dt, path) in [
            ("User", USER_HAS_PERMISSION),
            ("Notification Log", NL_HAS_PERMISSION),
            ("Kanban Board", KANBAN_HAS_PERMISSION),
            ("ToDo", TODO_HAS_PERMISSION),
            ("Note", NOTE_HAS_PERMISSION),
        ] {
            assert_eq!(hp[dt][0].as_str(), Some(path), "{dt}");
        }
        for (dt, path) in [
            ("User", USER_QUERY),
            ("Notification Log", NL_QUERY),
            ("Kanban Board", KANBAN_QUERY),
            ("ToDo", TODO_QUERY),
            ("Note", NOTE_QUERY),
        ] {
            assert_eq!(q[dt][0].as_str(), Some(path), "{dt}");
        }
    }

    /// Oracle condition text (perm.md 4): equivalent to the upstream hook strings, values are bound.
    #[test]
    fn hook_conditions() {
        assert!(user_condition(ADMINISTRATOR).is_none());
        assert_eq!(
            render(&user_condition("u@x").unwrap()),
            "SELECT `name` FROM `t` WHERE `tabUser`.`name` NOT IN ('Guest', 'Administrator')"
        );
        assert_eq!(
            render(&kanban_board_condition("u@x").unwrap()),
            "SELECT `name` FROM `t` WHERE `tabKanban Board`.`private` = 0 OR `tabKanban Board`.`owner` = 'u@x'"
        );
        assert!(kanban_board_condition(ADMINISTRATOR).is_none());
        assert_eq!(
            render(&note_condition(ADMINISTRATOR)),
            "SELECT `name` FROM `t` WHERE `tabNote`.`owner` = 'Administrator' OR `tabNote`.`public` = 1"
        );
        assert!(notification_log_condition(ADMINISTRATOR).is_none());
        assert_eq!(
            render(&notification_log_condition("u@x").unwrap()),
            "SELECT `name` FROM `t` WHERE `tabNotification Log`.`for_user` = 'u@x'"
        );
        assert_eq!(
            render(&todo_condition("u@x")),
            "SELECT `name` FROM `t` WHERE `tabToDo`.`allocated_to` = 'u@x' OR `tabToDo`.`assigned_by` = 'u@x' OR `tabToDo`.`owner` = 'u@x'"
        );
    }

    #[test]
    fn document_hook_decisions() {
        let mut doc = Document::new("User");
        doc.set("name", "Administrator");
        assert!(!user_allows(&doc, "u@x"));
        assert!(user_allows(&doc, ADMINISTRATOR));
        doc.set("name", "u@x");
        assert!(user_allows(&doc, "v@x"));

        let mut kb = Document::new("Kanban Board");
        kb.set("private", 1i64);
        kb.set("owner", "a@x");
        assert!(!kanban_board_allows(&kb, "b@x"));
        assert!(kanban_board_allows(&kb, "a@x"));
        assert!(kanban_board_allows(&kb, ADMINISTRATOR));
        kb.fields.insert("private".into(), Value::Null);
        // `None == 0` False.
        assert!(!kanban_board_allows(&kb, "b@x"));
        kb.set("private", 0i64);
        assert!(kanban_board_allows(&kb, "b@x"));

        let mut note = Document::new("Note");
        note.set("owner", "a@x");
        note.set("public", 0i64);
        assert!(!note_allows(&note, "b@x"));
        assert!(note_allows(&note, "a@x"));
        note.set("public", 1i64);
        assert!(note_allows(&note, "b@x"));

        let mut nl = Document::new("Notification Log");
        nl.set("for_user", "a@x");
        assert!(notification_log_allows(&nl, "a@x"));
        assert!(!notification_log_allows(&nl, "b@x"));
        assert!(notification_log_allows(&nl, ADMINISTRATOR));

        let mut todo = Document::new("ToDo");
        todo.set("owner", "o@x");
        todo.set("allocated_to", "a@x");
        assert!(todo_involves(&todo, "a@x"));
        assert!(todo_involves(&todo, "o@x"));
        assert!(!todo_involves(&todo, "z@x"));
    }
}
