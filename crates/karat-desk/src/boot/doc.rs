//! Dokumen untuk boot: `frappe.get_cached_doc(...)` / `client_cache.get_doc(...)` lalu `__json__` =
//! `Document.as_dict(no_nulls=True)` (`model/document.py:load_from_db`, `load_children_from_db`,
//! `_fix_numeric_types`, `get_valid_dict`, `as_dict`), dan `frappe.db.get_singles_dict` mentah.
//!
//! Dipakai untuk `navbar_settings` (Single + child), `notification_settings`, dan doc `Country` di `docs`. Serializer
//! dokumen umum (`getdoc`, field virtual) milik tahap dokumen; di sini field virtual dan `not_nullable` tanpa nilai
//! dijawab D-4 (STUB S-BOOT-21).

use karat_core::meta::{value_cint, value_truthy};
use karat_core::{Ctx, DocMeta, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `frappe.db.get_singles_dict(doctype)` tanpa cast: `(field, value)` dari `tabSingles` dalam urutan baris (indeks
/// primer `doctype, field`), semua nilai teks atau None.
pub async fn singles_dict(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Map<String, Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = ?",
        &[Value::from(doctype)],
    )
    .await?;
    let mut out = Map::new();
    for r in rows {
        let field = match r.get("field") {
            Some(Value::Str(s)) => s.clone(),
            _ => continue,
        };
        let value = r.get("value").map_or(Json::Null, Value::to_json);
        out.insert(field, value);
    }
    Ok(out)
}

/// Dokumen sebagai `as_dict(no_nulls=True)`, atau `None` bila tidak ada (`DoesNotExistError` upstream).
pub async fn get_doc_as_dict(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
) -> FrappeResult<Option<Map<String, Json>>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let values: karat_db::Row = if meta.issingle() {
        // load_from_db: get_singles_dict lalu init_from_dict, init_valid_columns, _fix_numeric_types.
        let mut row = karat_db::Row::new();
        for (k, v) in singles_dict(ctx, doctype).await? {
            row.insert(
                k,
                match v {
                    Json::String(s) => Value::Str(s),
                    _ => Value::Null,
                },
            );
        }
        if row.is_empty() {
            // frappe.new_doc(doctype, as_dict=True): default field belum di-port.
            // STUB S-BOOT-21
            return Err(ctx.not_implemented(format!("doc Single {doctype} tanpa baris tabSingles")));
        }
        fix_single_numeric_types(&meta, &mut row);
        row
    } else {
        let sql = format!(
            "SELECT * FROM {} WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        match karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)])
            .await?
            .into_iter()
            .next()
        {
            Some(row) => row,
            None => return Ok(None),
        }
    };
    let mut d = valid_dict(ctx, &meta, &values)?;
    d.insert("doctype".into(), Json::String(doctype.to_owned()));
    let parent_name = match values.get("name") {
        Some(Value::Str(s)) => s.clone(),
        _ => name.to_owned(),
    };
    for (fieldname, child_doctype) in meta.table_doctypes(true) {
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        let sql = format!(
            "SELECT * FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? ORDER BY `idx` ASC",
            karat_db::quote_ident(&karat_db::table_name(&child_doctype))
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[
                Value::from(parent_name.as_str()),
                Value::from(doctype),
                Value::from(fieldname.as_str()),
            ],
        )
        .await?;
        let mut children = Vec::with_capacity(rows.len());
        for row in rows {
            let mut c = valid_dict(ctx, &child_meta, &row)?;
            c.insert("doctype".into(), Json::String(child_doctype.clone()));
            private_properties(&mut c, &row);
            children.push(Json::Object(c));
        }
        d.insert(fieldname, Json::Array(children));
    }
    private_properties(&mut d, &values);
    Ok(Some(d))
}

/// `_fix_numeric_types` untuk nilai Single yang masih teks: Check selalu `cint`, Int `cint` dan Float/Currency/
/// Percent `flt` bila tidak None. `docstatus` menjadi int (setter `DocStatus`); `idx` tetap teks.
fn fix_single_numeric_types(meta: &DocMeta, row: &mut karat_db::Row) {
    for df in &meta.fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let current = row.get(fieldname).cloned().unwrap_or(Value::Null);
        let fixed = match df.fieldtype() {
            "Check" => Some(Value::Int(value_cint(Some(&current)))),
            "Int" if !current.is_null() => Some(Value::Int(value_cint(Some(&current)))),
            "Float" | "Currency" | "Percent" if !current.is_null() => {
                Some(Value::Float(karat_meta::cast::flt(current.as_str())))
            }
            _ => None,
        };
        if let Some(v) = fixed {
            row.insert(fieldname.to_owned(), v);
        }
    }
    let docstatus = row.get("docstatus").cloned().unwrap_or(Value::Null);
    row.insert("docstatus".into(), Value::Int(value_cint(Some(&docstatus))));
}

