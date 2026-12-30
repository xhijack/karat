//! General Permission Log (M5-D1 c, M5-D12, plan S7; moved from `report.rs` of M4 S9):
//! `core/doctype/permission_log/permission_log.py` (`make_perm_log` 34-40, `insert_perm_log` 43-68, `get_changes`
//! 71-95, `get_changes_diff` 98-121, `get_filtered_changes` 124-150).
//!
//! The `doc_events["*"]` handler `make_perm_log` (`on_update`, `after_delete`; `crates/karat-doc/src/doc_events.rs`)
//! calls [`make_perm_log`]: the Rust controller class ([`crate::controller::controller_of`]) answers
//! `get_permission_log_options(event)` through [`crate::controller::DocController::perm_log_options`] (`None` = a class
//! without that method or `self._no_perm_log = True`), then [`insert_perm_log`] with `doc.get_doc_before_save()`. Core
//! classes that have that method but no Rust controller yet stay D-4 in `doc_events.rs` (S-DOC-12). A ported controller
//! for a class with `get_permission_log_options` (manifest `perm_log`) must override `perm_log_options` (Report, Custom
//! DocPerm, User Permission, User, Role Profile, Module Profile, Custom Role, Custom Field, Property Setter, Page,
//! DocType).

use crate::DocState;
use crate::controller::Event;
use crate::serialize::{AsDict, PRIVATE_PROPERTIES, ValidDict, as_dict, get_valid_dict};
use crate::{Metas, db, dispatch};
use indexmap::IndexMap;
use karat_core::model::{CHILD_TABLE_FIELDS, DEFAULT_FIELDS};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

pub use crate::controller::PermLogOptions;

/// `permission_log.py:make_perm_log(doc, method)`: `hasattr(doc, "get_permission_log_options")` = a Rust controller
/// class with [`crate::controller::DocController::perm_log_options`] `Some`; `getattr(doc, "_no_perm_log", False)` (a
/// document attribute, also a client key in `__dict__`) skips the log. `Ok(false)` when there is no Rust controller
/// class (the caller decides between no-op and D-4 according to the manifest).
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

/// `permission_log.py:insert_perm_log(doc, doc_before_save, for_doctype, for_document, fields)`: status `Updated` when
/// there is an old document, `Added` on insert (`doc.flags.in_insert`), otherwise `Removed`; without changes nothing is
/// written; the Permission Log is inserted with `db_insert` (no lifecycle) with
/// `reference_type = for_doctype and doc.doctype`, `reference = for_document and doc.name`,
/// `for_doctype = for_doctype or doc.doctype`, `for_document = for_document or doc.name`,
/// `changes = frappe.as_json({"from": .., "to": ..}, indent=0)`.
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
    // Python `x and y` / `x or y` on `str | None`.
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
    // `db_insert` -> `naming.set_new_name(doc)`: `before_naming`, `autoname`, then the hash.
    dispatch::run_method(ctx, &mut log, Event::BeforeNaming).await?;
    dispatch::run_method(ctx, &mut log, Event::Autoname).await?;
    db::db_insert(ctx, &mut log.doc, &meta).await
}

/// `frappe.as_json(obj, indent=0)`: the output of `indent=1` without the indentation spaces. Safe because
/// `ensure_ascii` writes a newline inside a string as `\n`, so every start of a line is the encoder's indentation.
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

/// `doc.as_dict(no_default_fields=True, no_child_table_fields=True, no_private_properties=True)`, then
/// `get_filtered_changes(changes, fields)`: `fields` are field names, or `"<table>:<column>,<column>"` for upstream's
/// child dict filter `{"<table>": ("<column>", ...)}` (only `DocType`; `:` is not valid in a fieldname, so the two
/// cannot be confused); `None` = all keys of that `as_dict`. The value of a data field = the result of `get_valid_dict`
/// (fieldtype coercion); a default/child field (dropped by `as_dict`) = None; a Table field = its child rows.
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
                if let Some((table, columns)) = f.split_once(':') {
                    let rows = filter_child_docs(rows_of(table)?, columns)?;
                    out.insert(table.to_owned(), rows);
                    continue;
                }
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
            // The full `as_dict(...)` (a virtual child without a value: D-4 S-DOC-16 in the serializer), then drop the
            // default keys, the child keys, and the private properties in the parent and in every row.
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
/// passes the three flags on to the child rows, `model/document.py:as_dict` 2771-2779).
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

