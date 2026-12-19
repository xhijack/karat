//! Bantuan query untuk boot: padanan sempit `frappe.get_all` (urutan default dari meta, `pluck`), `frappe.db.
//! get_single_value` (cast per fieldtype), dan konversi baris ke JSON.
//!
//! Query engine umum (filter bebas, permission) milik tahap reportview; boot hanya memakai query tetap dengan
//! nama tabel dan kolom literal, jadi teks SQL statis dengan parameter bind (D-6).

// `database/query.py:CORE_DOCTYPES` (urutan default `creation DESC` tanpa membaca meta,
// `database/utils.py:get_doctype_sort_info`) = `karat_core::model::QUERY_CORE_DOCTYPES`.
use karat_core::model::is_query_core_doctype;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Klausa `ORDER BY` default `frappe.get_all` (`qb_query.DatabaseQuery`, `db_query_compat=True`):
/// `database/query.py:_apply_default_order_by` dengan `sort_field`/`sort_order` meta (default `creation DESC`).
/// Mode compat: arah `desc` menjadi DESC, selain itu ASC.
pub async fn default_order(ctx: &mut Ctx, doctype: &str) -> FrappeResult<String> {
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
    cast_fieldtype(&fieldtype, &raw)
}

/// `utils/data.py:cast_fieldtype` untuk tipe yang dipakai boot. Int/Check mengembalikan `cint(v)` apa adanya: teks
/// `tabSingles` berisi bilangan bulat sah di luar i64 (sampai 4.300 digit) adalah `int` Python besar yang tidak bisa
/// diwakili, jadi D-4 S-DOC-20 (K-M5-63 c), bukan 0 atau nilai jenuh.
pub fn cast_fieldtype(fieldtype: &str, v: &Value) -> FrappeResult<Json> {
    let text = match v {
        Value::Null => None,
        Value::Str(s) => Some(s.clone()),
        other => Some(json_text(&other.to_json())),
    };
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => {
            let f = karat_meta::cast::flt(text.as_deref());
            serde_json::Number::from_f64(f).map_or(Json::Null, Json::Number)
        }
        "Int" | "Check" => match text.as_deref().map(karat_core::pystr::cint_str_big) {
            None => Json::from(0),
            Some(karat_core::pystr::PyInt::Small(i)) => Json::from(i),
            Some(karat_core::pystr::PyInt::Big(_)) => {
                // STUB S-DOC-20: `get_single_value` Int/Check berisi int Python di luar i64.
                return Err(FrappeError::not_implemented(
                    "nilai Int/Check Single di luar i64 (int Python tak terbatas)",
                ));
            }
        },
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Json::String(text.unwrap_or_default()),
        _ => v.to_json(),
    })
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
        let cast = |ft: &str, v: &Value| cast_fieldtype(ft, v).ok();
        assert_eq!(cast("Check", &Value::from("1")), Some(json!(1)));
        assert_eq!(cast("Check", &Value::Null), Some(json!(0)));
        assert_eq!(cast("Data", &Value::Null), Some(json!("")));
        assert_eq!(cast("Select", &Value::from("Solid")), Some(json!("Solid")));
        assert_eq!(cast("Float", &Value::from("2.5")), Some(json!(2.5)));
        assert_eq!(cast("Attach", &Value::Null), Some(Json::Null));
    }

    /// K-M5-63 c: `cast_fieldtype("Check", '1'*400)` Python = int besar (bukan 0, bukan 1): D-4 S-DOC-20. Teks lebih
    /// dari 4.300 digit bukan `int` Python (`float` = inf -> 0, G3A-1).
    #[test]
    fn cast_int_besar_d4() {
        let ones = |n: usize| "1".repeat(n);
        for (ft, v) in [
            ("Check", ones(400)),
            ("Int", ones(20)),
            ("Int", format!("-{}", ones(4300))),
        ] {
            let err = cast_fieldtype(ft, &Value::from(v.as_str())).unwrap_err();
            assert_eq!(err.exc, karat_core::ExcType::NotImplementedError, "{ft}");
        }
        assert_eq!(
            cast_fieldtype("Check", &Value::from(ones(4301).as_str())).ok(),
            Some(json!(0))
        );
        assert_eq!(
            cast_fieldtype("Int", &Value::from("9223372036854775807")).ok(),
            Some(json!(i64::MAX))
        );
        assert_eq!(
            cast_fieldtype("Int", &Value::from(" 3.9 ")).ok(),
            Some(json!(3))
        );
    }
}
