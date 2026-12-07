//! Query bantu dengan teks SQL statis dan nilai bind (D-6): padanan sempit `frappe.get_all` (urutan default meta,
//! `pluck`) dan `frappe.db.get_value`/`exists` yang dipakai lapisan permission.

use karat_core::model::is_query_core_doctype;
use karat_core::{Ctx, FrappeResult, Value};

/// Klausa `ORDER BY` default `frappe.get_all` (`qb_query.DatabaseQuery`, `db_query_compat=True`):
/// `database/query.py:_apply_default_order_by` dari `sort_field`/`sort_order` meta (default `creation DESC`);
/// DocType `database/query.py:CORE_DOCTYPES` selalu `creation DESC`.
pub(crate) async fn default_order(ctx: &mut Ctx, doctype: &str) -> FrappeResult<String> {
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
    let parts: Vec<String> = field
        .split(',')
        .filter_map(|spec| {
            let mut words = spec.split_whitespace();
            let f = words.next()?;
            let dir = words.next().unwrap_or(&order).to_lowercase();
            let dir = if dir == "desc" { "DESC" } else { "ASC" };
            Some(format!("{} {dir}", karat_db::quote_ident(f)))
        })
        .collect();
    Ok(parts.join(", "))
}

/// Nama tabel ber-backtick (`tab<doctype>`).
pub(crate) fn table(doctype: &str) -> String {
    karat_db::quote_ident(&karat_db::table_name(doctype))
}

/// Kolom pertama setiap baris sebagai teks (`pluck`); NULL dilewati.
pub(crate) async fn pluck(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| r.into_iter().next())
        .filter_map(|(_, v)| match v {
            Value::Null => None,
            other => Some(py_str(&other)),
        })
        .collect())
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

/// `frappe.db.exists(doctype, name, cache=True)` untuk nama dokumen.
pub(crate) async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name` = ? LIMIT 1",
        table(doctype)
    );
    Ok(!karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)])
        .await?
        .is_empty())
}
