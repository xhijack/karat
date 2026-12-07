//! Serialisasi dokumen: port `model/document.py:Document.get_valid_dict` dan `Document.as_dict`.
//!
//! Satu serializer untuk semua jalur (FR-DOC-1): `getdoc` (lewat `__json__` = `as_dict(no_nulls=True)`, null
//! dibuang), `savedocs` (`send_updated_docs`: `as_dict()`, null dipertahankan), `db_insert`/`db_update`
//! (`get_valid_dict(convert_dates_to_str=True, ignore_virtual=True)`), `_validate_length`, dan
//! `get_list_settings`. Urutan key: `Meta.get_valid_fields()` (`default_fields[1:]`, field data dalam urutan meta,
//! `parent*` untuk child), lalu `doctype`, child table, dan properti privat yang truthy.
//!
//! Koersi per fieldtype (`get_valid_dict`, document.md §2.2) diterapkan pada salinan; `__dict__` dokumen tidak
//! berubah, persis seperti upstream.

use crate::pyval;
use crate::{Metas, num};
use indexmap::IndexMap;
use karat_core::meta::is_table_fieldtype;
use karat_core::pystr::py_strip;
use karat_core::value::{py_str_date, py_str_datetime};
use karat_core::{DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use time::Duration;

/// Argumen `get_valid_dict(sanitize, convert_dates_to_str, ignore_nulls, ignore_virtual)`.
#[derive(Debug, Clone, Copy)]
pub struct ValidDict {
    pub sanitize: bool,
    pub convert_dates_to_str: bool,
    pub ignore_nulls: bool,
    pub ignore_virtual: bool,
}

impl Default for ValidDict {
    fn default() -> Self {
        Self {
            sanitize: true,
            convert_dates_to_str: false,
            ignore_nulls: false,
            ignore_virtual: false,
        }
    }
}

/// Properti privat yang ditambahkan `as_dict` bila truthy, dalam urutan upstream.
pub const PRIVATE_PROPERTIES: [&str; 6] = [
    "_user_tags",
    "__islocal",
    "__onload",
    "_liked_by",
    "__run_link_triggers",
    "__unsaved",
];

/// `get_not_null_defaults(fieldtype)` (`utils/defaults.py`): str -> `""`, int/float -> `0`, Table -> `None`.
fn not_null_default(fieldtype: &str) -> Value {
    match fieldtype.replace(' ', "").as_str() {
        "Check" | "Currency" | "Duration" | "Float" | "Int" | "Percent" | "Rating" => Value::Int(0),
        "Table" | "TableMultiSelect" => Value::Null,
        _ => Value::Str(String::new()),
    }
}

/// `str(timedelta)` Python (`[-]D day[s], H:MM:SS[.ffffff]`).
pub fn py_str_timedelta(td: Duration) -> String {
    let total_us = td.whole_microseconds();
    let day_us: i128 = 86_400_000_000;
    let days = total_us.div_euclid(day_us);
    let rest = total_us.rem_euclid(day_us);
    let secs = rest / 1_000_000;
    let us = rest % 1_000_000;
    let hms = format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60);
    let hms = if us != 0 {
        format!("{hms}.{us:06}")
    } else {
        hms
    };
    match days {
        0 => hms,
        d => format!("{d} day{}, {hms}", if d.abs() != 1 { "s" } else { "" }),
    }
}

/// Koersi satu nilai menurut fieldtype (`get_valid_dict`, cabang `if df:`). `Err` untuk `frappe.throw` dan untuk
/// bentuk yang belum di-port (D-4).
pub fn cast_valid(df: &karat_core::MetaRow, value: Value) -> FrappeResult<Value> {
    let fieldtype = df.fieldtype();
    if pyval::is_list(&value) && !is_table_fieldtype(fieldtype) {
        let label = df.get_str("label").unwrap_or_default();
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            format!("Value for {label} cannot be a list"),
        ));
    }
    let unique = df.truthy("unique");
    Ok(match fieldtype {
        "Check" => Value::Int(i64::from(num::cint(&value) != 0)),
        "Int" if !num::is_py_int(&value) => Value::Int(num::cint(&value)),
        "JSON" if pyval::is_dict(&value) => {
            // STUB S-DOC-07: `json.dumps(value, separators=(",", ":"))` (urutan sisip, ensure_ascii) belum ada.
            return Err(FrappeError::not_implemented(format!(
                "nilai dict untuk field JSON {}",
                df.fieldname().unwrap_or_default()
            )));
        }
        "Float" | "Currency" | "Percent" if !num::is_py_float(&value) => {
            Value::Float(num::flt(&value))
        }
        "Read Only" if !value.is_null() && pyval::as_str(&value).is_none() => {
            if pyval::is_dict(&value) {
                // STUB S-DOC-07: `str(dict)` (repr Python) belum di-port.
                return Err(FrappeError::not_implemented(
                    "nilai dict untuk field Read Only",
                ));
            }
            Value::Str(pyval::cstr(&value))
        }
        "Datetime" | "Date" | "Time" if pyval::as_str(&value) == Some("") => Value::Null,
        _ if unique && py_strip(&pyval::cstr(&value)).is_empty() => Value::Null,
        _ => value,
    })
}

