//! Permission Log umum (M5-D1 c, M5-D12, plan S7; dipindah dari `report.rs` M4 S9):
//! `core/doctype/permission_log/permission_log.py` (`make_perm_log` 34-40, `insert_perm_log` 43-68, `get_changes`
//! 71-95, `get_changes_diff` 98-121, `get_filtered_changes` 124-150).
//!
//! Handler `doc_events["*"]` `make_perm_log` (`on_update`, `after_delete`; `crates/karat-doc/src/doc_events.rs`)
//! memanggil [`make_perm_log`]: kelas controller Rust ([`crate::controller::controller_of`]) menjawab
//! `get_permission_log_options(event)` lewat [`crate::controller::DocController::perm_log_options`] (`None` = kelas tanpa method itu
//! atau `self._no_perm_log = True`), lalu [`insert_perm_log`] dengan `doc.get_doc_before_save()`. Kelas inti yang
//! punya method itu tetapi belum punya controller Rust tetap D-4 di `doc_events.rs` (S-DOC-12). Controller yang
//! di-port untuk kelas ber-`get_permission_log_options` (manifest `perm_log`) wajib meng-override
//! `perm_log_options` (Report, Custom DocPerm, User Permission, User, Role Profile, Module Profile, Custom Role,
//! Custom Field, Property Setter, Page, DocType).

use crate::DocState;
use crate::controller::Event;
use crate::serialize::{AsDict, PRIVATE_PROPERTIES, ValidDict, as_dict, get_valid_dict};
use crate::{Metas, db, dispatch};
use indexmap::IndexMap;
use karat_core::model::{CHILD_TABLE_FIELDS, DEFAULT_FIELDS};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

pub use crate::controller::PermLogOptions;

/// `permission_log.py:make_perm_log(doc, method)`: `hasattr(doc, "get_permission_log_options")` = kelas controller
/// Rust dengan [`crate::controller::DocController::perm_log_options`] `Some`; `getattr(doc, "_no_perm_log", False)` (atribut dokumen,
/// juga key klien di `__dict__`) melewati log. `Ok(false)` bila tidak ada kelas controller Rust (pemanggil memutuskan
/// no-op atau D-4 menurut manifest).
pub async fn make_perm_log(ctx: &mut Ctx, st: &DocState, ev: Event) -> FrappeResult<bool> {
    let Some(controller) = crate::controller::controller_of(&st.metas.parent) else {
        return Ok(false);
    };
    let Some(opts) = controller.perm_log_options(st, ev) else {
        return Ok(true);
    };
    if dispatch::doc_flag(st, "_no_perm_log") {
        return Ok(true);
    }
    insert_perm_log(ctx, st, st.doc_before_save.as_ref(), &opts).await?;
    Ok(true)
}

