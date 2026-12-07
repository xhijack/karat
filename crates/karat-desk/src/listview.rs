//! `frappe/desk/listview.py:get_list_settings` (FR-DESK-3).

use karat_core::meta::value_cint;
use karat_core::{BoxFuture, Ctx, DocMeta, FrappeError, Value};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// `get_list_settings(doctype: str)`: `frappe.get_cached_doc("List View Settings", doctype)`; tidak ada ->
/// `frappe.clear_messages()` dan `None` (respons `{}` tanpa `message`).
fn get_list_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        // `Document.load_from_db` jalur cepat: `SELECT * FROM <tabel> WHERE name = %s`.
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT * FROM `tabList View Settings` WHERE `name` = ?",
            &[Value::from(doctype.as_str())],
        )
        .await?;
        let Some(row) = rows.into_iter().next() else {
            // `frappe.throw(DoesNotExistError)` lalu `except: frappe.clear_messages()`.
            ctx.clear_messages();
            return Ok(None);
        };
        let meta = karat_meta::get_meta(ctx, "List View Settings").await?;
        Ok(Some(Json::Object(document_as_dict(&meta, &row)?)))
    })
}

/// `Document.as_dict(no_nulls=True)` (via `__json__`) untuk dokumen tanpa child table yang dimuat dari DB:
/// `get_valid_dict(ignore_nulls=True)`, `doctype`, lalu properti privat yang terisi.
///
/// Port sempit untuk `get_list_settings`; serializer dokumen umum (`getdoc`, child table, field virtual)
/// milik tahap dokumen.
pub fn document_as_dict(
    meta: &DocMeta,
    row: &karat_db::Row,
) -> Result<Map<String, Json>, FrappeError> {
    if !meta.table_fields(true).is_empty() || meta.fields.iter().any(|f| f.truthy("is_virtual")) {
        // STUB S-DESK-01: child table dan field virtual belum didukung serializer sempit ini.
        return Err(FrappeError::not_implemented(format!(
            "as_dict {} dengan child table atau field virtual",
            meta.name
        )));
    }
    let mut d = Map::new();
    for fieldname in meta.valid_fields() {
        let mut value = row.get(&fieldname).cloned().unwrap_or(Value::Null);
        if let Some(df) = meta.get_field(&fieldname) {
            let ft = df.fieldtype();
            value = match ft {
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
                    other => Value::Str(match other.to_json() {
                        Json::String(s) => s,
                        j => j.to_string(),
                    }),
                },
                "Datetime" | "Date" | "Time" if value == Value::Str(String::new()) => Value::Null,
                _ if df.truthy("unique")
                    && matches!(&value, Value::Str(s) if s.trim().is_empty()) =>
                {
                    Value::Null
                }
                _ => value,
            };
        }
        if value.is_null() {
            continue;
        }
        d.insert(fieldname, value.to_json());
    }
    d.insert("doctype".into(), Json::String(meta.name.clone()));
    for key in ["_user_tags", "_liked_by"] {
        if let Some(v) = row.get(key)
            && karat_core::meta::value_truthy(Some(v))
        {
            d.insert(key.to_owned(), v.to_json());
        }
    }
    Ok(d)
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.listview.get_list_settings", get_list_settings)
            .params(&[Param::required("doctype", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;
    use karat_core::MetaRow;

    fn df(fieldname: &str, fieldtype: &str) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from(fieldname));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        MetaRow::new("DocField", v)
    }

    #[test]
    fn as_dict_list_view_settings() {
        let mut meta = DocMeta::new("List View Settings");
        meta.fields = vec![
            df("disable_count", "Check"),
            df("fields", "Code"),
            df("section", "Section Break"),
            df("disable_scrolling", "Check"),
        ];
        let mut row = karat_db::Row::new();
        row.insert("name".into(), Value::from("KT Simple"));
        row.insert("creation".into(), Value::from("x"));
        row.insert("owner".into(), Value::from("Administrator"));
        row.insert("docstatus".into(), Value::Int(0));
        row.insert("idx".into(), Value::Int(0));
        row.insert("disable_count".into(), Value::Int(1));
        row.insert("fields".into(), Value::Null);
        row.insert("disable_scrolling".into(), Value::Null);
        row.insert("_user_tags".into(), Value::Null);
        row.insert("_liked_by".into(), Value::from("[\"a\"]"));
        let d = document_as_dict(&meta, &row).unwrap();
        assert_eq!(
            Json::Object(d).to_string(),
            r#"{"name":"KT Simple","owner":"Administrator","creation":"x","docstatus":0,"idx":0,"disable_count":1,"disable_scrolling":0,"doctype":"List View Settings","_liked_by":"[\"a\"]"}"#
        );
    }
}
