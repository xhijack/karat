//! `Document._validate_links()` (FR-DOC-3 Link, FR-DOC-5): `get_invalid_links` induk lalu tiap baris child
//! (`model/document.py`), `_get_link_doctype`, `_get_link_values_to_fetch`, `_get_link_values`, dan
//! `set_fetch_from_value` (`fetch_from`/`fetch_if_empty`).
//!
//! Prefetch `_prefetch_link_values` tidak di-port: hanya optimasi (baris prefetch dicari dengan nama persis, yang
//! meleset jatuh ke `get_value` yang sama), hasilnya identik. Cek link balik untuk hapus/cancel ada di modul
//! `backlinks` (S12), bukan di sini.

use crate::flags::Action;
use crate::{DocState, num, pyval};
use indexmap::IndexMap;
use karat_core::meta::fetch_from_link_fieldname;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value};
use serde_json::Value as Json;

/// `assert isinstance(docname, str | int), f"Unexpected value for field {df.fieldname}: {docname}"`
/// (`get_invalid_links`, temuan review DOC-7). `bool` lolos (subkelas `int`). Teks pesan memakai `str()` Python
/// (`repr` untuk isi list/dict, CPython 3.14).
fn check_link_value_type(fieldname: &str, docname: &Value) -> FrappeResult<()> {
    let shown = match docname {
        Value::Str(_) | Value::Int(_) => return Ok(()),
        Value::Json(Json::Bool(_) | Json::String(_)) => return Ok(()),
        Value::Json(Json::Number(n)) if !n.is_f64() => return Ok(()),
        Value::Float(f) => karat_core::json::py_float_repr(*f),
        Value::Json(j) => karat_core::pyrepr::py_repr(&karat_core::pyrepr::PyArg::from_json(j)),
        // Nilai tanggal/waktu hanya datang dari DB, tidak pernah dari klien.
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) | Value::Null => pyval::cstr(docname),
    };
    Err(FrappeError::new(
        ExcType::AssertionError,
        format!("Unexpected value for field {fieldname}: {shown}"),
    ))
}

/// `str(x)` Python untuk teks pesan (`None` -> `"None"`).
fn py_str(v: &Value) -> String {
    match v {
        Value::Null | Value::Json(Json::Null) => "None".to_owned(),
        Value::Json(Json::Bool(b)) => if *b { "True" } else { "False" }.to_owned(),
        other => pyval::cstr(other),
    }
}

/// `meta._link_fields_to_validate` = `get_link_fields()` (Link, `options != "[Select]"`) + `get_dynamic_link_fields()`.
fn link_fields_to_validate(meta: &DocMeta) -> Vec<&MetaRow> {
    meta.fields
        .iter()
        .filter(|df| df.fieldtype() == "Link" && df.options() != Some("[Select]"))
        .chain(
            meta.fields
                .iter()
                .filter(|df| df.fieldtype() == "Dynamic Link"),
        )
        .collect()
}

/// `meta.py:get_default_df(fieldname)`: fieldtype kolom standar (`default_fields + child_table_fields`).
fn default_df_fieldtype(fieldname: &str) -> Option<&'static str> {
    let standard = karat_core::document::DEFAULT_FIELDS.contains(&fieldname)
        || karat_core::document::CHILD_TABLE_FIELDS.contains(&fieldname);
    if !standard {
        return None;
    }
    Some(match fieldname {
        "creation" | "modified" => "Datetime",
        "idx" | "docstatus" => "Int",
        "owner" | "modified_by" => "Link",
        _ => "Data",
    })
}

/// `values_to_fetch` hasil `_get_link_values`: kolom -> nilai (`frappe._dict`).
type LinkValues = IndexMap<String, Value>;

/// `Document._get_link_values(doctype, docname, meta, values_to_fetch)` (tanpa DocType virtual): `frappe.db.get_value(
/// doctype, docname, values_to_fetch, as_dict=True)`; tidak ada -> semua `None`. Single: hanya `docname == doctype`
/// dibaca dari tabSingles (kolom yang tidak tersimpan tidak ada di hasil), nilai lain di-SELECT ke `tab<Single>`
/// sehingga MariaDB menjawab 1146; lalu `values.name = doctype`.
async fn get_link_values(
    ctx: &mut Ctx,
    link_meta: &DocMeta,
    docname: &Value,
    values_to_fetch: &[String],
) -> FrappeResult<LinkValues> {
    let doctype = link_meta.name.as_str();
    let exact_single = link_meta.issingle()
        && matches!(docname, Value::Str(s) if s == doctype)
        && doctype != "DocType";
    let mut values: LinkValues = if exact_single {
        let single = karat_db::singles::get(&ctx.site, &mut ctx.db, doctype).await?;
        let mut out = LinkValues::new();
        for f in values_to_fetch {
            if let Some(v) = single.values.get(f) {
                out.insert(f.clone(), v.clone().map_or(Value::Null, Value::Str));
            }
        }
        out
    } else {
        let mut columns: Vec<String> = Vec::new();
        for f in values_to_fetch {
            if !columns.contains(f) {
                columns.push(f.clone());
            }
        }
        let sql = format!(
            "SELECT {} FROM {} WHERE `name` = ? LIMIT 1",
            columns
                .iter()
                .map(|c| karat_db::quote_ident(c))
                .collect::<Vec<_>>()
                .join(", "),
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(docname)).await?;
        match rows.into_iter().next() {
            Some(row) => row.into_iter().collect(),
            None => LinkValues::new(),
        }
    };
    if values.is_empty() {
        values = values_to_fetch
            .iter()
            .map(|f| (f.clone(), Value::Null))
            .collect();
    }
    if link_meta.issingle() {
        values.insert("name".into(), Value::from(doctype));
    }
    Ok(values)
}