/// `Document.get_valid_dict(...)` sebagai map [`Value`] berurutan `meta.get_valid_fields()`.
pub fn get_valid_dict(
    doc: &Document,
    meta: &DocMeta,
    opts: ValidDict,
) -> FrappeResult<IndexMap<String, Value>> {
    let mut d = IndexMap::new();
    for fieldname in meta.valid_fields() {
        let mut value = doc.get(&fieldname).cloned().unwrap_or(Value::Null);
        if !opts.sanitize && value.is_null() {
            d.insert(fieldname, Value::Null);
            continue;
        }
        let df = meta.get_field(&fieldname);
        let is_virtual = df.is_some_and(|f| f.truthy("is_virtual"));
        if let Some(df) = df {
            if is_virtual {
                if opts.ignore_virtual {
                    continue;
                }
                // STUB S-DOC-07: field virtual (properti kelas controller atau ekspresi `options`).
                return Err(FrappeError::not_implemented(format!(
                    "field virtual {}.{fieldname}",
                    meta.name
                )));
            }
            value = cast_valid(df, value)?;
        }
        if opts.convert_dates_to_str {
            value = match value {
                Value::Date(d) => Value::Str(py_str_date(&d)),
                Value::Datetime(dt) => Value::Str(py_str_datetime(&dt)),
                Value::Time(td) => Value::Str(py_str_timedelta(td)),
                other => other,
            };
        }
        if opts.ignore_nulls && !is_virtual && value.is_null() {
            continue;
        }
        if value.is_null()
            && let Some(df) = df
            && df.truthy("not_nullable")
        {
            value = match df.get("default") {
                Some(v) if pyval::truthy(v) => v.clone(),
                _ => not_null_default(df.fieldtype()),
            };
        }
        d.insert(fieldname, value);
    }
    Ok(d)
}

/// Opsi `as_dict` yang dipakai Karat.
#[derive(Debug, Clone, Copy, Default)]
pub struct AsDict {
    /// `no_nulls=True` (`__json__`, `getdoc`).
    pub no_nulls: bool,
}

/// `Document.as_dict(no_nulls)`: valid dict, `doctype`, child table (semua `_table_fieldnames`), properti privat.
pub fn as_dict(doc: &Document, metas: &Metas, opts: AsDict) -> FrappeResult<Map<String, Json>> {
    as_dict_with(doc, metas.meta_of(&doc.doctype)?, metas, opts)
}