/// `permission_log.py:insert_perm_log(doc, doc_before_save, for_doctype, for_document, fields)`: status `Updated`
/// bila ada dokumen lama, `Added` saat insert (`doc.flags.in_insert`), selain itu `Removed`; tanpa perubahan tidak
/// menulis; Permission Log disisipkan `db_insert` (tanpa lifecycle) dengan `reference_type = for_doctype and
/// doc.doctype`, `reference = for_document and doc.name`, `for_doctype = for_doctype or doc.doctype`, `for_document
/// = for_document or doc.name`, `changes = frappe.as_json({"from": .., "to": ..}, indent=0)`.
pub async fn insert_perm_log(
    ctx: &mut Ctx,
    st: &DocState,
    before: Option<&Document>,
    opts: &PermLogOptions,
) -> FrappeResult<()> {
    let (current, previous) = get_changes(st, before, opts.fields)?;
    if previous.is_empty() && current.is_empty() {
        return Ok(());
    }
    let status = if before.is_some() {
        "Updated"
    } else if st.flags.in_insert {
        "Added"
    } else {
        "Removed"
    };
    let mut payload = Map::new();
    payload.insert("from".to_owned(), Json::Object(previous));
    payload.insert("to".to_owned(), Json::Object(current));
    let changes = as_json_indent0(&Json::Object(payload));
    let user = Value::from(ctx.user.as_str());
    let doctype = Value::from(st.doc.doctype.as_str());
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    // `x and y` / `x or y` Python atas `str | None`.
    let and = |x: Option<&str>, y: &Value| match x {
        None => Value::Null,
        Some("") => Value::from(""),
        Some(_) => y.clone(),
    };
    let or = |x: Option<&str>, y: &Value| match x {
        None | Some("") => y.clone(),
        Some(v) => Value::from(v),
    };
    let mut values = IndexMap::new();
    values.insert("owner".to_owned(), user.clone());
    values.insert("changed_by".to_owned(), user);
    values.insert("reference_type".to_owned(), and(opts.for_doctype, &doctype));
    values.insert(
        "reference".to_owned(),
        and(opts.for_document.as_deref(), &name),
    );
    values.insert("for_doctype".to_owned(), or(opts.for_doctype, &doctype));
    values.insert(
        "for_document".to_owned(),
        or(opts.for_document.as_deref(), &name),
    );
    values.insert("status".to_owned(), Value::from(status));
    values.insert("changes".to_owned(), Value::Str(changes));
    let mut log = DocState::from_values(ctx, "Permission Log", values).await?;
    let meta = log.metas.parent.clone();
    // `db_insert` -> `naming.set_new_name(doc)`: `before_naming`, `autoname`, lalu hash.
    dispatch::run_method(ctx, &mut log, Event::BeforeNaming).await?;
    dispatch::run_method(ctx, &mut log, Event::Autoname).await?;
    db::db_insert(ctx, &mut log.doc, &meta).await
}

