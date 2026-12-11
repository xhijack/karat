//! Query bantu lapisan permission: padanan sempit `frappe.get_all` (urutan default meta, `pluck`) dan
//! `frappe.db.get_value`/`exists`.
//!
//! D-6 (D5 SPEC): SQL dengan identifier dinamis (nama tabel `tab<DocType>`, kolom hak DocShare, `ORDER BY` dari
//! `sort_field` meta, jumlah `IN (...)`, `LIMIT`) dibangun `sea_query` dan dijalankan lewat [`karat_db::qb`]; teks SQL
//! statis dengan nilai bind ditulis langsung ([`pluck`]). Nilai selalu menjadi parameter bind. Dulu modul ini
//! merangkai identifier dinamis dengan `format!` (temuan review RULE2-7); `tests::tanpa_sql_dirangkai` menjaganya.

use crate::cache;
use karat_core::model::is_query_core_doctype;
use karat_core::{Ctx, FrappeResult, Value};
use sea_query::{Alias, Expr, ExprTrait, Order, Query, SelectStatement};

/// Satu kolom `ORDER BY` default.
pub(crate) type OrderSpec = Vec<(String, Order)>;

/// Klausa `ORDER BY` default `frappe.get_all` (`qb_query.DatabaseQuery`, `db_query_compat=True`):
/// `database/query.py:_apply_default_order_by` dari `sort_field`/`sort_order` meta (default `creation DESC`);
/// DocType `database/query.py:CORE_DOCTYPES` selalu `creation DESC`.
pub(crate) async fn default_order(ctx: &mut Ctx, doctype: &str) -> FrappeResult<OrderSpec> {
    let (field, order) = if is_query_core_doctype(doctype) {
        ("creation".to_owned(), "DESC".to_owned())
    } else {
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        let field = meta
            .get_str("sort_field")
            .filter(|s| !s.is_empty())
            .unwrap_or("creation")
            .to_owned();
        let order = meta
            .get_str("sort_order")
            .filter(|s| !s.is_empty())
            .unwrap_or("DESC")
            .to_owned();
        (field, order)
    };
    Ok(field
        .split(',')
        .filter_map(|spec| {
            let mut words = spec.split_whitespace();
            let f = words.next()?;
            let dir = words.next().unwrap_or(&order).to_lowercase();
            let dir = if dir == "desc" {
                Order::Desc
            } else {
                Order::Asc
            };
            Some((f.to_owned(), dir))
        })
        .collect())
}

/// Pasang `ORDER BY` default ke statement.
pub(crate) fn order_by(stmt: &mut SelectStatement, order: OrderSpec) {
    for (field, dir) in order {
        stmt.order_by(Alias::new(field), dir);
    }
}

/// Tabel `tab<doctype>` sebagai identifier sea-query (dikutip saat dibangun).
pub(crate) fn table(doctype: &str) -> Alias {
    Alias::new(karat_db::table_name(doctype))
}

/// Kolom pertama setiap baris sebagai teks (`pluck`); NULL dilewati. Teks SQL statis dengan nilai bind.
pub(crate) async fn pluck(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(first_column(rows))
}

/// [`pluck`] untuk statement sea-query.
pub(crate) async fn pluck_stmt(ctx: &mut Ctx, stmt: &SelectStatement) -> FrappeResult<Vec<String>> {
    let rows = karat_db::qb::select(&mut ctx.db, stmt).await?;
    Ok(first_column(rows))
}

fn first_column(rows: Vec<karat_db::Row>) -> Vec<String> {
    rows.into_iter()
        .filter_map(|r| r.into_iter().next())
        .filter_map(|(_, v)| match v {
            Value::Null => None,
            other => Some(py_str(&other)),
        })
        .collect()
}

/// `str(value)` Python untuk nilai kolom (None -> `"None"`).
pub(crate) fn py_str(v: &Value) -> String {
    match v {
        Value::Null => "None".to_owned(),
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => {
            let s = f.to_string();
            if f.is_finite() && !s.contains(['.', 'e', 'E']) {
                format!("{s}.0")
            } else {
                s
            }
        }
        Value::Date(d) => karat_core::value::py_str_date(d),
        Value::Datetime(dt) => karat_core::value::py_str_datetime(dt),
        Value::Time(td) => karat_core::value::format_timedelta(*td),
        Value::Json(serde_json::Value::String(s)) => s.clone(),
        Value::Json(serde_json::Value::Bool(b)) => if *b { "True" } else { "False" }.to_owned(),
        Value::Json(serde_json::Value::Null) => "None".to_owned(),
        Value::Json(j) => j.to_string(),
    }
}

