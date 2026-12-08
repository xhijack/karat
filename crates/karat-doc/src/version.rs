//! `track_changes` -> `tabVersion`: port `core/doctype/version/version.py:get_diff`, `Version.set_diff`,
//! `Version.set_impersonator`, dan `model/document.py:save_version` (FR-DOC-10).

use crate::format::{FormatSettings, get_formatted};
use crate::{DocState, pyval};
use karat_core::meta::{NO_VALUE_FIELDS, is_table_fieldtype};
use karat_core::{BoxFuture, Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Fieldtype yang tidak diformat sebelum dibandingkan (`blacklisted_fields`).
const BLACKLISTED: [&str; 4] = ["Markdown Editor", "Text Editor", "Code", "HTML Editor"];

/// `get_diff(old, new)` untuk dokumen tanpa child table. `None` bila tidak ada perubahan.
///
/// `old` dimuat dari DB (nilai bertipe), `new` adalah isi dokumen in-memory (nilai klien yang belum dikoersi), jadi
/// perbandingan memakai semantik `!=` Python (`0 == 0.0`, `"7" != 5`); nilai truthy diformat dulu lewat
/// `get_formatted`, nilai falsy dibiarkan mentah.
pub async fn get_diff(
    ctx: &mut Ctx,
    old: &Document,
    new: &Document,
    meta: &DocMeta,
    settings: &FormatSettings,
) -> FrappeResult<Option<Map<String, Json>>> {
    let Some((diff, changed_links)) = diff_docs(old, new, meta, settings)? else {
        return Ok(None);
    };
    for target in changed_links {
        let link_meta = karat_meta::get_meta(ctx, &target).await?;
        let title_field = link_meta
            .get_str("title_field")
            .filter(|t| !t.is_empty())
            .unwrap_or("name");
        if link_meta.truthy("show_title_field_in_link") && title_field != "name" {
            // STUB S-DOC-04: judul Link (`show_title_field_in_link`) di diff Version.
            return Err(FrappeError::not_implemented(format!(
                "Version dengan judul Link {target}"
            )));
        }
    }
    Ok(Some(diff))
}

/// Hasil `diff_docs`: diff (`out`) dan DocType target field Link yang berubah.
pub type DiffWithLinks = (Map<String, Json>, Vec<String>);

/// Bagian murni `get_diff`: diff dan daftar DocType target field Link yang berubah (untuk cek judul link).
pub fn diff_docs(
    old: &Document,
    new: &Document,
    meta: &DocMeta,
    settings: &FormatSettings,
) -> FrappeResult<Option<DiffWithLinks>> {
    let mut changed: Vec<Json> = Vec::new();
    let mut changed_links: Vec<String> = Vec::new();
    for df in &meta.fields {
        let fieldtype = df.fieldtype();
        if (NO_VALUE_FIELDS.contains(&fieldtype) && !is_table_fieldtype(fieldtype))
            || df.truthy("is_virtual")
        {
            continue;
        }
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if is_table_fieldtype(fieldtype) {
            // STUB S-DOC-04: diff child table (`added`, `removed`, `row_changed`).
            return Err(FrappeError::not_implemented(format!(
                "Version untuk child table {}.{fieldname}",
                meta.name
            )));
        }
        let mut old_value = old.get(fieldname).cloned().unwrap_or(Value::Null);
        let mut new_value = new.get(fieldname).cloned().unwrap_or(Value::Null);
        if matches!(fieldtype, "Link" | "Dynamic Link") {
            old_value = Value::Str(pyval::cstr(&old_value));
            new_value = Value::Str(pyval::cstr(&new_value));
        }
        if matches!(fieldtype, "Datetime" | "Date" | "Time")
            && old_value.is_null()
            && pyval::as_str(&new_value) == Some("")
        {
            new_value = Value::Null;
        }
        if pyval::py_eq(&old_value, &new_value) {
            continue;
        }
        if !BLACKLISTED.contains(&fieldtype) {
            if pyval::truthy(&old_value) {
                old_value = get_formatted(old, df, settings)?;
            }
            if pyval::truthy(&new_value) {
                new_value = get_formatted(new, df, settings)?;
            }
        }
        if pyval::py_eq(&old_value, &new_value) {
            continue;
        }
        if fieldtype == "Link"
            && let Some(target) = df.options().filter(|o| !o.is_empty())
        {
            changed_links.push(target.to_owned());
        }
        changed.push(Json::Array(vec![
            Json::String(fieldname.to_owned()),
            old_value.to_json(),
            new_value.to_json(),
        ]));
    }
    for key in ["name", "docstatus"] {
        let old_value = old.get(key).cloned().unwrap_or(Value::Null);
        let new_value = new.get(key).cloned().unwrap_or(Value::Null);
        let (old_value, new_value) = if key == "docstatus" {
            (
                Value::Int(crate::num::cint(&old_value)),
                Value::Int(crate::num::cint(&new_value)),
            )
        } else {
            (old_value, new_value)
        };
        if !pyval::py_eq(&old_value, &new_value) {
            changed.push(Json::Array(vec![
                Json::String(key.to_owned()),
                old_value.to_json(),
                new_value.to_json(),
            ]));
        }
    }
    if changed.is_empty() {
        return Ok(None);
    }
    let mut out = Map::new();
    out.insert("changed".into(), Json::Array(changed));
    out.insert("added".into(), Json::Array(Vec::new()));
    out.insert("removed".into(), Json::Array(Vec::new()));
    out.insert("row_changed".into(), Json::Array(Vec::new()));
    // `new.flags.via_data_import`, `new.flags.updater_reference`: tidak pernah di-set lewat savedocs.
    out.insert("data_import".into(), Json::Null);
    out.insert("updater_reference".into(), Json::Null);
    Ok(Some((out, changed_links)))
}

/// `Version.set_impersonator(data)`: `impersonated_by` dan `audit_user` dari data sesi bila truthy.
fn set_impersonator(ctx: &Ctx, data: &mut Map<String, Json>) {
    let Some(session) = karat_auth::session(ctx) else {
        return;
    };
    for key in ["impersonated_by", "audit_user"] {
        if let Some(v) = session.data.get(key)
            && karat_core::pystr::truthy(v)
        {
            data.insert(key.to_owned(), v.clone());
        }
    }
}

/// `Document.save_version()`: Version hanya untuk update (`_doc_before_save` ada); insert tanpa
/// `updater_reference` tidak membuat Version (`new_doc("Version")` tanpa insert). Future ber-box karena insert
/// Version memanggil kembali `save::insert`.
pub fn save_version<'a>(ctx: &'a mut Ctx, st: &'a DocState) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async move {
        let meta = st.meta();
        if !meta.truthy("track_changes") || meta.name == "Version" || st.flags.ignore_version {
            return Ok(());
        }
        let Some(before) = &st.doc_before_save else {
            if pyval::truthy(st.doc.get("amended_from").unwrap_or(&Value::Null)) {
                // STUB S-DOC-04: Version untuk dokumen amendment.
                return Err(FrappeError::not_implemented("Version untuk amended_from"));
            }
            return Ok(());
        };
        let settings = FormatSettings::load(ctx).await?;
        let Some(mut diff) = get_diff(ctx, before, &st.doc, meta, &settings).await? else {
            return Ok(());
        };
        set_impersonator(ctx, &mut diff);
        let data = karat_core::json::as_json_compact(&Json::Object(diff));
        let mut version = DocState::new_doc(ctx, "Version").await?;
        version
            .doc
            .set("ref_doctype", Value::from(st.doc.doctype.as_str()));
        version.doc.set(
            "docname",
            st.doc.get("name").cloned().unwrap_or(Value::Null),
        );
        version.doc.set("data", Value::Str(data));
        version.flags.ignore_permissions = true;
        // K6 (ADR 0004 varian D+): insert internal `Version` lolos pagar status `Internal(InternalInsert)`.
        version.flags.internal_use = Some(crate::controller::Use::InternalInsert);
        crate::save::insert(ctx, &mut version).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::tests::oracle_settings;
    use crate::tests::kt_simple_meta;

    fn doc(kv: &[(&str, Value)]) -> Document {
        let mut d = Document::new("KT Simple");
        for (k, v) in kv {
            d.set(*k, v.clone());
        }
        d
    }

    fn diff(old: &Document, new: &Document) -> Option<String> {
        diff_docs(old, new, &kt_simple_meta(), &oracle_settings())
            .unwrap()
            .map(|(d, _)| karat_core::json::as_json_compact(&Json::Object(d)))
    }

    /// Nilai Version nyata dari oracle (document.md §3.4).
    #[test]
    fn diff_seperti_oracle() {
        let old = doc(&[
            ("name", Value::from("li6peim4bc")),
            ("docstatus", Value::Int(0)),
            ("qty", Value::Int(0)),
            ("rate", Value::Float(0.0)),
            ("amount", Value::Float(0.0)),
            ("title", Value::from("research-insert-2")),
            ("status", Value::from("Open")),
        ]);
        let new = doc(&[
            ("name", Value::from("li6peim4bc")),
            ("docstatus", Value::Int(0)),
            ("qty", Value::Int(3)),
            ("rate", Value::Int(0)),
            ("amount", Value::Int(0)),
            ("title", Value::from("research-insert-2")),
            ("status", Value::from("Open")),
        ]);
        assert_eq!(
            diff(&old, &new).unwrap(),
            r#"{"added":[],"changed":[["qty",0,"3"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        );

        let old = doc(&[
            ("title", Value::from("research-insert-1")),
            ("qty", Value::Int(5)),
            ("rate", Value::Float(12.345678)),
            ("amount", Value::Float(0.0)),
            ("status", Value::from("Open")),
            ("posting_date", Value::Null),
            ("user", Value::Null),
            ("notes", Value::Null),
        ]);
        let new = doc(&[
            ("title", Value::from("research-insert-1b")),
            ("qty", Value::Int(5)),
            ("rate", Value::Float(1000.5)),
            ("amount", Value::Int(0)),
            ("status", Value::from("Closed")),
            ("posting_date", Value::from("2026-12-07")),
            ("user", Value::from("Administrator")),
            ("notes", Value::from("<p>halo dunia</p>")),
        ]);
        assert_eq!(
            diff(&old, &new).unwrap(),
            r#"{"added":[],"changed":[["title","research-insert-1","research-insert-1b"],["rate","Rp 12,35","Rp 1.000,50"],["status","Open","Closed"],["posting_date",null,"07-12-2026"],["user","","Administrator"],["notes",null,"<p>halo dunia</p>"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        );

        let old = doc(&[
            ("qty", Value::Int(5)),
            ("rate", Value::Float(1000.5)),
            ("amount", Value::Float(0.0)),
        ]);
        let new = doc(&[
            ("qty", Value::from("7")),
            ("rate", Value::Float(1.1234567891234)),
            ("amount", Value::Int(42)),
        ]);
        assert_eq!(
            diff(&old, &new).unwrap(),
            r#"{"added":[],"changed":[["qty","5","7"],["rate","Rp 1.000,50","Rp 1,12"],["amount",0.0,"Rp 42,00"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        );
    }

    #[test]
    fn tanpa_perubahan_tidak_ada_version() {
        let old = doc(&[("qty", Value::Int(5)), ("amount", Value::Float(0.0))]);
        let new = doc(&[("qty", Value::from("5")), ("amount", Value::Int(0))]);
        assert_eq!(diff(&old, &new), None);
    }
}