/// `frappe.as_json(obj, indent=0)`: keluaran `indent=1` tanpa spasi indentasi. Aman karena `ensure_ascii` menulis
/// baris baru di dalam string sebagai `\n`, jadi setiap awal baris adalah indentasi encoder.
pub fn as_json_indent0(v: &Json) -> String {
    karat_core::json::as_json(v)
        .split('\n')
        .map(|line| line.trim_start_matches(' '))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `permission_log.py:get_changes(doc, doc_before_save, fields)`: `(current, previous)`.
fn get_changes(
    st: &DocState,
    before: Option<&Document>,
    fields: Option<&[&str]>,
) -> FrappeResult<(Map<String, Json>, Map<String, Json>)> {
    let current = filtered_changes(&st.doc, &st.metas, fields)?;
    let Some(before) = before else {
        let empty: Map<String, Json> = current
            .keys()
            .map(|k| (k.clone(), Json::String(String::new())))
            .collect();
        return Ok(if st.flags.in_insert {
            (current, empty)
        } else {
            (empty, current)
        });
    };
    let previous = filtered_changes(before, &st.metas, fields)?;
    get_changes_diff(current, &previous)
}

/// `doc.as_dict(no_default_fields=True, no_child_table_fields=True, no_private_properties=True)` lalu
/// `get_filtered_changes(changes, fields)`: `fields` berupa nama field (filter dict child, mis. `DocType`, tidak
/// dipakai controller yang di-port); `None` = semua key `as_dict` itu. Nilai field data = hasil `get_valid_dict`
/// (koersi fieldtype); field default/child (dibuang `as_dict`) = None; field Table = baris child.
fn filtered_changes(
    doc: &Document,
    metas: &Metas,
    fields: Option<&[&str]>,
) -> FrappeResult<Map<String, Json>> {
    let meta = metas.meta_of(&doc.doctype)?;
    let is_table = |f: &str| {
        meta.get_field(f)
            .is_some_and(|df| karat_core::model::TABLE_FIELDS.contains(&df.fieldtype()))
    };
    let dropped = |f: &str| DEFAULT_FIELDS.contains(&f) || CHILD_TABLE_FIELDS.contains(&f);
    let valid = get_valid_dict(doc, meta, ValidDict::default())?;
    let rows_of = |f: &str| -> FrappeResult<Json> {
        let mut rows = Vec::new();
        for row in doc.children.get(f).map_or(&[][..], Vec::as_slice) {
            rows.push(Json::Object(child_row_dict(row, metas)?));
        }
        Ok(Json::Array(rows))
    };
    let mut out = Map::new();
    match fields {
        Some(fields) => {
            for &f in fields {
                let value = if is_table(f) {
                    rows_of(f)?
                } else if dropped(f) {
                    Json::Null
                } else {
                    valid.get(f).map_or(Json::Null, Value::to_json)
                };
                out.insert(f.to_owned(), value);
            }
        }
        None => {
            // `as_dict(...)` penuh (child virtual tanpa nilai: D-4 S-DOC-16 di serializer), lalu buang key default,
            // key child, dan properti privat di induk dan setiap baris.
            let strip = |m: &mut Map<String, Json>| {
                for k in DEFAULT_FIELDS
                    .iter()
                    .chain(CHILD_TABLE_FIELDS.iter())
                    .chain(PRIVATE_PROPERTIES.iter())
                {
                    m.shift_remove(*k);
                }
            };
            let mut full = as_dict(doc, metas, AsDict::default())?;
            strip(&mut full);
            for value in full.values_mut() {
                if let Json::Array(rows) = value {
                    for row in rows.iter_mut() {
                        if let Json::Object(m) = row {
                            strip(m);
                        }
                    }
                }
            }
            out = full;
        }
    }
    Ok(out)
}

/// `child.as_dict(no_default_fields=True, no_child_table_fields=True, no_private_properties=True)` (`as_dict`
/// meneruskan ketiga flag ke baris child, `model/document.py:as_dict` 2771-2779).
fn child_row_dict(row: &Document, metas: &Metas) -> FrappeResult<Map<String, Json>> {
    let mut d = as_dict(row, metas, AsDict::default())?;
    for k in DEFAULT_FIELDS
        .iter()
        .chain(CHILD_TABLE_FIELDS.iter())
        .chain(PRIVATE_PROPERTIES.iter())
    {
        d.shift_remove(*k);
    }
    Ok(d)
}

/// Kunci pembanding `frozenset(row.items())` (urutan key tidak berpengaruh).
fn row_key(row: &Json) -> FrappeResult<Vec<(String, String)>> {
    let Json::Object(m) = row else {
        return Ok(vec![(String::new(), row.to_string())]);
    };
    let mut key = Vec::with_capacity(m.len());
    for (k, v) in m {
        if let Json::Array(_) | Json::Object(_) = v {
            let t = if v.is_array() { "list" } else { "dict" };
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("unhashable type: '{t}'"),
            ));
        }
        key.push((k.clone(), v.to_string()));
    }
    key.sort();
    Ok(key)
}

/// Baris `rows` yang kuncinya tidak ada di `other` (selisih himpunan; baris ganda satu kali, urutan kemunculan.
/// Upstream mengiterasi `set` sehingga urutan beberapa baris bergantung hash seed proses).
fn rows_minus(rows: &[Json], other: &[Json]) -> FrappeResult<Vec<Json>> {
    let other_keys = other
        .iter()
        .map(row_key)
        .collect::<FrappeResult<Vec<_>>>()?;
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for row in rows {
        let key = row_key(row)?;
        if other_keys.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(row.clone());
    }
    Ok(out)
}