fn as_dict_with(
    doc: &Document,
    meta: &DocMeta,
    metas: &Metas,
    opts: AsDict,
) -> FrappeResult<Map<String, Json>> {
    let valid = get_valid_dict(
        doc,
        meta,
        ValidDict {
            ignore_nulls: opts.no_nulls,
            ..ValidDict::default()
        },
    )?;
    let mut out: Map<String, Json> = valid.into_iter().map(|(k, v)| (k, v.to_json())).collect();
    out.insert("doctype".into(), Json::String(doc.doctype.clone()));
    for df in meta.table_fields(true) {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if df.truthy("is_virtual") {
            // STUB S-DOC-07: child table terhitung (properti controller).
            return Err(FrappeError::not_implemented(format!(
                "child table virtual {}.{fieldname}",
                meta.name
            )));
        }
        let mut rows = Vec::new();
        for child in doc.children.get(fieldname).map_or(&[][..], Vec::as_slice) {
            rows.push(Json::Object(as_dict(child, metas, opts)?));
        }
        out.insert(fieldname.to_owned(), Json::Array(rows));
    }
    for key in PRIVATE_PROPERTIES {
        if let Some(v) = doc.get(key)
            && pyval::truthy(v)
        {
            out.insert(key.to_owned(), v.to_json());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::kt_simple_meta;
    use indexmap::IndexMap;
    use serde_json::json;

    fn doc(kv: &[(&str, Value)]) -> Document {
        let mut d = Document::new("KT Simple");
        for (k, v) in kv {
            d.set(*k, v.clone());
        }
        d
    }

    fn metas() -> Metas {
        Metas::single(kt_simple_meta())
    }

    #[test]
    fn no_nulls_membuang_null_setelah_koersi() {
        let d = doc(&[
            ("name", Value::from("kt-simple-seed-1")),
            ("owner", Value::from("Administrator")),
            ("docstatus", Value::Int(0)),
            ("idx", Value::Int(0)),
            ("title", Value::from("Alpha")),
            ("qty", Value::Int(1)),
            ("rate", Value::Float(1000.5)),
            ("amount", Value::Null),
            ("status", Value::from("Open")),
            ("posting_date", Value::Null),
            ("_user_tags", Value::Null),
            ("_liked_by", Value::from("[\"x\"]")),
        ]);
        let out = as_dict(&d, &metas(), AsDict { no_nulls: true }).unwrap();
        assert_eq!(
            karat_core::json::orjson_dumps(&Json::Object(out)),
            r#"{"name":"kt-simple-seed-1","owner":"Administrator","docstatus":0,"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","doctype":"KT Simple","_liked_by":"[\"x\"]"}"#
        );
    }

    #[test]
    fn null_dipertahankan_dan_koersi_klien() {
        let d = doc(&[
            ("name", Value::from("x1")),
            ("qty", Value::from("7")),
            ("rate", Value::Int(42)),
            ("posting_date", Value::from("")),
            ("__islocal", Value::Int(0)),
            ("__unsaved", Value::Int(1)),
            ("__onload", Value::Json(json!({}))),
        ]);
        let out = as_dict(&d, &metas(), AsDict::default()).unwrap();
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "owner",
                "creation",
                "modified",
                "modified_by",
                "docstatus",
                "idx",
                "title",
                "qty",
                "rate",
                "amount",
                "status",
                "posting_date",
                "user",
                "notes",
                "secret_note",
                "doctype",
                "__unsaved"
            ]
        );
        assert_eq!(out["qty"], json!(7));
        assert_eq!(out["rate"].to_string(), "42.0");
        assert_eq!(out["posting_date"], Json::Null);
        assert_eq!(out["docstatus"], Json::Null);
    }

    #[test]
    fn bool_di_int_lolos_dan_list_ditolak() {
        let d = doc(&[("qty", Value::Json(json!(true)))]);
        let out = as_dict(&d, &metas(), AsDict::default()).unwrap();
        assert_eq!(out["qty"], json!(true));
        let d = doc(&[("title", Value::Json(json!([1])))]);
        let err = as_dict(&d, &metas(), AsDict::default()).unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        assert_eq!(err.message, "Value for Title cannot be a list");
    }

    /// Dipindah dari `karat_desk::listview` (S-DESK-01): Check null -> 0, Code null dibuang, `_liked_by` truthy.
    #[test]
    fn as_dict_list_view_settings() {
        let df = |n: &str, t: &str| {
            let mut v = IndexMap::new();
            v.insert("fieldname".into(), Value::from(n));
            v.insert("fieldtype".into(), Value::from(t));
            karat_core::MetaRow::new("DocField", v)
        };
        let mut meta = DocMeta::new("List View Settings");
        meta.fields = vec![
            df("disable_count", "Check"),
            df("fields", "Code"),
            df("section", "Section Break"),
            df("disable_scrolling", "Check"),
        ];
        let mut d = Document::new("List View Settings");
        d.set("name", Value::from("KT Simple"));
        d.set("creation", Value::from("x"));
        d.set("owner", Value::from("Administrator"));
        d.set("docstatus", Value::Int(0));
        d.set("idx", Value::Int(0));
        d.set("disable_count", Value::Int(1));
        d.set("fields", Value::Null);
        d.set("disable_scrolling", Value::Null);
        d.set("_user_tags", Value::Null);
        d.set("_liked_by", Value::from("[\"a\"]"));
        let out = as_dict(&d, &Metas::single(meta), AsDict { no_nulls: true }).unwrap();
        assert_eq!(
            Json::Object(out).to_string(),
            r#"{"name":"KT Simple","owner":"Administrator","creation":"x","docstatus":0,"idx":0,"disable_count":1,"disable_scrolling":0,"doctype":"List View Settings","_liked_by":"[\"a\"]"}"#
        );
    }

    #[test]
    fn not_nullable_memakai_default() {
        let mut meta = kt_simple_meta();
        for f in &mut meta.fields {
            if f.fieldname() == Some("title") {
                f.set("not_nullable", Value::Int(1));
            }
            if f.fieldname() == Some("qty") {
                f.set("not_nullable", Value::Int(1));
                f.set("default", Value::from("5"));
            }
        }
        let v = get_valid_dict(&doc(&[]), &meta, ValidDict::default()).unwrap();
        assert_eq!(v["title"], Value::from(""));
        // `cint(None)` = 0 sudah terjadi sebelum cek not_nullable, jadi default tidak dipakai.
        assert_eq!(v["qty"], Value::Int(0));
    }

    #[test]
    fn convert_dates_to_str() {
        let dt = time::macros::datetime!(2026-12-07 10:00:00);
        let d = doc(&[("creation", Value::Datetime(dt))]);
        let v = get_valid_dict(
            &d,
            &kt_simple_meta(),
            ValidDict {
                convert_dates_to_str: true,
                ..ValidDict::default()
            },
        )
        .unwrap();
        assert_eq!(v["creation"], Value::from("2026-12-07 10:00:00"));
    }

    #[test]
    fn timedelta_str() {
        assert_eq!(py_str_timedelta(Duration::seconds(45296)), "12:34:56");
        assert_eq!(py_str_timedelta(Duration::hours(26)), "1 day, 2:00:00");
        assert_eq!(py_str_timedelta(Duration::hours(-1)), "-1 day, 23:00:00");
        assert_eq!(
            py_str_timedelta(Duration::microseconds(3_723_500_000)),
            "1:02:03.500000"
        );
    }
}