/// `get_filtered_changes.filter_child_docs(child_docs, filter_keys)`: every row only holds `columns` (comma separated),
/// in the order of `columns`; a column that is not in the row -> `KeyError`.
fn filter_child_docs(rows: Json, columns: &str) -> FrappeResult<Json> {
    let Json::Array(rows) = rows else {
        return Ok(rows);
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut kept = Map::new();
        for column in columns.split(',') {
            let value = row
                .get(column)
                .cloned()
                .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{column}'")))?;
            kept.insert(column.to_owned(), value);
        }
        out.push(Json::Object(kept));
    }
    Ok(Json::Array(out))
}

/// Comparison key `frozenset(row.items())` (key order has no effect).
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

/// The `rows` whose key is not in `other` (set difference; a duplicate row once, in order of appearance.
/// Upstream iterates a `set`, so the order of several rows depends on the hash seed of the process).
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

/// Python type name of a JSON value.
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

    /// Oracle shape of `changes` (`frappe.as_json(..., indent=0)`, bench console 12 Dec 2026).
    #[test]
    fn as_json_indent0_like_oracle() {
        let v = json!({"to": {"roles": [{"role": "System Manager"}, {"role": "KT User"}]}, "from": {"roles": ""}});
        assert_eq!(
            as_json_indent0(&v),
            "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n},\n{\n\"role\": \"KT User\"\n}\n]\n}\n}"
        );
        assert_eq!(
            as_json_indent0(&json!({"from": {"roles": ""}, "to": {"roles": []}})),
            "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": []\n}\n}"
        );
        // Spaces inside a string and non-ASCII characters are untouched.
        assert_eq!(
            as_json_indent0(&json!({"a": "  x\ny é"})),
            "{\n\"a\": \"  x\\ny \\u00e9\"\n}"
        );
    }

    #[test]
    fn roles_difference_like_get_changes_diff() {
        let cur = obj(json!({"roles": [{"role": "A"}, {"role": "B"}]}));
        let prev = obj(json!({"roles": [{"role": "B"}, {"role": "A"}]}));
        let (c, p) = get_changes_diff(cur, &prev).unwrap_or_default();
        assert!(c.is_empty() && p.is_empty());
        let cur = obj(json!({"roles": [{"role": "A"}, {"role": "C"}]}));
        let prev = obj(json!({"roles": [{"role": "A"}, {"role": "B"}]}));
        let (c, p) = get_changes_diff(cur, &prev).unwrap_or_default();
        assert_eq!(Json::Object(c), json!({"roles": [{"role": "C"}]}));
        assert_eq!(Json::Object(p), json!({"roles": [{"role": "B"}]}));
        // A field that is not a table: equal -> skipped; different -> the old value as is.
        let (c, p) =
            get_changes_diff(obj(json!({"x": 1})), &obj(json!({"x": 2}))).unwrap_or_default();
        assert_eq!(
            (Json::Object(c), Json::Object(p)),
            (json!({"x": 1}), json!({"x": 2}))
        );
        let (c, p) =
            get_changes_diff(obj(json!({"x": 1})), &obj(json!({"x": 1}))).unwrap_or_default();
        assert!(c.is_empty() && p.is_empty());
        // A list value inside a row: TypeError unhashable, like frozenset.
        let err = get_changes_diff(obj(json!({"r": [{"a": [1]}]})), &obj(json!({"r": []})))
            .err()
            .map(|e| e.message);
        assert_eq!(err.as_deref(), Some("unhashable type: 'list'"));
    }

    fn meta(name: &str, fields: &[(&str, &str, &str)]) -> karat_core::DocMeta {
        let mut m = karat_core::DocMeta::new(name);
        for (fieldname, fieldtype, options) in fields {
            let mut df = IndexMap::new();
            df.insert("fieldname".to_owned(), Value::from(*fieldname));
            df.insert("fieldtype".to_owned(), Value::from(*fieldtype));
            df.insert("options".to_owned(), Value::from(*options));
            m.fields.push(karat_core::MetaRow::new("DocField", df));
        }
        m
    }

    /// A parent with the tables `baris` and `lain`; `rows` = (label, permlevel, code) of the `baris` rows.
    fn parent(rows: &[(&str, i64, &str)]) -> DocState {
        let mut metas = Metas::single(meta(
            "S9 Induk",
            &[
                ("judul", "Data", ""),
                ("baris", "Table", "S9 Baris"),
                ("lain", "Table", "S9 Baris"),
            ],
        ));
        metas.set_meta(std::sync::Arc::new(meta(
            "S9 Baris",
            &[
                ("label", "Data", ""),
                ("permlevel", "Int", ""),
                ("kode", "Data", ""),
            ],
        )));
        let mut doc = Document::new("S9 Induk");
        doc.set("name", Value::from("induk-1"));
        doc.set("judul", Value::from("Judul"));
        let rows = rows
            .iter()
            .map(|(label, permlevel, code_value)| {
                let mut r = Document::new("S9 Baris");
                r.set("name", Value::from(format!("b-{code_value}").as_str()));
                r.set("label", Value::from(*label));
                r.set("permlevel", Value::Int(*permlevel));
                r.set("kode", Value::from(*code_value));
                r
            })
            .collect();
        doc.children.insert("baris".to_owned(), rows);
        DocState::from_loaded(doc, metas)
    }

    /// The entry `"<table>:<column,...>"` = the child dict filter of `DocType.get_permission_log_options` (`doctype.py`
    /// 552-558).
    #[test]
    fn child_row_column_filter() {
        const F: &[&str] = &["judul", "baris:kode,permlevel", "lain:kode"];
        let st = parent(&[("Satu", 0, "a"), ("Dua", 1, "b")]);
        let got = filtered_changes(&st.doc, &st.metas, Some(F)).unwrap();
        // Column order follows the filter (not the meta order), row order follows the document, a table without rows =
        // an empty list.
        assert_eq!(
            Json::Object(got).to_string(),
            r#"{"judul":"Judul","baris":[{"kode":"a","permlevel":0},{"kode":"b","permlevel":1}],"lain":[]}"#
        );
        // The old path without `:`: whole rows.
        let got = filtered_changes(&st.doc, &st.metas, Some(&["baris"])).unwrap();
        assert_eq!(got["baris"][0]["label"], json!("Satu"));

        // A new document without a previous version: all current values, `from` is empty text for each key.
        let mut new = parent(&[("Satu", 0, "a")]);
        new.flags.in_insert = true;
        let (current, previous) = get_changes(&new, None, Some(F)).unwrap();
        assert_eq!(
            Json::Object(current),
            json!({"judul": "Judul", "baris": [{"kode": "a", "permlevel": 0}], "lain": []})
        );
        assert_eq!(
            Json::Object(previous),
            json!({"judul": "", "baris": "", "lain": ""})
        );

        // A changed column outside the filter is not recorded; `permlevel` is recorded without other columns.
        let same = parent(&[("Label baru", 0, "a"), ("Dua", 1, "b")]);
        let (current, previous) = get_changes(&same, Some(&st.doc), Some(F)).unwrap();
        assert!(current.is_empty() && previous.is_empty());
        let raised = parent(&[("Satu", 2, "a"), ("Dua", 1, "b")]);
        let (current, previous) = get_changes(&raised, Some(&st.doc), Some(F)).unwrap();
        assert_eq!(
            Json::Object(current),
            json!({"baris": [{"kode": "a", "permlevel": 2}]})
        );
        assert_eq!(
            Json::Object(previous),
            json!({"baris": [{"kode": "a", "permlevel": 0}]})
        );

        let err = filtered_changes(&st.doc, &st.metas, Some(&["baris:tidak_ada"])).unwrap_err();
        assert_eq!(
            (err.exc, err.message.as_str()),
            (ExcType::KeyError, "'tidak_ada'")
        );
    }

    #[test]
    fn duplicate_rows_once() {
        let rows = vec![
            json!({"role": "A"}),
            json!({"role": "A"}),
            json!({"role": "B"}),
        ];
        let out = rows_minus(&rows, &[json!({"role": "B"})]).unwrap_or_default();
        assert_eq!(out, vec![json!({"role": "A"})]);
    }

    /// An Administrator Ctx on a private DB (`KARAT_TEST_SITES`); None = skipped.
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

    /// General `insert_perm_log` with `for_doctype`/`for_document` (the shape of
    /// `CustomDocPerm.get_permission_log_options`: `{"for_doctype": "DocType", "for_document": self.parent}`) and
    /// `fields=None` (all `as_dict` keys without default fields, child fields, and private properties):
    /// `reference_type`/`reference` from `x and y`, `for_*` from `x or y`. The transaction is rolled back.
    #[tokio::test]
    async fn insert_perm_log_for_doctype_all_fields() {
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
        // No changes: nothing is written; without for_*: reference None, for_* from the document.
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