/// `permission_log.py:get_changes_diff(current_changes, previous_changes)`.
fn get_changes_diff(
    current: Map<String, Json>,
    previous: &Map<String, Json>,
) -> FrappeResult<(Map<String, Json>, Map<String, Json>)> {
    let mut current_values = Map::new();
    let mut previous_values = Map::new();
    for (k, mut current_val) in current {
        if let Json::Array(cur_rows) = &current_val {
            let prev_rows = match previous.get(&k) {
                Some(Json::Array(p)) => p.clone(),
                other => {
                    return Err(FrappeError::new(
                        ExcType::TypeError,
                        format!(
                            "'{}' object is not iterable",
                            other.map_or("NoneType", json_type_name)
                        ),
                    ));
                }
            };
            let added = rows_minus(cur_rows, &prev_rows)?;
            let removed = rows_minus(&prev_rows, cur_rows)?;
            if added.is_empty() && removed.is_empty() {
                continue;
            }
            previous_values.insert(k.clone(), Json::Array(removed));
            current_val = Json::Array(added);
        } else if previous.get(&k) == Some(&current_val) {
            continue;
        }
        if !previous_values.contains_key(&k) {
            let prev = previous
                .get(&k)
                .cloned()
                .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{k}'")))?;
            previous_values.insert(k.clone(), prev);
        }
        current_values.insert(k, current_val);
    }
    Ok((current_values, previous_values))
}

