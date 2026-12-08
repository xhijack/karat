//! `Document._validate_links()` (`BaseDocument.get_invalid_links`, `model/base_document.py`) untuk dokumen induk
//! (FR-DOC-3 Link, FR-DOC-5).
//!
//! Dipindah dari `save.rs` di tahap S1 M3 tanpa perubahan perilaku; diisi tahap S9 (baris child `Row #N:`, Link ke
//! Single, `fetch_from`, `docs/m3/interfaces.md` bagian 9). Cek link balik untuk hapus/cancel ada di modul
//! `backlinks` (S12), bukan di sini.

use crate::flags::Action;
use crate::{DocState, num, pyval, validate};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// `assert isinstance(docname, str | int), f"Unexpected value for field {df.fieldname}: {docname}"`
/// (`get_invalid_links`, temuan review DOC-7). `bool` lolos (subkelas `int`).
fn check_link_value_type(fieldname: &str, docname: &Value) -> FrappeResult<()> {
    let shown = match docname {
        Value::Str(_) | Value::Int(_) => return Ok(()),
        Value::Json(Json::Bool(_) | Json::String(_)) => return Ok(()),
        Value::Json(Json::Number(n)) if !n.is_f64() => return Ok(()),
        Value::Float(f) => karat_core::json::py_float_repr(*f),
        Value::Json(j) => match pyval::py_repr_json(j) {
            Some(r) => r,
            None => {
                // STUB S-DOC-04: repr Python string non-ASCII (escape `isprintable`) untuk pesan AssertionError.
                return Err(FrappeError::not_implemented(format!(
                    "pesan AssertionError Link {fieldname} dengan teks non-ASCII"
                )));
            }
        },
        // Nilai tanggal/waktu hanya datang dari DB, tidak pernah dari klien.
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) | Value::Null => pyval::cstr(docname),
    };
    Err(FrappeError::new(
        ExcType::AssertionError,
        format!("Unexpected value for field {fieldname}: {shown}"),
    ))
}

/// `Document._validate_links()` (`get_invalid_links`): nilai Link diganti `name` dari DB (kanonisasi huruf),
/// yang tidak ada -> `LinkValidationError "Could not find {Label}: {value}"`.
pub async fn validate_links(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.flags.ignore_links || st.action == Some(Action::Cancel) {
        return Ok(());
    }
    let meta = st.metas.parent.clone();
    let mut invalid: Vec<String> = Vec::new();
    let mut cancelled: Vec<String> = Vec::new();
    // `meta._link_fields_to_validate` = `get_link_fields() + get_dynamic_link_fields()`: semua Link dulu.
    let is_link_df =
        |df: &&karat_core::MetaRow| df.fieldtype() == "Link" && df.options() != Some("[Select]");
    let link_fields = meta.fields.iter().filter(is_link_df).chain(
        meta.fields
            .iter()
            .filter(|df| df.fieldtype() == "Dynamic Link"),
    );
    for df in link_fields {
        let options = df.options().unwrap_or_default();
        let is_link = df.fieldtype() == "Link";
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let docname = st.doc.get(fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&docname) {
            continue;
        }
        check_link_value_type(fieldname, &docname)?;
        let target = if is_link {
            if options.is_empty() {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("Options not set for link field {fieldname}"),
                ));
            }
            options.to_owned()
        } else {
            match st.doc.get(options).filter(|v| pyval::truthy(v)) {
                Some(v) => pyval::cstr(v),
                None => {
                    return Err(ctx.throw(
                        ExcType::ValidationError,
                        format!("{} must be set first", validate::get_label(&meta, options)),
                    ));
                }
            }
        };
        let link_meta = karat_meta::get_meta(ctx, &target).await?;
        let prefix = format!("{fieldname}.");
        if meta.fields.iter().any(|f| {
            f.get_str("fetch_from")
                .is_some_and(|ff| ff.starts_with(&prefix))
        }) {
            // STUB S-DOC-04: fetch_from (`set_fetch_from_value`).
            return Err(FrappeError::not_implemented(format!(
                "fetch_from dari {}.{fieldname}",
                meta.name
            )));
        }
        if link_meta.is_virtual() {
            // STUB S-DOC-04: Link ke DocType virtual.
            return Err(FrappeError::not_implemented(format!(
                "Link ke DocType virtual {target}"
            )));
        }
        let want_docstatus = meta.is_submittable() && link_meta.is_submittable();
        let text = pyval::cstr(&docname);
        let (found, linked_docstatus) = if link_meta.issingle() {
            (Some(link_meta.name.clone()), 0)
        } else {
            let sql = format!(
                "SELECT `name`{} FROM {} WHERE `name` = ? LIMIT 1",
                if want_docstatus { ", `docstatus`" } else { "" },
                karat_db::quote_ident(&karat_db::table_name(&link_meta.name))
            );
            let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(text.as_str())]).await?;
            match rows.first() {
                Some(r) => (
                    r.get("name").map(pyval::cstr),
                    num::cint(r.get("docstatus").unwrap_or(&Value::Null)),
                ),
                None => (None, 0),
            }
        };
        if !df.truthy("is_virtual") {
            st.doc
                .set(fieldname, found.clone().map_or(Value::Null, Value::Str));
        }
        let label = df.get_str("label").unwrap_or_default();
        let msg = format!("{label}: {text}");
        if found.is_none() {
            invalid.push(msg);
        } else if fieldname != "amended_from" && want_docstatus && linked_docstatus == 2 {
            cancelled.push(msg);
        }
    }
    if !invalid.is_empty() {
        return Err(ctx.throw(
            ExcType::LinkValidationError,
            format!("Could not find {}", invalid.join(", ")),
        ));
    }
    if !cancelled.is_empty() {
        return Err(ctx.throw(
            ExcType::CancelledLinkError,
            format!("Cannot link cancelled document: {}", cancelled.join(", ")),
        ));
    }
    Ok(())
}
