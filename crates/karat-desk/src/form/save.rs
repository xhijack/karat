//! `frappe/desk/form/save.py:savedocs`, `send_updated_docs`, `set_local_name` (FR-DESK-3, document.md §2.5).

use crate::form::{docinfo, load};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, MsgPrint, Value};
use karat_doc::{AsDict, DocState, pyval};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

/// Nama tipe Python untuk pesan `AttributeError` (`'NoneType' object has no attribute 'startswith'`).
fn py_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) => "str",
        Value::Date(_) => "datetime.date",
        Value::Datetime(_) => "datetime.datetime",
        Value::Time(_) => "datetime.timedelta",
        Value::Json(Json::Bool(_)) => "bool",
        Value::Json(Json::Array(_)) => "list",
        Value::Json(Json::Object(_)) => "dict",
        Value::Json(Json::String(_)) => "str",
        Value::Json(_) => "int",
    }
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def savedocs(doc: str, action: str)`.
fn savedocs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doc_text = args.str("doc").unwrap_or_default().to_owned();
        let action = args.str("action").unwrap_or_default().to_owned();
        let data = match karat_meta::user_settings::json_loads(&doc_text)? {
            Json::Object(m) => m,
            _ => {
                // STUB S-DOC-11: `frappe.get_doc(<bukan dict>)`.
                return Err(FrappeError::not_implemented(
                    "savedocs doc bukan objek JSON",
                ));
            }
        };
        if action == "Cancel" {
            // STUB S-DOC-11: action Cancel (`frappe.get_doc(doctype, name)` lalu `cancel`).
            return Err(FrappeError::not_implemented("savedocs action Cancel"));
        }
        let mut st = DocState::from_dict(ctx, data).await?;
        // capture_doc(doc, action): telemetri, tanpa efek.
        if st.is_new() {
            let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
            let Some(text) = pyval::as_str(&name).map(str::to_owned) else {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'startswith'",
                        py_type_name(&name)
                    ),
                ));
            };
            let prefix = format!("new-{}", st.doc.doctype.to_lowercase().replace(' ', "-"));
            if text.starts_with(&prefix) {
                st.doc.set("__temporary_name", Value::Str(text.clone()));
            }
            // set_local_name.
            st.doc.set("localname", Value::Str(text));
            st.doc.set("name", Value::Null);
        }
        if let Some(newname) = st
            .doc
            .get("__newname")
            .filter(|v| pyval::truthy(v))
            .cloned()
        {
            st.doc.set("name", newname);
        }
        let docstatus = match action.as_str() {
            "Save" => 0,
            "Submit" | "Update" => {
                // STUB S-DOC-11: action Submit/Update (`doc.submit()`, queue_in_background).
                return Err(FrappeError::not_implemented(format!(
                    "savedocs action {action}"
                )));
            }
            other => {
                return Err(FrappeError::new(ExcType::KeyError, format!("'{other}'")));
            }
        };
        st.doc.set("docstatus", Value::Int(docstatus));
        karat_doc::save::save(ctx, &mut st).await?;

        load::run_onload(&mut st.doc);
        // send_updated_docs: docinfo sesudah simpan, lalu as_dict() dengan null.
        let meta = st.metas.parent.clone();
        let info = docinfo::get_docinfo(ctx, &st.doc, &meta).await?;
        ctx.set_response("docinfo", info);
        let mut d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default())?;
        if let Some(localname) = st.doc.get("localname") {
            d.insert("localname".into(), localname.to_json());
        }
        load::push_doc(ctx, Json::Object(d));
        // add_data_to_monitor: monitor tidak aktif (S-HTTP-13).
        ctx.msgprint(MsgPrint::new("Saved").indicator("green").alert())?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.form.save.savedocs", savedocs)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::required("doc", ParamType::Str),
                Param::required("action", ParamType::Str),
            ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nama_tipe_python() {
        assert_eq!(py_type_name(&Value::Null), "NoneType");
        assert_eq!(py_type_name(&Value::Int(1)), "int");
        assert_eq!(py_type_name(&Value::Json(serde_json::json!(true))), "bool");
    }
}
