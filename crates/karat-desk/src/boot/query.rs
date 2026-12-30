//! Query helpers for the boot: narrow counterparts of `frappe.get_all` (default order from meta, `pluck`), `frappe.db.
//! get_single_value` (cast per fieldtype), and the conversion of rows to JSON.
//!
//! The general query engine (free filters, permissions) belongs to the reportview stage; the boot only uses fixed
//! queries with literal table and column names, so static SQL text with bind parameters (D-6).

// `database/query.py:CORE_DOCTYPES` (default order `creation DESC` without reading meta,
// `database/utils.py:get_doctype_sort_info`) = `karat_core::model::QUERY_CORE_DOCTYPES`.
use karat_core::model::is_query_core_doctype;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// The default `ORDER BY` clause of `frappe.get_all` (`qb_query.DatabaseQuery`, `db_query_compat=True`):
/// `database/query.py:_apply_default_order_by` with the meta `sort_field`/`sort_order` (default `creation DESC`).
/// compat mode: the direction `desc` becomes DESC, anything else ASC.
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

/// `ORDER BY` text from `sort_field` (may contain commas, each part may have its own direction) and `sort_order`.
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

/// First column of each row as text (`pluck`); NULL is skipped, like a `None` value that is useless in a list of
/// names.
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

/// First column of each row as it is (the oracle's JSON), including NULL.
pub async fn pluck_json(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<Json>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| r.into_iter().next())
        .map(|(_, v)| v.to_json())
        .collect())
}

/// Rows as JSON objects (`as_dict=True`), in query column order.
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

/// Simple `cstr` for scalar JSON values.
pub fn json_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
    }
}

/// `frappe.db.get_single_value(doctype, field)`: the raw `tabSingles` value, then `cast_fieldtype(df.fieldtype, v)`
/// (`database/database.py:get_single_value`, `utils/data.py:cast_fieldtype`). A field without a DocField uses
/// `get_default_df` (default field: text as it is).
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

/// `utils/data.py:cast_fieldtype` for the types that the boot uses. Int/Check return `cint(v)` as it is: a `tabSingles`
/// text with a valid integer outside i64 (up to 4,300 digits) is a big Python `int` that cannot be represented, so D-4
/// S-DOC-20 (K-M5-63 c), not 0 or a saturated value.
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
                // STUB S-DOC-20: `get_single_value` of an Int/Check that holds a Python int outside i64.
                return Err(FrappeError::not_implemented(
                    "Single Int/Check value outside i64 (unbounded Python int)",
                ));
            }
        },
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Json::String(text.unwrap_or_default()),
        _ => v.to_json(),
    })
}

/// `frappe.utils.cint` for JSON values.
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
        // In compat mode a direction other than "desc" becomes ASC.
        assert_eq!(order_clause("name", "random"), "`name` ASC");
    }

    #[test]
    fn cast_like_cast_fieldtype() {
        let cast = |ft: &str, v: &Value| cast_fieldtype(ft, v).ok();
        assert_eq!(cast("Check", &Value::from("1")), Some(json!(1)));
        assert_eq!(cast("Check", &Value::Null), Some(json!(0)));
        assert_eq!(cast("Data", &Value::Null), Some(json!("")));
        assert_eq!(cast("Select", &Value::from("Solid")), Some(json!("Solid")));
        assert_eq!(cast("Float", &Value::from("2.5")), Some(json!(2.5)));
        assert_eq!(cast("Attach", &Value::Null), Some(Json::Null));
    }

    /// K-M5-63 c: Python's `cast_fieldtype("Check", '1'*400)` = a big int (not 0, not 1): D-4 S-DOC-20. Text of more
    /// than 4,300 digits is not a Python `int` (`float` = inf -> 0, G3A-1).
    #[test]
    fn cast_large_int_d4() {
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