/// `Document.set_fetch_from_value(doctype, df, values)`: `values[<kolom>]` (kolom tidak ada -> KeyError, hanya
/// mungkin untuk Single); Data/Small Text/Text dari Text Editor -> `unescape_html(strip_html(nilai))` bila truthy.
async fn set_fetch_from_value(
    ctx: &mut Ctx,
    doc: &mut Document,
    link_meta: &DocMeta,
    df: &MetaRow,
    values: &LinkValues,
) -> FrappeResult<()> {
    let fetch_from = df.get_str("fetch_from").unwrap_or_default();
    let source = fetch_from.rsplit('.').next().unwrap_or_default();
    let Some(mut value) = values.get(source).cloned() else {
        return Err(FrappeError::new(ExcType::KeyError, format!("'{source}'")));
    };
    if matches!(df.fieldtype(), "Small Text" | "Text" | "Data") {
        let source_ft = match default_df_fieldtype(source) {
            Some(ft) => Some(ft.to_owned()),
            None => link_meta
                .get_field(source)
                .map(|f| f.fieldtype().to_owned()),
        };
        let Some(source_ft) = source_ft else {
            let label = df.get_str("label").unwrap_or_default();
            return Err(ctx.throw_with(
                karat_core::MsgPrint::new(format!(
                    "Please check the value of \"Fetch From\" set for field <strong>{label}</strong>"
                ))
                .title("Wrong Fetch From value")
                .raise(ExcType::ValidationError)
                .indicator("red"),
            ));
        };
        if source_ft == "Text Editor" && pyval::truthy(&value) {
            let text = pyval::cstr(&value);
            value = Value::Str(karat_core::html::unescape_html(
                &karat_core::html::strip_html(&text),
            ));
        }
    }
    if let Some(f) = df.fieldname() {
        doc.set(f, value);
    }
    Ok(())
}

/// `BaseDocument.get_invalid_links(is_submittable)` untuk satu dokumen (induk atau baris child): pesan
/// `"<Label>: <nilai>"` atau `"Row #<idx>: <Label>: <nilai>"` (dokumen ber-`parentfield`). Nilai Link diganti `name`
/// dari DB (None bila tidak ada) kecuali field virtual, dan field `fetch_from` diisi.
pub async fn get_invalid_links(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
    is_submittable: bool,
) -> FrappeResult<(Vec<String>, Vec<String>)> {
    let is_submittable = is_submittable || meta.is_submittable();
    let row_prefix = doc
        .get("parentfield")
        .filter(|v| pyval::truthy(v))
        .map(|_| format!("Row #{}: ", py_str(doc.get("idx").unwrap_or(&Value::Null))));
    let is_new = doc.get("__islocal").is_some_and(pyval::truthy);
    let mut invalid = Vec::new();
    let mut cancelled = Vec::new();
    for df in link_fields_to_validate(meta) {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let docname = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&docname) {
            continue;
        }
        check_link_value_type(fieldname, &docname)?;
        // `_get_link_doctype`.
        let options = df.options().unwrap_or_default();
        let target = if df.fieldtype() == "Link" {
            if options.is_empty() {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("Options not set for link field {fieldname}"),
                ));
            }
            options.to_owned()
        } else {
            match doc.get(options).filter(|v| pyval::truthy(v)) {
                Some(v) => pyval::cstr(v),
                None => {
                    return Err(ctx.throw(
                        ExcType::ValidationError,
                        format!(
                            "{} must be set first",
                            crate::validate::get_label(meta, options)
                        ),
                    ));
                }
            }
        };
        let link_meta = karat_meta::get_meta(ctx, &target).await?;
        // `_get_link_values_to_fetch`.
        let fields_to_fetch: Vec<&MetaRow> = meta
            .fields
            .iter()
            .filter(|f| fetch_from_link_fieldname(f) == Some(fieldname))
            .filter(|f| {
                !f.truthy("fetch_if_empty")
                    || !f
                        .fieldname()
                        .and_then(|n| doc.get(n))
                        .is_some_and(pyval::truthy)
            })
            .collect();
        let mut values_to_fetch = vec!["name".to_owned()];
        for f in &fields_to_fetch {
            let ff = f.get_str("fetch_from").unwrap_or_default();
            values_to_fetch.push(ff.rsplit('.').next().unwrap_or_default().to_owned());
        }
        let want_docstatus = is_submittable && link_meta.is_submittable();
        if want_docstatus {
            values_to_fetch.push("docstatus".to_owned());
        }
        if link_meta.is_virtual() {
            // STUB S-DOC-16: Link ke DocType virtual (`_get_link_values`: `frappe.get_doc(doctype, docname).as_dict()`
            // lewat controller virtual; pindahan sisa S-DOC-04, M3 K8). SPEC menunda Virtual DocType ke M7.
            return Err(FrappeError::not_implemented(format!(
                "Link ke DocType virtual {target}"
            )));
        }
        let values = get_link_values(ctx, &link_meta, &docname, &values_to_fetch).await?;
        let found = values.get("name").cloned().unwrap_or(Value::Null);
        if !df.truthy("is_virtual") {
            // MariaDB tidak peka huruf: simpan `name` asli dari DB (None bila tidak ada).
            doc.set(fieldname, found.clone());
        }
        let submitted = doc.docstatus() == 1;
        for f in fields_to_fetch {
            if is_new || !submitted || f.truthy("allow_on_submit") {
                set_fetch_from_value(ctx, doc, &link_meta, f, &values).await?;
            }
        }
        let label = df.get_str("label").unwrap_or("None");
        let msg = format!(
            "{}{label}: {}",
            row_prefix.as_deref().unwrap_or_default(),
            py_str(&docname)
        );
        if !pyval::truthy(&found) {
            invalid.push(msg);
        } else if fieldname != "amended_from"
            && want_docstatus
            && num::cint(values.get("docstatus").unwrap_or(&Value::Null)) == 2
        {
            cancelled.push(msg);
        }
    }
    Ok((invalid, cancelled))
}

