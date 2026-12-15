//! `track_changes` -> `tabVersion` (FR-DOC-9): port `core/doctype/version/version.py:{get_diff,
//! Version.set_diff, Version.for_insert, Version.set_impersonator}` dan `model/document.py:save_version`.

use crate::flags::DocFlags;
use crate::format::{CtxEnv, FormatEnv, get_formatted};
use crate::serialize::{self, AsDict};
use crate::{DocState, Metas, load, pyval, shadow};
use karat_core::meta::{NO_VALUE_FIELDS, is_table_fieldtype};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, MetaRow, Value};
use serde_json::{Map, Value as Json};

/// Fieldtype yang tidak diformat sebelum dibandingkan (`blacklisted_fields`).
const BLACKLISTED: [&str; 4] = ["Markdown Editor", "Text Editor", "Code", "HTML Editor"];

/// `frappe.model.datetime_fields`.
const DATETIME_FIELDS: [&str; 3] = ["Datetime", "Date", "Time"];

/// `FIELDTYPES_TO_IGNORE` (`no_value_fields` tanpa `table_fields`) dan field virtual.
fn ignored(df: &MetaRow) -> bool {
    let fieldtype = df.fieldtype();
    (NO_VALUE_FIELDS.contains(&fieldtype) && !is_table_fieldtype(fieldtype))
        || df.truthy("is_virtual")
}

/// `get_diff(old, new)`: `None` bila tidak ada perubahan. `metas` memuat meta `new.doctype` dan child-nya; `flags`
/// = `new.flags` (`via_data_import`, `updater_reference`).
///
/// Perbandingan memakai semantik `!=` Python (`0 == 0.0`, `"7" != 5`): `old` dimuat dari DB (nilai bertipe), `new`
/// berisi nilai klien yang belum dikoersi. Nilai truthy diformat dulu lewat `get_formatted`, nilai falsy mentah.
pub async fn get_diff(
    env: &mut dyn FormatEnv,
    old: &Document,
    new: &Document,
    metas: &Metas,
    flags: &DocFlags,
) -> FrappeResult<Option<Map<String, Json>>> {
    get_diff_noting(env, old, new, metas, flags, &mut false).await
}

