//! Import of one standard document file: `frappe/modules/import_file.py` (`import_file_by_path`, `import_doc`,
//! `delete_old_doc`, `update_modified`, v16.63.1).
//!
//! Documents go through the normal lifecycle with `flags.in_import`, so a DocType whose controller is not ported yet is
//! still answered by the status guard (S-DOC-12). The DocType `DocType` and Workspace use the internal import path
//! ([`import_use`]).
//!
//! No equivalent here: `load_code_properties` (only `ServerScript.get_code_fields`, U11) and the event `before_import`
//! (only `StudioPage`, `SPEC.md:73`). The `Kanban Board` guard (129-137) comes with the stage that brings its importer.

use karat_core::meta::{DOCTYPE_TABLE_FIELDS, MetaRow, is_data_fieldtype};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::controller::Use;
use karat_doc::validate::{PyDatetime, get_datetime};
use karat_doc::{DocState, delete, lifecycle, load, pyval};
use karat_meta::modules::DoctypeDir;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Arguments of `import_file_by_path`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportOpts {
    /// Import without comparing the hash and `modified`.
    pub force: bool,
    /// `doc.flags.ignore_version`.
    pub ignore_version: bool,
    /// Has no effect in v16.63.1: `delete_old_doc` only uses it for `ignore_doctypes = [""]`.
    pub reset_permissions: bool,
    /// The `pre_process` callback; no upstream caller sets it.
    pub pre_process: bool,
}

/// `ignore_values` (28-37): fields of the old document that are kept when its file is imported again.
const IGNORE_VALUES: [(&str, &[&str]); 8] = [
    (
        "Report",
        &[
            "disabled",
            "prepared_report",
            "add_total_row",
            "default_print_format",
        ],
    ),
    ("Print Format", &["disabled"]),
    ("Notification", &["enabled"]),
    ("Print Style", &["disabled"]),
    ("Module Onboarding", &["is_complete"]),
    ("Onboarding Step", &["is_complete", "is_skipped"]),
    ("Workspace", &["is_hidden"]),
    ("Letter Head", &["is_default", "disabled"]),
];

/// `import_file_by_path(path, force, ignore_version, reset_permissions)`: `true` if a document was imported.
/// `rel` is relative to `frappe.get_app_path(app)`.
pub async fn import_file_by_path(
    ctx: &mut Ctx,
    app: &str,
    rel: &str,
    opts: &ImportOpts,
) -> FrappeResult<bool> {
    import_file(ctx, app, rel, opts, false).await
}

/// `core/doctype/data_import/data_import.py:import_doc(path)` for one file: `data_import=True, force=True`, so
/// validation and mandatory checks still apply.
pub(crate) async fn import_fixture(ctx: &mut Ctx, app: &str, rel: &str) -> FrappeResult<bool> {
    let opts = ImportOpts {
        force: true,
        reset_permissions: true,
        ..ImportOpts::default()
    };
    import_file(ctx, app, rel, &opts, true).await
}

/// `reload_doc(module, dt, dn)` (`modules/utils.py` 271-281): `<module>/<dt>/<dn>/<dn>.json` app frappe.
pub(crate) async fn reload_frappe_doc(
    ctx: &mut Ctx,
    module: &str,
    dt: &str,
    dn: &str,
) -> FrappeResult<bool> {
    let rel = format!("{module}/{dt}/{dn}/{dn}.json");
    import_file_by_path(ctx, "frappe", &rel, &ImportOpts::default()).await
}

/// The `docs` of one file: a list, or a single document.
pub(crate) fn read_docs(
    ctx: &Ctx,
    app: &str,
    rel: &str,
) -> FrappeResult<Option<Vec<Map<String, Json>>>> {
    let shown = DoctypeDir::bench_path(app, rel);
    let files = &super::server_paths(ctx)?.apps;
    let Some(bytes) = files.read(app, rel).map_err(FrappeError::internal)? else {
        return Ok(None);
    };
    let parsed: Json = serde_json::from_slice(&bytes).map_err(|e| {
        println!("bad json: {shown}");
        FrappeError::new(ExcType::ValueError, format!("{shown}: {e}"))
    })?;
    let docs = match parsed {
        Json::Array(items) => items,
        Json::Null => Vec::new(),
        one => vec![one],
    };
    docs.into_iter()
        .map(|d| match d {
            Json::Object(m) => Ok(m),
            _ => Err(FrappeError::new(
                ExcType::TypeError,
                format!("{shown}: document is not a JSON object"),
            )),
        })
        .collect::<FrappeResult<_>>()
        .map(Some)
}

