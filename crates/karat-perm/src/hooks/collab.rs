//! Port hook permission frappe M5 S14 (S-PERM-01, FR-DESK-7, `docs/m5/plan.md` bagian 3.2 S14): Tag Link dan
//! Document Follow.
//!
//! | DocType | `has_permission` | `permission_query_conditions` |
//! | --- | --- | --- |
//! | Tag Link | (tidak ada) | `desk/doctype/tag_link/tag_link.py:get_permission_query_conditions` |
//! | Document Follow | `email/doctype/document_follow/document_follow.py:has_permission` | `get_permission_query_conditions` |

use super::{col, text};
use crate::{ADMINISTRATOR, roles, sql};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Asterisk, Condition, Expr, ExprTrait, Query};
use std::collections::BTreeSet;

const TAG_LINK_QUERY: &str =
    "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions";
const DF_HAS_PERMISSION: &str =
    "frappe.email.doctype.document_follow.document_follow.has_permission";
const DF_QUERY: &str =
    "frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions";

/// Path manifest `has_permission` yang di-port submodul ini.
pub const PORTED_HAS_PERMISSION: [&str; 1] = [DF_HAS_PERMISSION];

/// Path manifest `permission_query_conditions` yang di-port submodul ini.
pub const PORTED_QUERY: [&str; 2] = [TAG_LINK_QUERY, DF_QUERY];

/// Implementasi `has_permission` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    Some(match path {
        DF_HAS_PERMISSION => document_follow_has_permission,
        _ => return None,
    })
}

/// Implementasi `permission_query_conditions` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    Some(match path {
        TAG_LINK_QUERY => tag_link_query,
        DF_QUERY => document_follow_query,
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

/// `document_follow.py:has_permission(doc, ptype, user)`: System Manager semua; selain itu `doc.user == user`.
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

/// `document_follow.py:get_permission_query_conditions(user)`: System Manager tanpa kondisi; selain itu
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

/// `get_perms_for(roles, perm_doctype)` (`permissions.py` 591-598): baris permlevel 0, docstatus 0, role dalam
/// `roles` (kolom `parent` dan `read` saja yang dibaca pemanggil).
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
/// p.parent and p.read}`, dengan `get_valid_perms` (513-533) memakai Custom DocPerm untuk DocType yang punya Custom
/// DocPerm dan DocPerm untuk selebihnya. Urutan set Python tidak terlihat (dipakai di `IN (...)`).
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

/// `tag_link.py:get_permission_query_conditions(user)` (35-45): Administrator `""` (tanpa kondisi); tanpa DocType
/// terbaca `" 1 = 0 "`; selain itu `` `tabTag Link`.`document_type` in (<DocType terbaca>) ``.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn df(user: Option<&str>) -> Document {
        let mut d = Document::new("Document Follow");
        d.set("name", Value::from("df-1"));
        d.set("user", user.map_or(Value::Null, Value::from));
        d
    }

    #[test]
    fn document_follow_izin_per_user() {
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
    fn tag_link_kondisi() {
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
    fn hook_terdaftar() {
        assert!(has_permission_hook(DF_HAS_PERMISSION).is_some());
        assert!(has_permission_hook(TAG_LINK_QUERY).is_none());
        assert!(query_conditions_hook(TAG_LINK_QUERY).is_some());
        assert!(query_conditions_hook(DF_QUERY).is_some());
    }
}
