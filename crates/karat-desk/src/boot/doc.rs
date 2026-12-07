//! Dokumen untuk boot: `frappe.get_cached_doc(...)` / `client_cache.get_doc(...)` lalu `__json__` =
//! `Document.as_dict(no_nulls=True)` (`model/document.py:load_from_db`, `load_children_from_db`,
//! `_fix_numeric_types`, `get_valid_dict`, `as_dict`), dan `frappe.db.get_singles_dict` mentah.
//!
//! Dipakai untuk `navbar_settings` (Single + child), `notification_settings`, dan doc `Country` di `docs`, lewat
//! serializer dokumen umum `karat-doc` (tahap S9 menggantikan serializer sempit S-BOOT-21). [`cast_valid`] dipakai
//! `misc::desk_page` untuk baris Page yang dibaca langsung.

use karat_core::meta::value_cint;
use karat_core::{Ctx, FrappeResult, Value};
use karat_doc::AsDict;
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

/// Dokumen sebagai `as_dict(no_nulls=True)`, atau `None` bila tidak ada (`DoesNotExistError` upstream): serializer
/// dokumen umum `karat_doc::get_doc` + `karat_doc::as_dict` (Single dari `tabSingles` atau template `new_doc`,
/// child table urut `idx`, `_fix_numeric_types`, properti privat). Field virtual: D-4 (S-DOC-07).
pub async fn get_doc_as_dict(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
) -> FrappeResult<Option<Map<String, Json>>> {
    match karat_doc::get_doc(ctx, doctype, name, false).await? {
        Some(loaded) => Ok(Some(karat_doc::as_dict(
            &loaded.doc,
            &loaded.metas,
            AsDict { no_nulls: true },
        )?)),
        None => Ok(None),
    }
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
}
