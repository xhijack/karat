//! DocShare (FR-PERM-4, docs/m2/perm.md 2.7): `share.py:get_shared`, `get_shared_doctypes`, `_get_users`.

use crate::{check, sql};
use karat_core::{Ctx, Document, FrappeResult, Value};
use sea_query::{Alias, Asterisk, Cond, Expr, ExprTrait, Query};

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
    let mut stmt = Query::select()
        .column("share_name")
        .from(Alias::new("tabDocShare"))
        .to_owned();
    // Kolom hak: pemanggil hanya mengirim hak DocShare (`check.rs`, daftar `share_rights`/custom rights).
    for r in rights {
        stmt.and_where(Expr::col(Alias::new(*r)).eq(1));
    }
    stmt.and_where(Expr::col("share_doctype").eq(doctype));
    if let Some(n) = share_name {
        stmt.and_where(Expr::col("share_name").eq(n));
    }
    if user == "Guest" {
        stmt.and_where(Expr::col("user").eq(user));
    } else {
        stmt.cond_where(
            Cond::any()
                .add(Expr::col("user").eq(user))
                .add(Expr::col("everyone").eq(1)),
        );
    }
    if let Some(n) = limit.filter(|n| *n > 0) {
        stmt.limit(n);
    }
    sql::pluck_stmt(ctx, &stmt).await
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
    let mut stmt = Query::select()
        .column(Asterisk)
        .from(Alias::new("tabDocShare"))
        .and_where(Expr::col("share_doctype").eq(doc.doctype.as_str()))
        .and_where(Expr::col("share_name").eq(name))
        .to_owned();
    sql::order_by(&mut stmt, order);
    Ok(karat_db::qb::select(&mut ctx.db, &stmt).await?)
}