/// [`get_diff`] yang juga melaporkan apakah `new.get_formatted(...)` dipanggil untuk field induk (nilai baru truthy
/// yang berubah, `version.py:get_diff` 180-183): key klien `get_formatted` menutupi method itu (temuan review L1a-42).
pub async fn get_diff_noting(
    env: &mut dyn FormatEnv,
    old: &Document,
    new: &Document,
    metas: &Metas,
    flags: &DocFlags,
    new_formatted: &mut bool,
) -> FrappeResult<Option<Map<String, Json>>> {
    let meta = metas.meta_of(&new.doctype)?.clone();
    let mut changed: Vec<Json> = Vec::new();
    let mut added: Vec<Json> = Vec::new();
    let mut removed: Vec<Json> = Vec::new();
    let mut row_changed: Vec<Json> = Vec::new();

    let amended_from = new.get("amended_from").cloned().unwrap_or(Value::Null);
    let old_name = old.get("name").cloned().unwrap_or(Value::Null);
    let row_name_field = if pyval::truthy(&amended_from) && pyval::py_eq(&amended_from, &old_name) {
        "_amended_from"
    } else {
        "name"
    };

    for df in &meta.fields {
        if ignored(df) {
            continue;
        }
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if !is_table_fieldtype(df.fieldtype()) {
            if let Some(change) = field_change(env, df, old, new, None, None, new_formatted).await?
            {
                changed.push(change);
            }
            continue;
        }
        let old_rows = old.children.get(fieldname).map_or(&[][..], Vec::as_slice);
        let new_rows = new.children.get(fieldname).map_or(&[][..], Vec::as_slice);
        let mut found: Vec<Value> = Vec::new();
        for (i, row) in new_rows.iter().enumerate() {
            let key = row.get(row_name_field).cloned().unwrap_or(Value::Null);
            // `old_rows_by_name[d.name] = d`: baris terakhir dengan nama sama yang menang.
            let matched = if pyval::truthy(&key) {
                old_rows
                    .iter()
                    .rev()
                    .find(|o| pyval::py_eq(o.get("name").unwrap_or(&Value::Null), &key))
            } else {
                None
            };
            let Some(old_row) = matched else {
                added.push(Json::Array(vec![
                    Json::String(fieldname.to_owned()),
                    Json::Object(serialize::as_dict(row, metas, AsDict::default())?),
                ]));
                continue;
            };
            found.push(key);
            // `get_diff(old_row, d, for_child=True)`: field child saja, tanpa `name`/`docstatus`.
            let child_meta = metas.meta_of(&row.doctype)?.clone();
            let mut row_diff: Vec<Json> = Vec::new();
            for cdf in &child_meta.fields {
                if ignored(cdf) {
                    continue;
                }
                if let Some(change) =
                    field_change(env, cdf, old_row, row, Some(old), Some(new), &mut false).await?
                {
                    row_diff.push(change);
                }
            }
            if !row_diff.is_empty() {
                row_changed.push(Json::Array(vec![
                    Json::String(fieldname.to_owned()),
                    Json::from(i),
                    row.get("name").cloned().unwrap_or(Value::Null).to_json(),
                    Json::Array(row_diff),
                ]));
            }
        }
        for old_row in old_rows {
            let name = old_row.get("name").unwrap_or(&Value::Null);
            if !found.iter().any(|f| pyval::py_eq(f, name)) {
                removed.push(Json::Array(vec![
                    Json::String(fieldname.to_owned()),
                    Json::Object(serialize::as_dict(old_row, metas, AsDict::default())?),
                ]));
            }
        }
    }

    for key in ["name", "docstatus"] {
        let old_value = old.get(key).cloned().unwrap_or(Value::Null);
        let new_value = new.get(key).cloned().unwrap_or(Value::Null);
        // `Document.docstatus` = `DocStatus(cint(...))`.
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
    if changed.is_empty() && added.is_empty() && removed.is_empty() && row_changed.is_empty() {
        return Ok(None);
    }
    let mut out = Map::new();
    out.insert("changed".into(), Json::Array(changed));
    out.insert("added".into(), Json::Array(added));
    out.insert("removed".into(), Json::Array(removed));
    out.insert("row_changed".into(), Json::Array(row_changed));
    out.insert(
        "data_import".into(),
        flags.via_data_import.clone().unwrap_or(Json::Null),
    );
    out.insert(
        "updater_reference".into(),
        flags.updater_reference.clone().unwrap_or(Json::Null),
    );
    Ok(Some(out))
}

/// Satu field non-tabel di `get_diff`: `[fieldname, old, new]` bila berbeda setelah format. `old_parent` dan
/// `new_parent` = `parent_doc` baris child (format child memakai dokumen induk).
async fn field_change(
    env: &mut dyn FormatEnv,
    df: &MetaRow,
    old: &Document,
    new: &Document,
    old_parent: Option<&Document>,
    new_parent: Option<&Document>,
    new_formatted: &mut bool,
) -> FrappeResult<Option<Json>> {
    let fieldtype = df.fieldtype();
    let Some(fieldname) = df.fieldname() else {
        return Ok(None);
    };
    let mut old_value = old.get(fieldname).cloned().unwrap_or(Value::Null);
    let mut new_value = new.get(fieldname).cloned().unwrap_or(Value::Null);
    if matches!(fieldtype, "Link" | "Dynamic Link") {
        old_value = Value::Str(pyval::cstr(&old_value));
        new_value = Value::Str(pyval::cstr(&new_value));
    }
    if DATETIME_FIELDS.contains(&fieldtype)
        && old_value.is_null()
        && pyval::as_str(&new_value) == Some("")
    {
        new_value = Value::Null;
    }
    if pyval::py_eq(&old_value, &new_value) {
        return Ok(None);
    }
    if !BLACKLISTED.contains(&fieldtype) {
        if pyval::truthy(&old_value) {
            old_value = get_formatted(env, old, old_parent, df).await?;
        }
        if pyval::truthy(&new_value) {
            *new_formatted = true;
            new_value = get_formatted(env, new, new_parent, df).await?;
        }
    }
    if pyval::py_eq(&old_value, &new_value) {
        return Ok(None);
    }
    if fieldtype == "Link"
        && let Some(target) = df.options().filter(|o| !o.is_empty())
    {
        let link_meta = env.meta(target).await?;
        let title_field = link_meta.title_field();
        // Judul Link (`show_title_field_in_link`): `frappe.db.get_values(options, {"name": ("in", (old, new))},
        // ["name", title_field])`, default "" untuk nilai yang tidak ditemukan.
        if link_meta.truthy("show_title_field_in_link") && title_field != "name" {
            let names = [old_value.clone(), new_value.clone()];
            let rows = env.name_and_field(target, &title_field, &names).await?;
            let (mut old_title, mut new_title) = (Json::from(""), Json::from(""));
            for (name, title) in rows {
                if pyval::py_eq(&name, &old_value) {
                    old_title = title.to_json();
                } else if pyval::py_eq(&name, &new_value) {
                    new_title = title.to_json();
                }
            }
            return Ok(Some(Json::Array(vec![
                Json::String(fieldname.to_owned()),
                old_title,
                new_title,
            ])));
        }
    }
    Ok(Some(Json::Array(vec![
        Json::String(fieldname.to_owned()),
        old_value.to_json(),
        new_value.to_json(),
    ])))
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

/// `Document.save_version()`: pembanding = `_doc_before_save`, atau dokumen `amended_from`
/// (`frappe.get_doc(doctype, amended_from)`) untuk insert amendment. Tanpa pembanding, Version hanya dibuat bila
/// `flags.updater_reference` truthy (`Version.for_insert`). Future ber-box karena insert Version memanggil kembali
/// `save::insert`.
pub fn save_version<'a>(ctx: &'a mut Ctx, st: &'a DocState) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async move {
        let meta = st.meta();
        if !meta.truthy("track_changes") || meta.name == "Version" || st.flags.ignore_version {
            return Ok(());
        }
        let mut amended: Option<Document> = None;
        if st.doc_before_save.is_none()
            && let Some(amended_from) = st.doc.get("amended_from").filter(|v| pyval::truthy(v))
        {
            match load::get_doc_by(ctx, &st.doc.doctype, amended_from, false).await? {
                Some(loaded) => amended = Some(loaded.doc),
                None => {
                    let name = pyval::cstr(amended_from);
                    return Err(load::not_found(ctx, &st.doc.doctype, &name));
                }
            }
        }
        let compare = st.doc_before_save.as_ref().or(amended.as_ref());
        let updater_reference = st
            .flags
            .updater_reference
            .as_ref()
            .filter(|v| karat_core::pystr::truthy(v));
        let mut data = match (compare, updater_reference) {
            (None, None) => return Ok(()),
            (None, Some(reference)) => {
                // `Version.for_insert(doc)`.
                let mut data = Map::new();
                let get = |k: &str| st.doc.get(k).cloned().unwrap_or(Value::Null).to_json();
                data.insert("creation".into(), get("creation"));
                data.insert("updater_reference".into(), reference.clone());
                data.insert("created_by".into(), get("owner"));
                data
            }
            (Some(old), _) => {
                let mut new_formatted = false;
                let diff = {
                    let mut env = CtxEnv::new(ctx).await?;
                    get_diff_noting(
                        &mut env,
                        old,
                        &st.doc,
                        &st.metas,
                        &st.flags,
                        &mut new_formatted,
                    )
                    .await?
                };
                if new_formatted {
                    // `new.get_formatted(...)` dipanggil (key klien `get_formatted` menutupinya, temuan L1a-42).
                    shadow::reach(st, "get_formatted")?;
                }
                match diff {
                    Some(diff) => diff,
                    None => return Ok(()),
                }
            }
        };
        set_impersonator(ctx, &mut data);
        let data = karat_core::json::as_json_compact(&Json::Object(data));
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
    use crate::format::tests::TestEnv;
    use crate::tests::kt_simple_meta;
    use indexmap::IndexMap;
    use karat_core::DocMeta;
    use std::sync::Arc;

    fn doc(doctype: &str, kv: &[(&str, Value)]) -> Document {
        let mut d = Document::new(doctype);
        for (k, v) in kv {
            d.set(*k, v.clone());
        }
        d
    }

    async fn diff_with(
        env: &mut TestEnv,
        metas: &Metas,
        old: &Document,
        new: &Document,
    ) -> Option<String> {
        get_diff(env, old, new, metas, &DocFlags::default())
            .await
            .unwrap()
            .map(|d| karat_core::json::as_json_compact(&Json::Object(d)))
    }

    async fn diff(old: &Document, new: &Document) -> Option<String> {
        let metas = Metas::single(kt_simple_meta());
        diff_with(&mut TestEnv::new(), &metas, old, new).await
    }

    /// Nilai Version nyata dari oracle (document.md §3.4).
    #[tokio::test]
    async fn diff_seperti_oracle() {
        let kt = |kv: &[(&str, Value)]| doc("KT Simple", kv);
        let old = kt(&[
            ("name", Value::from("li6peim4bc")),
            ("docstatus", Value::Int(0)),
            ("qty", Value::Int(0)),
            ("rate", Value::Float(0.0)),
            ("amount", Value::Float(0.0)),
            ("title", Value::from("research-insert-2")),
            ("status", Value::from("Open")),
        ]);
        let new = kt(&[
            ("name", Value::from("li6peim4bc")),
            ("docstatus", Value::Int(0)),
            ("qty", Value::Int(3)),
            ("rate", Value::Int(0)),
            ("amount", Value::Int(0)),
            ("title", Value::from("research-insert-2")),
            ("status", Value::from("Open")),
        ]);
        assert_eq!(
            diff(&old, &new).await.unwrap(),
            r#"{"added":[],"changed":[["qty",0,"3"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        );

        let old = kt(&[
            ("title", Value::from("research-insert-1")),
            ("qty", Value::Int(5)),
            ("rate", Value::Float(12.345678)),
            ("amount", Value::Float(0.0)),
            ("status", Value::from("Open")),
            ("posting_date", Value::Null),
            ("user", Value::Null),
            ("notes", Value::Null),
        ]);
        let new = kt(&[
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
            diff(&old, &new).await.unwrap(),
            r#"{"added":[],"changed":[["title","research-insert-1","research-insert-1b"],["rate","Rp 12,35","Rp 1.000,50"],["status","Open","Closed"],["posting_date",null,"07-12-2026"],["user","","Administrator"],["notes",null,"<p>halo dunia</p>"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        );

        let old = kt(&[
            ("qty", Value::Int(5)),
            ("rate", Value::Float(1000.5)),
            ("amount", Value::Float(0.0)),
        ]);
        let new = kt(&[
            ("qty", Value::from("7")),
            ("rate", Value::Float(1.1234567891234)),
            ("amount", Value::Int(42)),
        ]);
        assert_eq!(
            diff(&old, &new).await.unwrap(),
            r#"{"added":[],"changed":[["qty","5","7"],["rate","Rp 1.000,50","Rp 1,12"],["amount",0.0,"Rp 42,00"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        );
    }

    #[tokio::test]
    async fn tanpa_perubahan_tidak_ada_version() {
        let old = doc(
            "KT Simple",
            &[("qty", Value::Int(5)), ("amount", Value::Float(0.0))],
        );
        let new = doc(
            "KT Simple",
            &[("qty", Value::from("5")), ("amount", Value::Int(0))],
        );
        assert_eq!(diff(&old, &new).await, None);
    }

    fn field(fieldname: &str, fieldtype: &str, options: &str) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from(fieldname));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        if !options.is_empty() {
            v.insert("options".into(), Value::from(options));
        }
        MetaRow::new("DocField", v)
    }

    fn parent_child_metas() -> Metas {
        let mut parent = DocMeta::new("KT P");
        parent.fields = vec![
            field("title", "Data", ""),
            field("amended_from", "Link", "KT P"),
            field("items", "Table", "KT C"),
        ];
        let mut child = DocMeta::new("KT C");
        child.set_attr("istable", Value::Int(1));
        child.fields = vec![field("item", "Data", ""), field("qty", "Int", "")];
        let mut metas = Metas::single(parent);
        metas.set_meta(Arc::new(child));
        metas
    }

    fn row(name: &str, item: &str, qty: i64, extra: &[(&str, Value)]) -> Document {
        let mut d = doc(
            "KT C",
            &[
                ("name", Value::from(name)),
                ("item", Value::from(item)),
                ("qty", Value::Int(qty)),
            ],
        );
        for (k, v) in extra {
            d.set(*k, v.clone());
        }
        d
    }

    /// Diff child: baris cocok lewat `name`, `row_changed` = (fieldname, indeks baru, nama, changed), baris baru
    /// `added`, baris lama yang tidak ditemukan `removed`.
    #[tokio::test]
    async fn diff_child_table() {
        let metas = parent_child_metas();
        let mut old = doc(
            "KT P",
            &[("name", Value::from("p1")), ("docstatus", Value::Int(0))],
        );
        old.children.insert(
            "items".into(),
            vec![row("r1", "a", 1, &[]), row("r2", "b", 2, &[])],
        );
        let mut new = old.clone();
        new.children.insert(
            "items".into(),
            vec![row("r2", "b", 5, &[]), row("r3", "c", 3, &[])],
        );
        let got = diff_with(&mut TestEnv::new(), &metas, &old, &new)
            .await
            .unwrap();
        assert_eq!(
            got,
            concat!(
                r#"{"added":[["items",{"creation":null,"docstatus":null,"doctype":"KT C","idx":null,"item":"c","#,
                r#""modified":null,"modified_by":null,"name":"r3","owner":null,"parent":null,"parentfield":null,"#,
                r#""parenttype":null,"qty":3}]],"changed":[],"data_import":null,"removed":[["items",{"creation":null,"#,
                r#""docstatus":null,"doctype":"KT C","idx":null,"item":"a","modified":null,"modified_by":null,"#,
                r#""name":"r1","owner":null,"parent":null,"parentfield":null,"parenttype":null,"qty":1}]],"#,
                r#""row_changed":[["items",0,"r2",[["qty","2","5"]]]],"updater_reference":null}"#
            )
        );
    }

    /// Amendment: baris baru dicocokkan lewat `_amended_from` bila `amended_from == old.name`.
    #[tokio::test]
    async fn diff_amendment_lewat_amended_from_baris() {
        let metas = parent_child_metas();
        let mut old = doc(
            "KT P",
            &[("name", Value::from("p1")), ("docstatus", Value::Int(2))],
        );
        old.children
            .insert("items".into(), vec![row("r1", "a", 1, &[])]);
        let mut new = doc(
            "KT P",
            &[
                ("name", Value::from("p1-1")),
                ("docstatus", Value::Int(0)),
                ("amended_from", Value::from("p1")),
            ],
        );
        new.children.insert(
            "items".into(),
            vec![row("r9", "a", 4, &[("_amended_from", Value::from("r1"))])],
        );
        let got = diff_with(&mut TestEnv::new(), &metas, &old, &new)
            .await
            .unwrap();
        assert_eq!(
            got,
            r#"{"added":[],"changed":[["amended_from","","p1"],["name","p1","p1-1"],["docstatus",2,0]],"data_import":null,"removed":[],"row_changed":[["items",0,"r9",[["qty","1","4"]]]],"updater_reference":null}"#
        );
    }
}

/// Controller sempit `Version` (M5 S19, status `Internal(InternalInsert, Load)`): `onload` (`version.py:Version.onload`
/// 78-99) membuat `html_diffs` hanya untuk perubahan yang lama dan barunya tidak kosong dan salah satunya memuat baris
/// baru atau lebih dari 80 karakter (`_should_generate_html_diff`); selain itu no-op. Cabang `html_diffs`
/// (`difflib.HtmlDiff.make_table`) belum di-port.
#[derive(Debug, Default, Clone, Copy)]
pub struct VersionOnload;

/// Pemakaian `Version`: insert internal (`save_version`) dan muat `getdoc` (`onload`).
pub const VERSION_USES: &[crate::controller::Use] = &[
    crate::controller::Use::InternalInsert,
    crate::controller::Use::Load,
];

/// Event yang diklaim [`VersionOnload`] (manifest Version: hanya `onload`).
pub const VERSION_EVENTS: &[crate::controller::Event] = &[crate::controller::Event::Onload];

/// `_as_string(value)` (`cstr` atau `""` untuk None) bila panjang dan baris barunya bisa dihitung tanpa `repr`.
fn as_string(v: &Json) -> Option<String> {
    match v {
        Json::Null => Some(String::new()),
        Json::String(s) => Some(s.clone()),
        Json::Bool(true) => Some("True".to_owned()),
        Json::Bool(false) => Some("False".to_owned()),
        Json::Number(_) => Some(pyval::cstr(&pyval::from_json(v))),
        Json::Array(_) | Json::Object(_) => None,
    }
}

/// `_should_generate_html_diff(old_str, new_str)`.
fn should_generate_html_diff(old: &str, new: &str) -> bool {
    !old.is_empty()
        && !new.is_empty()
        && (old.contains('\n')
            || new.contains('\n')
            || old.chars().count() > 80
            || new.chars().count() > 80)
}

/// Badan `Version.onload` untuk nilai `data`: `Ok(())` bila no-op (tanpa `data`, tanpa `changed`, atau tidak ada item
/// yang butuh diff HTML), `Err(alasan)` bila upstream membuat `html_diffs` atau gagal di Python (JSON tidak sah,
/// bentuk bukan dict/list).
pub fn onload_is_noop(data: &Value) -> Result<(), &'static str> {
    if !pyval::truthy(data) {
        return Ok(());
    }
    let Value::Str(text) = data else {
        return Err("data bukan str");
    };
    let Ok(parsed) = serde_json::from_str::<Json>(text) else {
        return Err("data bukan JSON sah");
    };
    let Json::Object(obj) = parsed else {
        return Err("data bukan dict");
    };
    let changed = match obj.get("changed") {
        None => return Ok(()),
        Some(c) if !karat_core::pystr::truthy(c) => return Ok(()),
        Some(Json::Array(items)) => items,
        Some(_) => return Err("changed bukan list"),
    };
    for item in changed {
        let Json::Array(parts) = item else {
            return Err("item changed bukan list");
        };
        if parts.len() < 3 {
            continue;
        }
        let (Some(old), Some(new)) = (as_string(&parts[1]), as_string(&parts[2])) else {
            return Err("nilai changed list/dict (repr)");
        };
        if should_generate_html_diff(&old, &new) {
            return Err("html_diffs");
        }
    }
    Ok(())
}

impl crate::controller::DocController for VersionOnload {
    fn events(&self) -> &'static [crate::controller::Event] {
        VERSION_EVENTS
    }

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: crate::controller::Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != crate::controller::Event::Onload {
                return Err(karat_core::FrappeError::internal(format!(
                    "VersionOnload tidak mengklaim {}",
                    ev.as_str()
                )));
            }
            let data = st.doc.get("data").cloned().unwrap_or(Value::Null);
            if let Err(why) = onload_is_noop(&data) {
                // STUB S-DOC-12: `Version.onload` yang membuat `html_diffs` (`difflib.HtmlDiff.make_table`) atau gagal
                // di Python (bentuk `data` di luar dict/list).
                return Err(karat_core::FrappeError::not_implemented(format!(
                    "Version.onload ({why})"
                )));
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod onload_tests {
    use super::*;

    #[test]
    fn onload_noop_dan_html_diff() {
        let s = |t: &str| Value::from(t);
        assert!(onload_is_noop(&Value::Null).is_ok());
        assert!(onload_is_noop(&s("")).is_ok());
        assert!(onload_is_noop(&s("{\"added\": []}")).is_ok());
        assert!(onload_is_noop(&s("{\"changed\": []}")).is_ok());
        assert!(onload_is_noop(&s("{\"changed\": [[\"title\", \"a\", \"b\"], [\"x\"]]}")).is_ok());
        // Kosong di salah satu sisi: tanpa diff walau panjang.
        let long = "x".repeat(81);
        assert!(
            onload_is_noop(&s(&format!("{{\"changed\": [[\"t\", \"\", \"{long}\"]]}}"))).is_ok()
        );
        assert!(
            onload_is_noop(&s(&format!("{{\"changed\": [[\"t\", null, \"{long}\"]]}}"))).is_ok()
        );
        assert_eq!(
            onload_is_noop(&s(&format!(
                "{{\"changed\": [[\"t\", \"a\", \"{long}\"]]}}"
            ))),
            Err("html_diffs")
        );
        assert_eq!(
            onload_is_noop(&s("{\"changed\": [[\"t\", \"a\\nb\", \"c\"]]}")),
            Err("html_diffs")
        );
        // 80 karakter tepat: tanpa diff.
        let eighty = "y".repeat(80);
        assert!(
            onload_is_noop(&s(&format!(
                "{{\"changed\": [[\"t\", \"a\", \"{eighty}\"]]}}"
            )))
            .is_ok()
        );
        assert!(onload_is_noop(&s("{\"changed\": [[\"t\", 1, 2.5]]}")).is_ok());
        assert!(onload_is_noop(&s("[1]")).is_err());
        assert!(onload_is_noop(&s("bukan json")).is_err());
    }
}