/// `get_valid_dict(ignore_nulls=True)`.
fn valid_dict(
    ctx: &mut Ctx,
    meta: &DocMeta,
    values: &karat_db::Row,
) -> FrappeResult<Map<String, Json>> {
    let mut d = Map::new();
    for fieldname in meta.valid_fields() {
        let mut value = values.get(&fieldname).cloned().unwrap_or(Value::Null);
        if let Some(df) = meta.get_field(&fieldname) {
            if df.truthy("is_virtual") {
                // STUB S-BOOT-21: field virtual (properti kelas atau `options` ekspresi).
                return Err(ctx.not_implemented(format!(
                    "as_dict {} dengan field virtual {fieldname}",
                    meta.name
                )));
            }
            value = cast_valid(df.fieldtype(), df.truthy("unique"), value);
            if value.is_null() && df.truthy("not_nullable") {
                // STUB S-BOOT-21: default `not_nullable` (`get_not_null_defaults`).
                return Err(ctx.not_implemented(format!(
                    "as_dict {} dengan field not_nullable kosong {fieldname}",
                    meta.name
                )));
            }
        }
        if value.is_null() {
            continue;
        }
        d.insert(fieldname, value.to_json());
    }
    Ok(d)
}

/// Cast per fieldtype di `get_valid_dict`.
pub fn cast_valid(fieldtype: &str, unique: bool, value: Value) -> Value {
    match fieldtype {
        "Check" => Value::Int(i64::from(value_cint(Some(&value)) != 0)),
        "Int" if !matches!(value, Value::Int(_)) => Value::Int(value_cint(Some(&value))),
        "Float" | "Currency" | "Percent" if !matches!(value, Value::Float(_)) => {
            Value::Float(match &value {
                Value::Int(i) => *i as f64,
                Value::Str(s) => karat_meta::cast::flt(Some(s)),
                _ => 0.0,
            })
        }
        "Read Only" => match value {
            Value::Null | Value::Str(_) => value,
            other => Value::Str(super::query::json_text(&other.to_json())),
        },
        "Datetime" | "Date" | "Time" if value == Value::Str(String::new()) => Value::Null,
        _ if unique && matches!(&value, Value::Str(s) if s.trim().is_empty()) => Value::Null,
        _ => value,
    }
}

/// Properti privat `as_dict` yang terisi (`_user_tags`, `_liked_by`; `__islocal` dkk. tidak ada pada dokumen DB).
fn private_properties(d: &mut Map<String, Json>, values: &karat_db::Row) {
    for key in ["_user_tags", "_liked_by"] {
        if let Some(v) = values.get(key)
            && value_truthy(Some(v))
        {
            d.insert(key.to_owned(), v.to_json());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_valid_seperti_get_valid_dict() {
        assert_eq!(cast_valid("Check", false, Value::Null), Value::Int(0));
        assert_eq!(cast_valid("Check", false, Value::Int(5)), Value::Int(1));
        assert_eq!(cast_valid("Int", false, Value::from("3")), Value::Int(3));
        assert_eq!(cast_valid("Float", false, Value::Int(2)), Value::Float(2.0));
        assert_eq!(cast_valid("Date", false, Value::from("")), Value::Null);
        assert_eq!(cast_valid("Data", true, Value::from("  ")), Value::Null);
        assert_eq!(
            cast_valid("Data", false, Value::from("x")),
            Value::from("x")
        );
    }

    #[test]
    fn single_numeric_types() {
        use indexmap::IndexMap;
        use karat_core::MetaRow;
        let df = |n: &str, t: &str| {
            let mut v = IndexMap::new();
            v.insert("fieldname".into(), Value::from(n));
            v.insert("fieldtype".into(), Value::from(t));
            MetaRow::new("DocField", v)
        };
        let mut meta = DocMeta::new("Navbar Settings");
        meta.fields = vec![df("flag", "Check"), df("width", "Int"), df("w2", "Int")];
        let mut row = karat_db::Row::new();
        row.insert("docstatus".into(), Value::from("0"));
        row.insert("idx".into(), Value::from("0"));
        row.insert("width".into(), Value::from("12"));
        fix_single_numeric_types(&meta, &mut row);
        assert_eq!(row["flag"], Value::Int(0));
        assert_eq!(row["width"], Value::Int(12));
        assert!(!row.contains_key("w2"));
        assert_eq!(row["docstatus"], Value::Int(0));
        assert_eq!(row["idx"], Value::from("0"));
    }
}