/// `Document._validate_links()`: dilewati bila `flags.ignore_links` atau `_action == "cancel"`. Induk lalu semua
/// baris child non-computed (`get_all_children()`), `is_submittable` dari induk; LinkValidationError lebih dulu,
/// lalu CancelledLinkError.
pub async fn validate_links(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.flags.ignore_links || st.action == Some(Action::Cancel) {
        return Ok(());
    }
    let meta = st.metas.parent.clone();
    let parent_submittable = meta.is_submittable();
    let (mut invalid, mut cancelled) = get_invalid_links(ctx, &mut st.doc, &meta, false).await?;
    for (table_field, _) in meta.table_doctypes(false) {
        let count = st.doc.children.get(&table_field).map_or(0, Vec::len);
        for i in 0..count {
            let Some(child_doctype) = st
                .doc
                .children
                .get(&table_field)
                .and_then(|rows| rows.get(i))
                .map(|r| r.doctype.clone())
            else {
                continue;
            };
            let child_meta = match st.metas.meta_of(&child_doctype) {
                Ok(m) => m.clone(),
                Err(_) => karat_meta::get_meta(ctx, &child_doctype).await?,
            };
            let Some(row) = st
                .doc
                .children
                .get_mut(&table_field)
                .and_then(|rows| rows.get_mut(i))
            else {
                continue;
            };
            let (inv, can) = get_invalid_links(ctx, row, &child_meta, parent_submittable).await?;
            invalid.extend(inv);
            cancelled.extend(can);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `assert isinstance(docname, str | int)`: str/int/bool lolos; list/dict memakai repr Python termasuk teks
    /// non-ASCII yang dapat dicetak (tidak di-escape) dan `\t` yang di-escape.
    #[test]
    fn tipe_nilai_link() {
        assert!(check_link_value_type("f", &Value::from("x")).is_ok());
        assert!(check_link_value_type("f", &Value::Int(3)).is_ok());
        assert!(check_link_value_type("f", &Value::Json(serde_json::json!(true))).is_ok());
        let err =
            check_link_value_type("user", &Value::Json(serde_json::json!({"ñame": "café\tü"})))
                .err()
                .map(|e| e.message);
        assert_eq!(
            err.as_deref(),
            Some("Unexpected value for field user: {'ñame': 'café\\tü'}")
        );
        let err = check_link_value_type("f", &Value::Float(1.5))
            .err()
            .map(|e| e.message);
        assert_eq!(err.as_deref(), Some("Unexpected value for field f: 1.5"));
    }

    #[test]
    fn default_df() {
        assert_eq!(default_df_fieldtype("modified"), Some("Datetime"));
        assert_eq!(default_df_fieldtype("idx"), Some("Int"));
        assert_eq!(default_df_fieldtype("owner"), Some("Link"));
        assert_eq!(default_df_fieldtype("parenttype"), Some("Data"));
        assert_eq!(default_df_fieldtype("name"), Some("Data"));
        assert_eq!(default_df_fieldtype("title"), None);
    }

    #[test]
    fn teks_python() {
        assert_eq!(py_str(&Value::Null), "None");
        assert_eq!(py_str(&Value::Int(2)), "2");
        assert_eq!(py_str(&Value::from("a")), "a");
    }
}
