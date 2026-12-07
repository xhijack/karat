//! Bantuan query untuk boot: padanan sempit `frappe.get_all` (urutan default dari meta, `pluck`), `frappe.db.
//! get_single_value` (cast per fieldtype), dan konversi baris ke JSON.
//!
//! Query engine umum (filter bebas, permission) milik tahap reportview; boot hanya memakai query tetap dengan
//! nama tabel dan kolom literal, jadi teks SQL statis dengan parameter bind (D-6).

use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `database/query.py:CORE_DOCTYPES` yang memakai urutan default `creation DESC` tanpa membaca meta
/// (`database/utils.py:get_doctype_sort_info`).
const CORE_DOCTYPES: [&str; 14] = [
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
    "Custom Field",
    "Property Setter",
    "Module Def",
    "__Auth",
    "__global_search",
    "Singles",
    "Sessions",
    "Series",
];

/// Klausa `ORDER BY` default `frappe.get_all` (`qb_query.DatabaseQuery`, `db_query_compat=True`):
/// `database/query.py:_apply_default_order_by` dengan `sort_field`/`sort_order` meta (default `creation DESC`).
/// Mode compat: arah `desc` menjadi DESC, selain itu ASC.
pub async fn default_order(ctx: &mut Ctx, doctype: &str) -> FrappeResult<String> {
    let (field, order) = if CORE_DOCTYPES.contains(&doctype) {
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
    Ok(order_clause(&field, &order))
}

/// Teks `ORDER BY` dari `sort_field` (boleh berisi koma, tiap bagian boleh membawa arah) dan `sort_order`.
pub fn order_clause(sort_field: &str, sort_order: &str) -> String {
    let parts: Vec<String> = sort_field
        .split(',')
        .filter_map(|spec| {
            let mut words = spec.split_whitespace();
            let field = words.next()?;
            let dir = words.next().unwrap_or(sort_order).to_lowercase();
            let dir = if dir == "desc" { "DESC" } else { "ASC" };
            Some(format!("{} {dir}", karat_db::quote_ident(field)))
        })
        .collect();
    parts.join(", ")
}

/// Kolom pertama setiap baris sebagai teks (`pluck`); NULL dilewati seperti nilai `None` yang tidak berguna untuk
/// daftar nama.
pub async fn pluck(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| r.into_iter().next())
        .filter_map(|(_, v)| match v {
            Value::Str(s) => Some(s),
            Value::Null => None,
            other => Some(json_text(&other.to_json())),
        })
        .collect())
}

/// Kolom pertama setiap baris apa adanya (JSON oracle), termasuk NULL.
pub async fn pluck_json(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<Json>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| r.into_iter().next())
        .map(|(_, v)| v.to_json())
        .collect())
}

/// Baris sebagai objek JSON (`as_dict=True`), urutan kolom query.
pub async fn rows_json(
    ctx: &mut Ctx,
    sql: &str,
    params: &[Value],
) -> FrappeResult<Vec<Map<String, Json>>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(rows.into_iter().map(|r| row_json(&r)).collect())
}

pub fn row_json(row: &karat_db::Row) -> Map<String, Json> {
    row.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()
}

/// `cstr` sederhana untuk nilai JSON skalar.
pub fn json_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
    }
}

/// `frappe.db.get_single_value(doctype, field)`: nilai mentah `tabSingles` lalu `cast_fieldtype(df.fieldtype, v)`
/// (`database/database.py:get_single_value`, `utils/data.py:cast_fieldtype`). Field tanpa DocField memakai
/// `get_default_df` (default field: teks apa adanya).
pub async fn single_value(ctx: &mut Ctx, doctype: &str, field: &str) -> FrappeResult<Json> {
    let raw = karat_db::sql(
        &mut ctx.db,
        "SELECT `value` FROM `tabSingles` WHERE `doctype` = ? AND `field` = ?",
        &[Value::from(doctype), Value::from(field)],
    )
    .await?
    .into_iter()
    .next()
    .and_then(|r| r.into_iter().next())
    .map_or(Value::Null, |(_, v)| v);
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let fieldtype = meta
        .get_field(field)
        .map(|df| df.fieldtype().to_owned())
        .unwrap_or_default();
    Ok(cast_fieldtype(&fieldtype, &raw))
}

/// `utils/data.py:cast_fieldtype` untuk tipe yang dipakai boot.
pub fn cast_fieldtype(fieldtype: &str, v: &Value) -> Json {
    let text = match v {
        Value::Null => None,
        Value::Str(s) => Some(s.clone()),
        other => Some(json_text(&other.to_json())),
    };
    match fieldtype {
        "Currency" | "Float" | "Percent" => {
            let f = karat_meta::cast::flt(text.as_deref());
            serde_json::Number::from_f64(f).map_or(Json::Null, Json::Number)
        }
        "Int" | "Check" => Json::from(text.as_deref().map_or(0, karat_core::pystr::cint_str)),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Json::String(text.unwrap_or_default()),
        _ => v.to_json(),
    }
}

/// `frappe.utils.cint` untuk nilai JSON.
pub fn cint(v: &Json) -> i64 {
    karat_core::pystr::cint(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn order_clause_compat() {
        assert_eq!(order_clause("creation", "DESC"), "`creation` DESC");
        assert_eq!(order_clause("modified", "asc"), "`modified` ASC");
        assert_eq!(
            order_clause("idx asc, creation", "desc"),
            "`idx` ASC, `creation` DESC"
        );
        // Arah selain "desc" di mode compat menjadi ASC.
        assert_eq!(order_clause("name", "random"), "`name` ASC");
    }

    #[test]
    fn cast_seperti_cast_fieldtype() {
        assert_eq!(cast_fieldtype("Check", &Value::from("1")), json!(1));
        assert_eq!(cast_fieldtype("Check", &Value::Null), json!(0));
        assert_eq!(cast_fieldtype("Data", &Value::Null), json!(""));
        assert_eq!(
            cast_fieldtype("Select", &Value::from("Solid")),
            json!("Solid")
        );
        assert_eq!(cast_fieldtype("Float", &Value::from("2.5")), json!(2.5));
        assert_eq!(cast_fieldtype("Attach", &Value::Null), Json::Null);
    }
}