/// Bacaan data sumber cache lintas request (role, User Permission; M3-D5): lewat koneksi lepas autocommit
/// (`karat_db::detached`, di luar transaksi request) kecuali request ini sudah [`cache::bypass`].
pub(crate) async fn config_rows(
    ctx: &mut Ctx,
    sql: &str,
    params: &[Value],
) -> FrappeResult<Vec<karat_db::Row>> {
    if cache::bypassed(ctx) {
        return Ok(karat_db::sql(&mut ctx.db, sql, params).await?);
    }
    Ok(karat_db::detached::sql(&ctx.site, &mut ctx.db, sql, params).await?)
}

/// [`config_rows`] untuk statement sea-query.
pub(crate) async fn config_select(
    ctx: &mut Ctx,
    stmt: &SelectStatement,
) -> FrappeResult<Vec<karat_db::Row>> {
    let (sql, params) = karat_db::qb::build(stmt)?;
    config_rows(ctx, &sql, &params).await
}

/// [`pluck`] lewat [`config_rows`].
pub(crate) async fn config_pluck(
    ctx: &mut Ctx,
    sql: &str,
    params: &[Value],
) -> FrappeResult<Vec<String>> {
    Ok(first_column(config_rows(ctx, sql, params).await?))
}

/// [`pluck_stmt`] lewat [`config_select`].
pub(crate) async fn config_pluck_stmt(
    ctx: &mut Ctx,
    stmt: &SelectStatement,
) -> FrappeResult<Vec<String>> {
    Ok(first_column(config_select(ctx, stmt).await?))
}

/// [`exists`] lewat [`config_select`].
pub(crate) async fn config_exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let stmt = Query::select()
        .column("name")
        .from(table(doctype))
        .and_where(Expr::col("name").eq(name))
        .limit(1)
        .to_owned();
    Ok(!config_select(ctx, &stmt).await?.is_empty())
}

/// `frappe.db.exists(doctype, name, cache=True)` untuk nama dokumen.
pub(crate) async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let stmt = Query::select()
        .column("name")
        .from(table(doctype))
        .and_where(Expr::col("name").eq(name))
        .limit(1)
        .to_owned();
    Ok(!karat_db::qb::select(&mut ctx.db, &stmt).await?.is_empty())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    /// RULE2-7 (D-6): tidak ada SQL yang identifier-nya dirangkai teks di crate ini (di luar modul uji). Literal SQL
    /// statis dengan nilai bind boleh; literal SQL ber-placeholder `format!`, `quote_ident`, dan `push_str` potongan
    /// SQL tidak.
    #[test]
    fn tanpa_sql_dirangkai() {
        const SQL: [&str; 6] = ["SELECT", " FROM ", "ORDER BY", " WHERE ", " LIMIT ", "`"];
        // Termasuk subdirektori (`hooks/` dipecah per submodul, M4-D1).
        let mut files = Vec::new();
        let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        assert!(files.iter().any(|p| p.ends_with("hooks/core.rs")));
        let mut found = Vec::new();
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            for (i, line) in text
                .lines()
                .enumerate()
                .take_while(|(_, l)| !l.starts_with("#[cfg(test)]"))
            {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                // Isi literal di baris ini; baris dengan satu `"` adalah awal/akhir literal multi-baris.
                let literal = match (code.find('"'), code.rfind('"')) {
                    (Some(a), Some(b)) if b > a => &code[a + 1..b],
                    (Some(_), Some(_)) => code,
                    _ => "",
                };
                let sqlish = SQL.iter().any(|k| literal.contains(k));
                if (sqlish && literal.contains('{'))
                    || code.contains("quote_ident(")
                    || (sqlish && code.contains("push_str("))
                {
                    found.push(format!("{}:{}: {}", path.display(), i + 1, code));
                }
            }
        }
        assert!(
            found.is_empty(),
            "SQL dirangkai teks (D-6):\n{}",
            found.join("\n")
        );
    }
}
