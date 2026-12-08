//! Hook permission (FR-PERM-6, M2-D16, docs/m2/perm.md 2.8): pemanggil `has_permission` dan
//! `permission_query_conditions` dari manifest hook, port Rust hook frappe M2, dan fail-closed D-4.
//!
//! Path manifest dicari berurutan: port frappe di modul ini, lalu registri app Rust
//! (`karat_sdk::perm_hooks`). Path tanpa implementasi menjawab D-4 (STUB S-PERM-01) supaya tidak pernah
//! diam-diam mengizinkan. Server Script tipe Permission Query yang aktif untuk DocType yang di-query juga D-4
//! (STUB S-PERM-02; Karat tidak menjalankan Server Script, DEV-4).
//!
//! Port frappe (string SQL upstream menjadi `sea_query::Condition` dengan nilai bind, D-6; kolom selalu
//! berkualifikasi tabel seperti string upstream):
//!
//! | DocType | `has_permission` | `permission_query_conditions` |
//! | --- | --- | --- |
//! | User | `core/doctype/user/user.py:has_permission` | `user.py:get_permission_query_conditions` |
//! | Notification Log | `desk/doctype/notification_log/notification_log.py:has_permission` | `get_permission_query_conditions` |
//! | Kanban Board | `desk/doctype/kanban_board/kanban_board.py:has_permission` | `get_permission_query_conditions` |
//! | ToDo | `desk/doctype/todo/todo.py:has_permission` | `get_permission_query_conditions` |
//! | Note | `desk/doctype/note/note.py:has_permission` | `get_permission_query_conditions` |

use crate::{ADMINISTRATOR, cache, roles, sql};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use sea_query::{Alias, Condition, Expr, ExprTrait, Query};
use std::collections::HashMap;
use std::sync::Arc;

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

/// Path manifest yang di-port di crate ini.
pub const PORTED_HAS_PERMISSION: [&str; 5] = [
    USER_HAS_PERMISSION,
    NL_HAS_PERMISSION,
    KANBAN_HAS_PERMISSION,
    TODO_HAS_PERMISSION,
    NOTE_HAS_PERMISSION,
];

/// Path manifest `permission_query_conditions` yang di-port di crate ini.
pub const PORTED_QUERY: [&str; 5] = [USER_QUERY, NL_QUERY, KANBAN_QUERY, TODO_QUERY, NOTE_QUERY];

/// `hooks.get(doctype, []) + hooks.get("*", [])` untuk hook dict `name` (`has_permission`,
/// `permission_query_conditions`) dari app terpasang site.
pub async fn hook_paths(ctx: &mut Ctx, name: &str, doctype: &str) -> FrappeResult<Vec<String>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let Some(dict) = hooks.dict(name) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for key in [doctype, "*"] {
        match dict.get(key) {
            Some(serde_json::Value::Array(items)) => {
                out.extend(items.iter().filter_map(|i| i.as_str().map(str::to_owned)));
            }
            Some(serde_json::Value::String(s)) => out.push(s.clone()),
            _ => {}
        }
    }
    Ok(out)
}

/// `frappe.call(method, doc=doc, ptype=ptype, user=user)` untuk hook `has_permission`.
pub async fn call_has_permission(
    ctx: &mut Ctx,
    path: &str,
    doc: &Document,
    ptype: &str,
    user: &str,
) -> FrappeResult<bool> {
    let hook: Option<karat_sdk::perm_hooks::HasPermissionHook> = match path {
        USER_HAS_PERMISSION => Some(user_has_permission),
        NL_HAS_PERMISSION => Some(notification_log_has_permission),
        KANBAN_HAS_PERMISSION => Some(kanban_board_has_permission),
        TODO_HAS_PERMISSION => Some(todo_has_permission),
        NOTE_HAS_PERMISSION => Some(note_has_permission),
        other => karat_sdk::perm_hooks::has_permission_hook(other),
    };
    match hook {
        Some(f) => f(ctx, doc, ptype, user).await,
        // STUB S-PERM-01: hook `has_permission` frappe yang belum di-port.
        None => Err(ctx.not_implemented(format!("hook has_permission {path}"))),
    }
}

/// `frappe.call(frappe.get_attr(method), user, doctype=doctype)` untuk hook `permission_query_conditions`.
pub async fn call_query_conditions(
    ctx: &mut Ctx,
    path: &str,
    user: &str,
    doctype: &str,
) -> FrappeResult<Option<PermCond>> {
    let hook: Option<karat_sdk::perm_hooks::QueryConditionHook> = match path {
        USER_QUERY => Some(user_query),
        NL_QUERY => Some(notification_log_query),
        KANBAN_QUERY => Some(kanban_board_query),
        TODO_QUERY => Some(todo_query),
        NOTE_QUERY => Some(note_query),
        other => karat_sdk::perm_hooks::query_conditions_hook(other),
    };
    match hook {
        Some(f) => f(ctx, user, doctype).await,
        // STUB S-PERM-01: hook `permission_query_conditions` frappe yang belum di-port.
        None => Err(ctx.not_implemented(format!("hook permission_query_conditions {path}"))),
    }
}

