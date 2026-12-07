//! DocShare (FR-PERM-4, docs/m2/perm.md 2.7): `share.py:get_shared`, `get_shared_doctypes`, `_get_users`.

use crate::{check, sql};
use karat_core::{Ctx, Document, FrappeResult, Value};

/// `share.py:get_shared(doctype, user, rights, filters=[["share_name", "=", name]], limit)`: nama dokumen yang
/// di-share ke `user` (atau ke semua orang, kecuali untuk Guest) dengan semua hak `rights` (default `read`). Tanpa
/// ORDER BY (`order_by=None`).
pub async fn get_shared(
    ctx: &mut Ctx,
    doctype: &str,
    user: &str,
    rights: &[&str],
    share_name: Option<&str>,
    limit: Option<u64>,
) -> FrappeResult<Vec<String>> {
    let rights: &[&str] = if rights.is_empty() { &["read"] } else { rights };
    let mut sql = String::from("SELECT `share_name` FROM `tabDocShare` WHERE ");
    let mut params: Vec<Value> = Vec::new();
    for r in rights {
        sql.push_str(&format!("{} = 1 AND ", karat_db::quote_ident(r)));
    }
    sql.push_str("`share_doctype` = ?");
    params.push(Value::from(doctype));
    if let Some(n) = share_name {
        sql.push_str(" AND `share_name` = ?");
        params.push(Value::from(n));
    }
    if user == "Guest" {
        sql.push_str(" AND (`user` = ?)");
    } else {
        sql.push_str(" AND (`user` = ? OR `everyone` = 1)");
    }
    params.push(Value::from(user));
    if let Some(n) = limit.filter(|n| *n > 0) {
        sql.push_str(&format!(" LIMIT {n}"));
    }
    sql::pluck(ctx, &sql, &params).await
}

/// `share.py:get_shared_doctypes(user)`: `DISTINCT share_doctype` yang di-share ke user atau ke semua orang.
pub async fn get_shared_doctypes(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    sql::pluck(
        ctx,
        "SELECT DISTINCT `share_doctype` FROM `tabDocShare` WHERE `user` = ? OR `everyone` = 1",
        &[Value::from(user)],
    )
    .await
}

/// `share.py:_get_users(doc)` (`docinfo.shared`): bila session user boleh membaca dokumen
/// (`has_permission(doctype, "read", doc, print_logs=False)`), semua baris DocShare dokumen itu (`fields=["*"]`,
/// urutan default DocShare); selain itu `[]`.
pub async fn get_users(ctx: &mut Ctx, doc: &Document) -> FrappeResult<Vec<karat_db::Row>> {
    let allowed = check::has_permission(
        ctx,
        check::HasPerm {
            print_logs: false,
            ..check::HasPerm::new(&doc.doctype, "read").doc(doc)
        },
    )
    .await?;
    if !allowed {
        return Ok(Vec::new());
    }
    let name = doc.get("name").map(sql::py_str).unwrap_or_default();
    let order = sql::default_order(ctx, "DocShare").await?;
    Ok(karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT * FROM `tabDocShare` WHERE `share_doctype` = ? AND `share_name` = ? ORDER BY {order}"
        ),
        &[Value::from(doc.doctype.as_str()), Value::from(name)],
    )
    .await?)
}
