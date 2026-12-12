//! Port hook permission Comment (FR-PERM-6, M4-D11, tahap S13): `frappe/core/doctype/comment/comment.py`
//! `has_permission` (134-160) dan `get_permission_query_conditions` (163-178), terdaftar di
//! `frappe/hooks.py:has_permission`/`permission_query_conditions` untuk DocType `Comment`.
//!
//! - `has_permission`: hanya `ptype == "read"` yang diperiksa; Comment dapat dibaca sejauh dokumen yang dirujuknya
//!   dapat dibaca (`frappe.has_permission(reference_doctype, "read", doc=reference_name, user=user)`, tanpa log).
//!   Rantai Comment -> Comment diikuti paling banyak [`MAX_COMMENT_CHAIN_DEPTH`] langkah; rantai yang berputar atau
//!   rujukan Comment yang hilang ditolak. Dipakai juga `comment.py:get_document_comments` (probe per tipe Comment,
//!   `karat_desk::form::docinfo`).
//! - `get_permission_query_conditions`: Administrator tanpa kondisi; user lain hanya Comment tanpa rujukan atau yang
//!   `reference_doctype`-nya ada di `permissions.py:get_doctypes_with_read(user)` (bukan versi `request_cache`).

use super::{col, text};
use crate::{ADMINISTRATOR, HasPerm, has_permission, sql};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Condition, Expr, ExprTrait, Query};

const COMMENT_HAS_PERMISSION: &str = "frappe.core.doctype.comment.comment.has_permission";
const COMMENT_QUERY: &str = "frappe.core.doctype.comment.comment.get_permission_query_conditions";

/// `comment.py:MAX_COMMENT_CHAIN_DEPTH`.
pub const MAX_COMMENT_CHAIN_DEPTH: usize = 10;

/// Path manifest `has_permission` yang di-port submodul ini.
pub const PORTED_HAS_PERMISSION: [&str; 1] = [COMMENT_HAS_PERMISSION];

/// Path manifest `permission_query_conditions` yang di-port submodul ini.
pub const PORTED_QUERY: [&str; 1] = [COMMENT_QUERY];

/// Implementasi `has_permission` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    (path == COMMENT_HAS_PERMISSION).then_some(comment_has_permission as HasPermissionHook)
}

/// Implementasi `permission_query_conditions` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    (path == COMMENT_QUERY).then_some(comment_query as QueryConditionHook)
}

/// Nilai teks yang truthy Python (bukan None dan bukan `""`).
fn truthy_text(doc: &Document, field: &str) -> Option<String> {
    text(doc, field).filter(|s| !s.is_empty())
}

/// `frappe.db.get_value("Comment", name, ["reference_doctype", "reference_name"])`: `None` bila baris tidak ada,
/// selain itu pasangan nilai (None/`""` tetap apa adanya, diperiksa truthy oleh pemanggil).
async fn comment_reference(
    ctx: &mut Ctx,
    name: &str,
) -> FrappeResult<Option<(Option<String>, Option<String>)>> {
    let stmt = Query::select()
        .columns(["reference_doctype", "reference_name"])
        .from(sql::table("Comment"))
        .and_where(Expr::col("name").eq(name))
        .limit(1)
        .to_owned();
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    Ok(rows.into_iter().next().map(|r| {
        let get = |k: &str| match r.get(k) {
            None | Some(Value::Null) => None,
            Some(v) => Some(sql::py_str(v)),
        };
        (get("reference_doctype"), get("reference_name"))
    }))
}