/// Nama tipe Python nilai JSON.
fn json_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Json) -> Map<String, Json> {
        match v {
            Json::Object(m) => m,
            _ => Map::new(),
        }
    }

    /// Bentuk `changes` oracle (`frappe.as_json(..., indent=0)`, bench console 12 Des 2026).
    #[test]
    fn as_json_indent0_seperti_oracle() {
        let v = json!({"to": {"roles": [{"role": "System Manager"}, {"role": "KT User"}]}, "from": {"roles": ""}});
        assert_eq!(
            as_json_indent0(&v),
            "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n},\n{\n\"role\": \"KT User\"\n}\n]\n}\n}"
        );
        assert_eq!(
            as_json_indent0(&json!({"from": {"roles": ""}, "to": {"roles": []}})),
            "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": []\n}\n}"
        );
        // Spasi di dalam string dan karakter non-ASCII tidak tersentuh.
        assert_eq!(
            as_json_indent0(&json!({"a": "  x\ny é"})),
            "{\n\"a\": \"  x\\ny \\u00e9\"\n}"
        );
    }

    #[test]
    fn selisih_roles_seperti_get_changes_diff() {
        let cur = obj(json!({"roles": [{"role": "A"}, {"role": "B"}]}));
        let prev = obj(json!({"roles": [{"role": "B"}, {"role": "A"}]}));
        let (c, p) = get_changes_diff(cur, &prev).unwrap_or_default();
        assert!(c.is_empty() && p.is_empty());
        let cur = obj(json!({"roles": [{"role": "A"}, {"role": "C"}]}));
        let prev = obj(json!({"roles": [{"role": "A"}, {"role": "B"}]}));
        let (c, p) = get_changes_diff(cur, &prev).unwrap_or_default();
        assert_eq!(Json::Object(c), json!({"roles": [{"role": "C"}]}));
        assert_eq!(Json::Object(p), json!({"roles": [{"role": "B"}]}));
        // Field bukan tabel: sama -> dilewati; beda -> nilai lama apa adanya.
        let (c, p) =
            get_changes_diff(obj(json!({"x": 1})), &obj(json!({"x": 2}))).unwrap_or_default();
        assert_eq!(
            (Json::Object(c), Json::Object(p)),
            (json!({"x": 1}), json!({"x": 2}))
        );
        let (c, p) =
            get_changes_diff(obj(json!({"x": 1})), &obj(json!({"x": 1}))).unwrap_or_default();
        assert!(c.is_empty() && p.is_empty());
        // Nilai list di dalam baris: TypeError unhashable seperti frozenset.
        let err = get_changes_diff(obj(json!({"r": [{"a": [1]}]})), &obj(json!({"r": []})))
            .err()
            .map(|e| e.message);
        assert_eq!(err.as_deref(), Some("unhashable type: 'list'"));
    }

    #[test]
    fn baris_ganda_satu_kali() {
        let rows = vec![
            json!({"role": "A"}),
            json!({"role": "A"}),
            json!({"role": "B"}),
        ];
        let out = rows_minus(&rows, &[json!({"role": "B"})]).unwrap_or_default();
        assert_eq!(out, vec![json!({"role": "A"})]);
    }

    /// Ctx Administrator atas DB pribadi (`KARAT_TEST_SITES`); None = dilewati.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    /// `insert_perm_log` umum dengan `for_doctype`/`for_document` (bentuk `CustomDocPerm.get_permission_log_options`:
    /// `{"for_doctype": "DocType", "for_document": self.parent}`) dan `fields=None` (semua key `as_dict` tanpa field
    /// default, field child, dan properti privat): `reference_type`/`reference` dari `x and y`, `for_*` dari `x or y`.
    /// Transaksi di-rollback.
    #[tokio::test]
    async fn insert_perm_log_for_doctype_semua_field() {
        let Some(mut ctx) = db_ctx().await else {
            return;
        };
        let mut values = IndexMap::new();
        values.insert("name".to_owned(), Value::from("s7-cdp-1"));
        values.insert("parent".to_owned(), Value::from("KT Simple"));
        values.insert("role".to_owned(), Value::from("KT User"));
        values.insert("permlevel".to_owned(), Value::Int(0));
        values.insert("read".to_owned(), Value::Int(1));
        let mut st = DocState::from_values(&mut ctx, "Custom DocPerm", values)
            .await
            .unwrap();
        st.flags.in_insert = true;
        let opts = PermLogOptions {
            for_doctype: Some("DocType"),
            for_document: Some("KT Simple".into()),
            fields: None,
        };
        insert_perm_log(&mut ctx, &st, None, &opts).await.unwrap();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `reference_type`, `reference`, `for_doctype`, `for_document`, `status`, `changes`, `owner`, `changed_by` FROM `tabPermission Log` WHERE `reference` = 's7-cdp-1'",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        let s = |k: &str| r.get(k).map(crate::pyval::cstr).unwrap_or_default();
        assert_eq!(s("reference_type"), "Custom DocPerm");
        assert_eq!(s("for_doctype"), "DocType");
        assert_eq!(s("for_document"), "KT Simple");
        assert_eq!(s("status"), "Added");
        assert_eq!(s("changed_by"), "Administrator");
        let changes: Json = serde_json::from_str(&s("changes")).unwrap();
        let to = changes["to"].as_object().unwrap();
        assert_eq!(to["role"], json!("KT User"));
        assert_eq!(to["read"], json!(1));
        assert_eq!(to["write"], json!(0));
        for k in [
            "name",
            "doctype",
            "parent",
            "parentfield",
            "owner",
            "__islocal",
        ] {
            assert!(!to.contains_key(k), "{k}");
        }
        assert_eq!(changes["from"]["role"], json!(""));
        // Tanpa perubahan: tidak menulis; tanpa for_*: reference None, for_* dari dokumen.
        st.flags.in_insert = false;
        let before = st.doc.clone();
        insert_perm_log(&mut ctx, &st, Some(&before), &opts)
            .await
            .unwrap();
        st.doc.set("write", Value::Int(1));
        insert_perm_log(&mut ctx, &st, Some(&before), &PermLogOptions::default())
            .await
            .unwrap();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `reference_type`, `reference`, `for_doctype`, `status`, `changes` FROM `tabPermission Log` WHERE `for_document` = 's7-cdp-1'",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("reference_type"), Some(&Value::Null));
        assert_eq!(
            rows[0].get("for_doctype"),
            Some(&Value::from("Custom DocPerm"))
        );
        assert_eq!(rows[0].get("status"), Some(&Value::from("Updated")));
        let changes: Json =
            serde_json::from_str(&crate::pyval::cstr(rows[0].get("changes").unwrap())).unwrap();
        assert_eq!(changes, json!({"from": {"write": 0}, "to": {"write": 1}}));
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
