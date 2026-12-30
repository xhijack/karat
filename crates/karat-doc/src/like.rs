//! Document likes (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.6, T-4; `frappe/desk/like.py:_toggle_like`,
//! `remove_like`, `add_comment`), used by the methods in `karat-desk/src/timeline/like.rs`.
//!
//! Upstream bug that is replicated (T-4): only `add == "Yes"` (the exact string) adds a like; any other value (`True`,
//! `1`, `"true"`) means unlike, and `_liked_by` is **always** rewritten (an unlike on a document that has no like
//! writes `"[]"` [O C2L1]). A missing `_liked_by` column triggers the DDL `add_column`: D-4 (STUB S-DOC-12), and so
//! does a `_liked_by` value that is not a JSON list (upstream `JSONDecodeError`/`AttributeError` 500).

use crate::pyval;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_perm::check::HasPerm;
use karat_perm::errors::has_permission_or_throw;
use serde_json::Value as Json;

/// The `add` argument (`str | bool`).
#[derive(Debug, Clone, PartialEq)]
pub enum LikeAdd {
    Str(String),
    Bool(bool),
}

impl LikeAdd {
    /// `add == "Yes"`.
    pub fn is_yes(&self) -> bool {
        matches!(self, LikeAdd::Str(s) if s == "Yes")
    }
}

/// MariaDB 1054 (`frappe.db.is_missing_column`).
fn is_missing_column(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| m.number() == 1054),
        _ => false,
    }
}

fn missing_column(doctype: &str) -> FrappeError {
    // STUB S-DOC-12: `_toggle_like` for a DocType without a `_liked_by` column (DDL `add_column(doctype, "_liked_by",
    // "Text")`, then retry), or a `_liked_by` that holds text that is not a JSON list.
    FrappeError::not_implemented(format!(
        "toggle_like {doctype} (_liked_by does not exist or is not a list)"
    ))
}

/// `_toggle_like(doctype, name, add, user=None)` with the session user.
pub async fn toggle_like(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    add: &LikeAdd,
) -> FrappeResult<()> {
    has_permission_or_throw(ctx, HasPerm::new(doctype, "read").name(name)).await?;
    let user = ctx.user.clone();
    // `frappe.db.get_value(doctype, name, "_liked_by")` (`database.py:get_values`): a name equal to the DocType ->
    // `get_values_from_single` (without meta); otherwise a table query, so a DocType without a table fails with 1146
    // `ProgrammingError` (500) before the `frappe.get_meta` below.
    let raw = if name == doctype {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `value` AS v FROM `tabSingles` WHERE `doctype` = ? AND `field` = '_liked_by'",
            &[Value::from(doctype)],
        )
        .await?
    } else {
        let sql = format!(
            "SELECT `_liked_by` AS v FROM {} WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        match karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await {
            Ok(rows) => rows,
            Err(e) if is_missing_column(&e) => return Err(missing_column(doctype)),
            Err(e) => return Err(e.into()),
        }
    };
    let raw = raw
        .first()
        .and_then(|r| r.get("v"))
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr);
    let mut liked_by: Vec<Json> = match raw {
        None => Vec::new(),
        Some(text) => match serde_json::from_str::<Json>(&text) {
            Ok(Json::Array(items)) => items,
            _ => return Err(missing_column(doctype)),
        },
    };
    let me = Json::String(user.clone());
    if add.is_yes() {
        if !liked_by.contains(&me) {
            liked_by.push(me);
            add_comment(ctx, doctype, name).await?;
            if user_flag(ctx, &user, "follow_liked_documents").await? {
                crate::collab::follow::follow_document(ctx, doctype, name, &user).await?;
            }
        }
    } else if let Some(pos) = liked_by.iter().position(|u| u == &me) {
        liked_by.remove(pos);
        remove_like(ctx, doctype, name).await?;
    }
    let value = karat_core::json::py_json_dumps(&Json::Array(liked_by));
    // `frappe.get_meta(doctype).issingle` is only read when writing.
    let single = karat_meta::get_meta(ctx, doctype).await?.issingle();
    if single {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabSingles` WHERE `field` = '_liked_by' AND `doctype` = ?",
            &[Value::from(doctype)],
        )
        .await?;
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSingles` (`doctype`, `field`, `value`) VALUES (?, '_liked_by', ?)",
            &[Value::from(doctype), Value::from(value.as_str())],
        )
        .await?;
        karat_db::singles::invalidate(&ctx.site, doctype);
        crate::single::invalidate_after_tx(ctx, doctype);
    } else {
        let sql = format!(
            "UPDATE {} SET `_liked_by` = ? WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        karat_db::execute(
            &mut ctx.db,
            &sql,
            &[Value::from(value.as_str()), Value::from(name)],
        )
        .await?;
    }
    Ok(())
}

/// `frappe.get_cached_value("User", user, field)` truthy.
async fn user_flag(ctx: &mut Ctx, user: &str, field: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT {} AS v FROM `tabUser` WHERE `name` = ?",
        karat_db::quote_ident(field)
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(user)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("v"))
        .is_some_and(pyval::truthy))
}

/// `add_comment(doctype, name)`: `frappe.get_lazy_doc(doctype, name).add_comment("Like", _("Liked"))`.
async fn add_comment(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<()> {
    let Some(loaded) = crate::load::get_doc(ctx, doctype, name, false).await? else {
        return Err(crate::load::not_found(ctx, doctype, name));
    };
    let doc_name = loaded.doc.get("name").cloned().unwrap_or(Value::Null);
    crate::comment::add_comment(
        ctx,
        &loaded.doc.doctype,
        &doc_name,
        "Like",
        Some("Liked"),
        None,
        None,
    )
    .await?;
    Ok(())
}

/// `remove_like(doctype, name)`: delete the session user's `Like` Comment on this document (`frappe.get_all` without
/// permissions, ordered by `creation desc`), `delete_doc(ignore_permissions=True, force=True)`.
async fn remove_like(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabComment` WHERE `comment_type` = 'Like' AND `reference_doctype` = ? \
         AND `reference_name` = ? AND `owner` = ? ORDER BY `creation` DESC",
        &[
            Value::from(doctype),
            Value::from(name),
            Value::from(ctx.user.as_str()),
        ],
    )
    .await?;
    let names: Vec<Json> = rows
        .iter()
        .filter_map(|r| r.get("name"))
        .map(|v| v.to_json())
        .collect();
    let opts = crate::delete::DeleteOpts {
        force: true,
        ignore_permissions: true,
        ..Default::default()
    };
    crate::delete::delete_doc(ctx, "Comment", &Value::Json(Json::Array(names)), &opts).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_yes() {
        assert!(LikeAdd::Str("Yes".into()).is_yes());
        for v in [
            LikeAdd::Str("yes".into()),
            LikeAdd::Str("true".into()),
            LikeAdd::Str("1".into()),
            LikeAdd::Bool(true),
        ] {
            assert!(!v.is_yes(), "{v:?}");
        }
    }
}