/// `comment.py:has_permission(doc, ptype="read", user=None)`.
pub async fn comment_allows(
    ctx: &mut Ctx,
    doc: &Document,
    ptype: &str,
    user: &str,
) -> FrappeResult<bool> {
    if ptype != "read" {
        return Ok(true);
    }
    let mut reference_doctype = truthy_text(doc, "reference_doctype");
    let mut reference_name = truthy_text(doc, "reference_name");
    // `seen = {doc.name}`: probe `get_document_comments` bernama None (tidak pernah sama dengan nama rujukan).
    let mut seen: Vec<String> = text(doc, "name").into_iter().collect();
    for _ in 0..MAX_COMMENT_CHAIN_DEPTH {
        let (Some(rdt), Some(rdn)) = (reference_doctype.take(), reference_name.take()) else {
            return Ok(true);
        };
        if rdt != "Comment" {
            // `frappe.has_permission(..., throw=False)`: `print_logs=False`.
            let mut req = HasPerm::new(&rdt, "read").name(&rdn).quiet();
            if !user.is_empty() {
                req = req.user(user);
            }
            return has_permission(ctx, req).await;
        }
        if seen.contains(&rdn) {
            break;
        }
        let Some((next_dt, next_dn)) = comment_reference(ctx, &rdn).await? else {
            break;
        };
        seen.push(rdn);
        reference_doctype = next_dt.filter(|s| !s.is_empty());
        reference_name = next_dn.filter(|s| !s.is_empty());
    }
    Ok(false)
}

fn comment_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(comment_allows(ctx, doc, ptype, user))
}

/// `comment.py:get_permission_query_conditions(user)` untuk user bukan Administrator: Comment tanpa rujukan
/// (`` `tabComment`.`reference_doctype` IS NULL OR `tabComment`.`reference_doctype` = '' ``), ditambah
/// `` OR `tabComment`.`reference_doctype` IN (<readable>) `` bila `readable` tidak kosong.
pub fn comment_condition(readable: &[String]) -> PermCond {
    let unreferenced = Condition::any()
        .add(col("Comment", "reference_doctype").is_null())
        .add(col("Comment", "reference_doctype").eq(""));
    if readable.is_empty() {
        return PermCond::Expr(unreferenced);
    }
    PermCond::Expr(
        unreferenced
            .add(col("Comment", "reference_doctype").is_in(readable.iter().map(String::as_str))),
    )
}

fn comment_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        // `user = user or frappe.session.user`.
        let user = if user.is_empty() {
            ctx.user.clone()
        } else {
            user.to_owned()
        };
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let readable = super::desk::doctypes_with_read(ctx, &user).await?;
        Ok(Some(comment_condition(&readable)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{Asterisk, MysqlQueryBuilder};

    fn where_sql(cond: PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("bukan PermCond::Expr");
        };
        Query::select()
            .column(Asterisk)
            .from(sql::table("Comment"))
            .cond_where(c)
            .to_string(MysqlQueryBuilder)
    }

    /// Teks kondisi setara string upstream: tanpa DocType terbaca hanya cabang `unreferenced`.
    #[test]
    fn kondisi_tanpa_doctype_terbaca() {
        assert_eq!(
            where_sql(comment_condition(&[])),
            "SELECT * FROM `tabComment` WHERE `tabComment`.`reference_doctype` IS NULL OR \
             `tabComment`.`reference_doctype` = ''"
        );
    }

    #[test]
    fn kondisi_dengan_doctype_terbaca() {
        let readable = vec!["KT Simple".to_owned(), "KT Owned".to_owned()];
        assert_eq!(
            where_sql(comment_condition(&readable)),
            "SELECT * FROM `tabComment` WHERE `tabComment`.`reference_doctype` IS NULL OR \
             `tabComment`.`reference_doctype` = '' OR `tabComment`.`reference_doctype` IN ('KT Simple', 'KT Owned')"
        );
    }

    #[test]
    fn path_manifest() {
        assert!(has_permission_hook(COMMENT_HAS_PERMISSION).is_some());
        assert!(has_permission_hook(COMMENT_QUERY).is_none());
        assert!(query_conditions_hook(COMMENT_QUERY).is_some());
        assert!(query_conditions_hook(COMMENT_HAS_PERMISSION).is_none());
    }
}