/// `get_server_script_map().get("permission_query", {})`: `reference_doctype -> Server Script` aktif (terakhir
/// menang, seperti assignment dict upstream).
async fn permission_query_scripts(ctx: &mut Ctx) -> FrappeResult<Arc<HashMap<String, String>>> {
    if let Some(m) = cache::read(ctx, |c| c.pq_scripts.clone()) {
        return Ok(m);
    }
    let order = sql::default_order(ctx, "Server Script").await?;
    let mut stmt = Query::select()
        .columns(["name", "reference_doctype"])
        .from(Alias::new("tabServer Script"))
        .and_where(Expr::col("disabled").eq(0))
        .and_where(Expr::col("script_type").eq("Permission Query"))
        .to_owned();
    sql::order_by(&mut stmt, order);
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    let mut map = HashMap::new();
    for r in rows {
        let (Some(name), Some(dt)) = (
            r.get("name").and_then(Value::as_str),
            r.get("reference_doctype").and_then(Value::as_str),
        ) else {
            continue;
        };
        map.insert(dt.to_owned(), name.to_owned());
    }
    let map = Arc::new(map);
    let value = map.clone();
    cache::write(ctx, |c| c.pq_scripts = Some(value));
    Ok(map)
}

/// `Engine.get_permission_query_conditions(doctype, table)`: kondisi hook (berurutan) lalu Server Script. `table`
/// ber-alias (join link): `table.name IN (SELECT name FROM tab<doctype> WHERE <semua kondisi>)`.
pub async fn permission_query_conditions(
    ctx: &mut Ctx,
    doctype: &str,
    table: &str,
    aliased: bool,
    user: &str,
) -> FrappeResult<Vec<PermCond>> {
    let mut conds = Vec::new();
    for path in hook_paths(ctx, "permission_query_conditions", doctype).await? {
        if let Some(c) = call_query_conditions(ctx, &path, user, doctype).await? {
            conds.push(c);
        }
    }
    if let Some(script) = permission_query_scripts(ctx).await?.get(doctype).cloned() {
        // STUB S-PERM-02: Server Script tipe Permission Query aktif (Karat tidak menjalankan Server Script, DEV-4).
        return Err(ctx.not_implemented(format!(
            "Server Script Permission Query {script} untuk {doctype}"
        )));
    }
    if !conds.is_empty() && aliased {
        let cond = if conds.len() == 1 {
            conds.remove(0)
        } else {
            PermCond::All(conds)
        };
        return Ok(vec![PermCond::NameInSelect {
            table: table.to_owned(),
            doctype: doctype.to_owned(),
            cond: Box::new(cond),
        }]);
    }
    Ok(conds)
}

/// Kolom `` `tab<doctype>`.`<field>` `` (string hook upstream selalu menulis nama tabel).
fn col(doctype: &str, field: &str) -> Expr {
    Expr::col((Alias::new(karat_db::table_name(doctype)), Alias::new(field)))
}

fn text(doc: &Document, field: &str) -> Option<String> {
    match doc.get(field) {
        None | Some(Value::Null) => None,
        Some(v) => Some(sql::py_str(v)),
    }
}

/// `user.py:has_permission(doc, user)`: selain Administrator tidak boleh membaca/mengubah user standar.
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

/// `user.py:get_permission_query_conditions(user)`: Administrator `""`; lain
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

/// `notification_log.py:has_permission(doc, ptype, user)`: Administrator atau `for_user == user`.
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

/// `notification_log.py:get_permission_query_conditions(for_user)`: Administrator `None`; lain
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

/// `kanban_board.py:has_permission(doc, ptype, user)`: papan publik (`private == 0`; NULL bukan publik),
/// Administrator, atau pemilik.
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

/// `kanban_board.py:get_permission_query_conditions(user)`: Administrator `""`; lain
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

/// `frappe.permissions.get_doctype_roles("ToDo", access_type)` dikurangi role otomatis, beririsan dengan role user?
async fn has_todo_role(ctx: &mut Ctx, user: &str, access_type: &str) -> FrappeResult<bool> {
    let meta = karat_meta::get_meta(ctx, "ToDo").await?;
    let todo_roles: Vec<String> = roles::get_doctype_roles(&meta, access_type)
        .into_iter()
        .filter(|r| !roles::AUTOMATIC_ROLES.contains(&r.as_str()))
        .collect();
    let mine = roles::get_roles(ctx, user).await?;
    Ok(mine.iter().any(|r| todo_roles.contains(r)))
}

/// Cabang tanpa role ToDo `todo.py:has_permission`: user adalah `allocated_to`, `assigned_by`, atau `owner`.
pub fn todo_involves(doc: &Document, user: &str) -> bool {
    ["allocated_to", "assigned_by", "owner"]
        .iter()
        .any(|f| text(doc, f).as_deref() == Some(user))
}

/// `todo.py:has_permission(doc, ptype, user)`: role ToDo (bukan otomatis) dengan hak `ptype`, atau [`todo_involves`].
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

/// Kondisi `todo.py:get_permission_query_conditions` untuk user tanpa role ToDo:
/// `` (`tabToDo`.allocated_to = u or `tabToDo`.assigned_by = u or `tabToDo`.owner = u) ``.
pub fn todo_condition(user: &str) -> PermCond {
    PermCond::Expr(
        Condition::any()
            .add(col("ToDo", "allocated_to").eq(user))
            .add(col("ToDo", "assigned_by").eq(user))
            .add(col("ToDo", "owner").eq(user)),
    )
}

/// `todo.py:get_permission_query_conditions(user)`: user dengan role ToDo (read, bukan otomatis) `None`; lain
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
/// juga untuk Administrator.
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
    use sea_query::{MysqlQueryBuilder, Query};

    fn render(cond: &PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("bukan Expr");
        };
        Query::select()
            .column(Alias::new("name"))
            .from(Alias::new("t"))
            .cond_where(c.clone())
            .to_string(MysqlQueryBuilder)
    }

    #[test]
    fn port_terdaftar_untuk_path_manifest() {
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

    /// Teks kondisi oracle (perm.md 4): ekuivalen dengan string hook upstream, nilai di-bind.
    #[test]
    fn kondisi_hook() {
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
    fn keputusan_hook_dokumen() {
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