/// A file that [`import_file_by_path`] skips without `force`: every document in it is already up to date in the DB. A
/// DocType whose table does not exist yet means its document does not exist yet either.
pub(crate) async fn is_current(ctx: &mut Ctx, app: &str, rel: &str) -> FrappeResult<bool> {
    let hash = file_hash(ctx, app, rel)?;
    for doc in read_docs(ctx, app, rel)?.unwrap_or_default() {
        match compare(ctx, &doc, hash.as_deref()).await {
            Ok(stored) if stored.skips => {}
            Ok(_) => return Ok(false),
            Err(e) if e.message.starts_with("(1146, ") => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// `calculate_hash(path)`.
fn file_hash(ctx: &Ctx, app: &str, rel: &str) -> FrappeResult<Option<String>> {
    let files = &super::server_paths(ctx)?.apps;
    files.md5_hex(app, rel).map_err(FrappeError::internal)
}

/// A file document compared with its DB row (`import_file_by_path` 117-157).
struct Stored {
    /// Skipped without `force`.
    skips: bool,
    /// `db_modified` is not older than `modified` in the file.
    is_latest: bool,
}

async fn compare(
    ctx: &mut Ctx,
    doc: &Map<String, Json>,
    hash: Option<&str>,
) -> FrappeResult<Stored> {
    let doctype = doctype_of(doc)?;
    let (modified, stored_hash) = db_state(ctx, doctype, &name_of(doc)?).await?;
    let is_latest = at_least(
        modified.as_ref(),
        doc.get("modified").unwrap_or(&Json::Null),
    )?;
    let same_hash = stored_hash.is_some() && stored_hash.as_deref() == hash;
    let current = same_hash || (is_latest && doctype != karat_doc::doctype::DOCTYPE);
    Ok(Stored {
        skips: modified.is_some() && current,
        is_latest,
    })
}

fn key_error(key: &str) -> FrappeError {
    FrappeError::new(ExcType::KeyError, format!("'{key}'"))
}

/// `doc["doctype"]`.
pub(crate) fn doctype_of(doc: &Map<String, Json>) -> FrappeResult<&str> {
    doc.get("doctype")
        .and_then(Json::as_str)
        .ok_or_else(|| key_error("doctype"))
}

/// `doc["name"]`: an int for an `autoincrement` DocType. An empty name (`null`) matches no row.
pub(crate) fn name_of(doc: &Map<String, Json>) -> FrappeResult<Value> {
    doc.get("name")
        .map(pyval::from_json)
        .ok_or_else(|| key_error("name"))
}

/// `flags.internal_use` of a file document: the DocType `DocType` and Workspace have their own import path, other types
/// are saved normally. Workspace fixtures (`data_import`) run `validate`, so they are saved normally.
pub(crate) fn import_use(doctype: &str, data_import: bool) -> Option<Use> {
    let internal = doctype == karat_doc::doctype::DOCTYPE
        || (doctype == karat_doc::workspace::DOCTYPE && !data_import);
    internal.then_some(Use::InternalInsert)
}

async fn import_file(
    ctx: &mut Ctx,
    app: &str,
    rel: &str,
    opts: &ImportOpts,
    data_import: bool,
) -> FrappeResult<bool> {
    let Some(docs) = read_docs(ctx, app, rel)? else {
        println!("{} missing", DoctypeDir::bench_path(app, rel));
        return Ok(false);
    };
    let hash = file_hash(ctx, app, rel)?;
    let mut imported = false;
    for doc in docs {
        let (doctype, name) = (doctype_of(&doc)?.to_owned(), name_of(&doc)?);
        let is_doctype = doctype == karat_doc::doctype::DOCTYPE;
        let stored = compare(ctx, &doc, hash.as_deref()).await?;
        if !opts.force && stored.skips {
            continue;
        }
        let json_modified = doc.get("modified").cloned().unwrap_or(Json::Null);
        import_doc(ctx, doc, opts, data_import).await?;
        imported = true;
        if is_doctype {
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabDocType` SET `migration_hash` = ? WHERE `name` = ?",
                &[
                    hash.as_deref().map_or(Value::Null, Value::from),
                    name.clone(),
                ],
            )
            .await?;
        }
        let modified = if stored.is_latest && is_doctype {
            Value::Str(karat_doc::defaults::now_str(ctx)?)
        } else {
            pyval::from_json(&json_modified)
        };
        if pyval::truthy(&modified) {
            update_modified(ctx, &modified, &doctype, &name).await?;
        }
    }
    Ok(imported)
}

/// `doc["doctype"] == doc["name"] and doc["name"] != "DocType"`: a Single document.
fn is_single(doctype: &str, name: &Value) -> bool {
    doctype != karat_doc::doctype::DOCTYPE && pyval::as_str(name) == Some(doctype)
}

/// `frappe.db.get_value(doctype, name, "modified")` and, for DocType, `migration_hash`. The `migration_hash` column is
/// read through `SELECT *` because it may not exist yet (upstream swallows that error).
async fn db_state(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
) -> FrappeResult<(Option<Value>, Option<String>)> {
    let is_doctype = doctype == karat_doc::doctype::DOCTYPE;
    let (sql, param) = if is_single(doctype, name) {
        (
            "SELECT `value` AS `modified` FROM `tabSingles` WHERE `doctype` = ? AND `field` = 'modified'"
                .to_owned(),
            Value::from(doctype),
        )
    } else {
        let columns = if is_doctype { "*" } else { "`modified`" };
        let table = karat_db::quote_ident(&karat_db::table_name(doctype));
        (
            format!("SELECT {columns} FROM {table} WHERE `name` = ? LIMIT 1"),
            name.clone(),
        )
    };
    let rows = karat_db::sql(&mut ctx.db, &sql, &[param]).await?;
    let Some(row) = rows.first() else {
        return Ok((None, None));
    };
    let cell = |key: &str| row.get(key).filter(|v| pyval::truthy(v)).cloned();
    Ok((
        cell("modified"),
        cell("migration_hash").map(|v| pyval::cstr(&v)),
    ))
}

/// `get_datetime(doc.modified) <= get_datetime(db_modified_timestamp)`; a file without `modified` counts as new
/// (`get_datetime(None)` = now).
fn at_least(db: Option<&Value>, json: &Json) -> FrappeResult<bool> {
    let (Some(db), Json::String(json)) = (db, json) else {
        return Ok(false);
    };
    let file = get_datetime(&Value::from(json.as_str()))?;
    Ok(match (file, get_datetime(db)?) {
        (Some(PyDatetime::Naive(file)), Some(PyDatetime::Naive(db))) => file <= db,
        _ => false,
    })
}

/// `update_modified(original_modified, doc)` (198-211).
async fn update_modified(
    ctx: &mut Ctx,
    modified: &Value,
    doctype: &str,
    name: &Value,
) -> FrappeResult<()> {
    let sql = if is_single(doctype, name) {
        "UPDATE `tabSingles` SET `value` = ? WHERE `field` = 'modified' AND `doctype` = ?"
            .to_owned()
    } else {
        format!(
            "UPDATE {} SET `modified` = ? WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        )
    };
    karat_db::execute(&mut ctx.db, &sql, &[modified.clone(), name.clone()]).await?;
    Ok(())
}

/// `import_doc(docdict, data_import, ignore_version)` (214-253). `flags.in_import` is turned off on failure too:
/// upstream leaves it on, but its process then stops.
async fn import_doc(
    ctx: &mut Ctx,
    doc: Map<String, Json>,
    opts: &ImportOpts,
    data_import: bool,
) -> FrappeResult<()> {
    ctx.flags.in_import = true;
    let result = import_doc_inner(ctx, doc, opts, data_import).await;
    ctx.flags.in_import = false;
    result
}

async fn import_doc_inner(
    ctx: &mut Ctx,
    mut doc: Map<String, Json>,
    opts: &ImportOpts,
    data_import: bool,
) -> FrappeResult<()> {
    let doctype = doctype_of(&doc)?.to_owned();
    let is_doctype = doctype == karat_doc::doctype::DOCTYPE;
    doc.insert("__islocal".to_owned(), Json::from(1));
    if is_doctype {
        karat_doc::doctype::prepare_for_import(&mut doc)?;
    }
    let values = doc
        .iter()
        .map(|(k, v)| (k.clone(), pyval::from_json(v)))
        .collect();
    let mut st = DocState::from_values(ctx, &doctype, values).await?;
    if is_doctype && (ctx.flags.in_install.is_some() || ctx.flags.in_migrate) {
        drop_fields_without_column(&mut st)?;
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    reset_tree_properties(&mut st, &name);
    st.flags.ignore_version = opts.ignore_version;
    if pyval::truthy(&name)
        && let Some(old) = load::get_doc_by(ctx, &doctype, &name, false).await?
    {
        // `delete_old_doc` (268-286).
        for (_, fields) in IGNORE_VALUES.iter().filter(|(dt, _)| *dt == doctype) {
            for field in *fields {
                let value = old.doc.get(field).cloned().unwrap_or(Value::Null);
                st.doc.set(*field, value);
            }
        }
        let reload = delete::DeleteOpts {
            force: true,
            for_reload: true,
            ..delete::DeleteOpts::default()
        };
        delete::delete_doc(ctx, &doctype, &name, &reload).await?;
    }
    st.flags.ignore_links = true;
    if !data_import {
        st.flags.ignore_validate = true;
        st.flags.ignore_permissions = true;
        st.flags.ignore_mandatory = true;
    }
    st.flags.internal_use = import_use(&doctype, data_import);
    lifecycle::insert(ctx, &mut st).await
}

/// `model/meta.py:Meta._valid_fields` (279-281): during install and migration the fields of a special doctype that are
/// written to its table are the columns that really exist (`get_table_columns`). The bootstrap tables of
/// `framework_mariadb.sql` do not have all JSON columns yet when the first DocTypes are imported, so the values of
/// those columns never reach the DB (`DocType.documentation`, `DocType Action.quick_entry`). Table columns that are not
/// a DocField are always empty here and are not written (`db_insert` uses `ignore_nulls` for these DocTypes), so
/// filtering the meta fields of this document gives the same result.
fn drop_fields_without_column(st: &mut DocState) -> FrappeResult<()> {
    let children = DOCTYPE_TABLE_FIELDS.iter().map(|(_, options)| *options);
    for doctype in std::iter::once(karat_doc::doctype::DOCTYPE).chain(children) {
        let meta = st.metas.meta_of(doctype)?.clone();
        let Some(columns) = meta.table_columns.clone() else {
            continue;
        };
        let missing = |f: &MetaRow| {
            is_data_fieldtype(f.fieldtype())
                && f.fieldname()
                    .is_some_and(|name| !columns.iter().any(|c| c == name))
        };
        if meta.fields.iter().any(missing) {
            let mut kept = (*meta).clone();
            kept.fields.retain(|f| !missing(f));
            st.metas.set_meta(Arc::new(kept));
        }
    }
    Ok(())
}

/// `reset_tree_properties(doc)` (289-297): `lft`/`rgt` belong to the tree in the database, not to the file.
fn reset_tree_properties(st: &mut DocState, name: &Value) {
    let is_tree = st.meta().truthy("is_tree");
    let set = |f: &str| st.doc.get(f).is_some_and(pyval::truthy);
    if is_tree && (set("lft") || set("rgt")) {
        println!(
            "Ignoring values of `lft` and `rgt` for {} \"{}\"",
            st.doc.doctype,
            pyval::cstr(name)
        );
        st.doc.set("lft", Value::Null);
        st.doc.set("rgt", Value::Null);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    /// An int name is kept; only a missing key becomes a `KeyError`.
    #[test]
    fn file_document_names() {
        let doc = |v: Json| v.as_object().unwrap().clone();
        let name = |v: Json| name_of(&doc(v)).unwrap();
        assert_eq!(name(json!({"name": 7})), Value::Int(7));
        assert_eq!(name(json!({"name": "7"})), Value::from("7"));
        assert_eq!(name(json!({"name": null})), Value::Null);
        let e = name_of(&doc(json!({"doctype": "ToDo"}))).unwrap_err();
        assert_eq!((e.exc, e.message.as_str()), (ExcType::KeyError, "'name'"));
        assert!(is_single("KT Single", &Value::from("KT Single")));
        assert!(!is_single("DocType", &Value::from("DocType")));
        assert!(!is_single("KT AutoInc", &Value::Int(7)));
    }

    /// Only documents of standard files use the Workspace import path; its fixtures are saved normally.
    #[test]
    fn import_path_per_type() {
        let internal = Some(Use::InternalInsert);
        for (doctype, data_import, want) in [
            ("DocType", false, internal),
            ("DocType", true, internal),
            ("Workspace", false, internal),
            ("Workspace", true, None),
            ("Report", false, None),
        ] {
            assert_eq!(import_use(doctype, data_import), want, "{doctype}");
        }
    }

    /// `modified` comparison: equal counts as up to date, a newer file does not, and neither does a missing side.
    #[test]
    fn db_modified_already_latest() {
        let db = Value::from("2026-10-14 10:00:00.500000");
        let cmp = |file: Json| at_least(Some(&db), &file).unwrap();
        assert!(cmp(json!("2026-10-14 10:00:00.500000")));
        assert!(cmp(json!("2026-10-14 10:00:00")));
        assert!(!cmp(json!("2026-10-14 10:00:01")));
        assert!(!cmp(Json::Null));
        assert!(!at_least(None, &json!("2026-10-14 10:00:00")).unwrap());
    }
}
