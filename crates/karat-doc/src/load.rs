//! Loads documents from the DB: port of `model/document.py:Document.load_from_db`, `load_children_from_db`,
//! `_load_child_table_from_db`, `init_valid_columns`, and `_fix_numeric_types` (Single).
//!
//! Children (stage S8, M3-D7): every Table field (including computed ones) is loaded with
//! `SELECT * ... WHERE parent AND parenttype AND parentfield ORDER BY idx ASC`, with `FOR UPDATE` when the parent is
//! loaded `for_update`, and then goes through the `append` rules ([`crate::child::adopt`], [`crate::child::push_row`]).

use crate::{Metas, defaults, num, pyval};
use karat_core::{Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// A document together with the meta needed to serialise it.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub doc: Document,
    pub metas: Metas,
    /// A virtual child table/field without a registered provider, found while loading with
    /// [`LoadOpts::defer_virtual_stub`]: the caller (e.g. `getdoc`, which checks permissions first, M5-D12) answers
    /// D-4 with this error before the document is used. `None` when all virtual children/fields are registered.
    pub virtual_stub: Option<FrappeError>,
}

impl Loaded {
    pub fn meta(&self) -> &Arc<DocMeta> {
        &self.metas.parent
    }
}

/// `Document.load_from_db`: `frappe.throw(_("{0} {1} not found"), frappe.DoesNotExistError(doctype=self.doctype))`. The
/// `doctype` attribute is used by `permissions.py:handle_does_not_exist_error` (403 when the user has no read
/// permission on that DocType).
pub fn not_found(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeError {
    ctx.throw(
        karat_core::ExcType::DoesNotExistError,
        format!("{doctype} {name} not found"),
    )
    .with_doctype(doctype)
}

/// `frappe.get_doc(doctype, name, for_update=...)`. `None` when it does not exist (the caller raises
/// `DoesNotExistError` or, like `getdoc`, catches it).
pub async fn get_doc(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    for_update: bool,
) -> FrappeResult<Option<Loaded>> {
    get_doc_by(ctx, doctype, &Value::from(name), for_update).await
}

/// [`get_doc`] with `name` as is. `Document.load_from_db` (`model/document.py`) has a fast path for
/// `isinstance(self.name, str | int)`: the raw SQL `SELECT * FROM tab WHERE name = %s [FOR UPDATE]` without `ORDER BY`
/// or `LIMIT`, then `d[0]`. An int name is bound as a number, so MariaDB compares numerically like the oracle (`5`
/// matches the hash names `5qea1m0o4c` and `5vgn…`); the `name` index is not used for that comparison, so the first row
/// follows MariaDB's table scan order, the same on both sides, and is not the newest row. Other types go through
/// `frappe.db.get_value(doctype, filters=name, fieldname="*")` ([`fast_path_key`]).
pub async fn get_doc_by(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    for_update: bool,
) -> FrappeResult<Option<Loaded>> {
    get_doc_by_opts(
        ctx,
        doctype,
        name,
        LoadOpts {
            for_update,
            defer_virtual_stub: false,
        },
    )
    .await
}

/// Options of [`get_doc_by_opts`].
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOpts {
    /// `for_update` (`frappe.get_doc(..., for_update=True)`).
    pub for_update: bool,
    /// A virtual child/field without a provider does not give D-4 at once but is recorded in [`Loaded::virtual_stub`]
    /// (M5-D12: `getdoc` checks permissions before the D-4 of a virtual child, 403 like the oracle).
    pub defer_virtual_stub: bool,
}

/// [`get_doc_by`] with [`LoadOpts`]. A virtual child table (`df.is_virtual` or a child DocType with `is_virtual`) that
/// has a provider in [`crate::virtuals::registry`] is computed after the parent fields are loaded and wrapped like DB
/// rows (`_init_child`, `append`); a registered virtual field (not a Table) gets its value. A virtual child without a
/// provider: D-4 (S-DOC-12), at once or through [`Loaded::virtual_stub`].
pub async fn get_doc_by_opts(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: LoadOpts,
) -> FrappeResult<Option<Loaded>> {
    let for_update = opts.for_update;
    let mut virtual_stub: Option<FrappeError> = None;
    let metas = Metas::load(ctx, doctype).await?;
    let meta = metas.parent.clone();
    // `get_doc(doctype, name)` calls `get_controller(doctype)` before `load_from_db` (DOC-2).
    crate::controller::check_requested_name(ctx, doctype, &meta).await?;
    if meta.is_virtual() {
        let Some(load) = crate::virtuals::registry().get_doc(&meta.name) else {
            // STUB S-DOC-12: virtual DocType (`controller.load_from_db`) without a provider.
            return Err(FrappeError::not_implemented(format!(
                "loading document {doctype} (virtual DocType)"
            )));
        };
        return Ok(load(ctx, name).await?.map(|doc| Loaded {
            doc,
            metas,
            virtual_stub: None,
        }));
    }
    let mut doc = Document::new(meta.name.clone());
    if meta.issingle() {
        let mut values = singles_dict(ctx, &meta.name, for_update).await?;
        if values.is_empty() {
            // `frappe.new_doc(doctype, as_dict=True)`, name = doctype, without `__islocal`.
            values = defaults::new_doc_template(ctx, &meta).await?;
            values.insert("name".into(), Value::from(meta.name.as_str()));
            values.shift_remove("__islocal");
        }
        // `Document.__init__` sets `self.name = args[1]` (the requested name) before `load_from_db`, and
        // `init_from_dict(single_doc)` only overwrites keys that are present: tabSingles without a `name` row (a Single
        // that was only ever written with `frappe.db.set_single_value`) keeps the requested name instead of None, so
        // children are loaded with that `parent` and `save` does not fall through to `insert` (review finding L1e-02).
        if !values.contains_key("name") {
            let mut with_name = indexmap::IndexMap::with_capacity(values.len() + 1);
            with_name.insert("name".to_owned(), name.clone());
            with_name.extend(values);
            values = with_name;
        }
        doc.fields = values;
        init_valid_columns(&mut doc, &meta);
        fix_numeric_types(&mut doc, &meta)?;
    } else {
        let key = fast_path_key(name)?;
        let sql = format!(
            "SELECT * FROM {} WHERE `name` = ?{}",
            karat_db::quote_ident(&karat_db::table_name(&meta.name)),
            if for_update { " FOR UPDATE" } else { "" }
        );
        let rows = match key {
            Some(key) => karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(&key)).await?,
            None => Vec::new(),
        };
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        doc.fields = row;
    }
    // `str(self.name)` for SQL; `_init_child` uses `self.name` as is.
    let parent_value = doc.get("name").cloned().unwrap_or_else(|| name.clone());
    let parent_name = pyval::cstr(&parent_value);
    for df in meta.table_fields(true) {
        let (Some(fieldname), Some(child_doctype)) = (df.fieldname(), df.options()) else {
            continue;
        };
        let child_meta = metas.meta_of(child_doctype)?;
        if child_meta.is_virtual() || df.truthy("is_virtual") {
            let Some(provider) = crate::virtuals::registry().get_child(&meta.name, fieldname)
            else {
                // STUB S-DOC-12: virtual child table without a provider (controller property or `options` expression).
                let e = FrappeError::not_implemented(format!(
                    "virtual child table {doctype}.{fieldname}"
                ));
                if !opts.defer_virtual_stub {
                    return Err(e);
                }
                virtual_stub.get_or_insert(e);
                continue;
            };
            let rows = provider(ctx, &doc).await?;
            let mut children = Vec::with_capacity(rows.len());
            for mut child in rows {
                child.doctype = child_doctype.to_owned();
                init_valid_columns(&mut child, child_meta);
                crate::child::adopt(&mut child, parent_value.clone(), &meta.name, fieldname)?;
                crate::child::push_row(&mut children, child);
            }
            doc.children.insert(fieldname.to_owned(), children);
            continue;
        }
        let sql = format!(
            "SELECT * FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? ORDER BY `idx` ASC{}",
            karat_db::quote_ident(&karat_db::table_name(child_doctype)),
            if for_update { " FOR UPDATE" } else { "" }
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[
                Value::from(parent_name.as_str()),
                Value::from(meta.name.as_str()),
                Value::from(fieldname),
            ],
        )
        .await?;
        // `self.set(fieldname, children)` -> `extend` -> `append` -> `_init_child`: a DB row becomes a child document
        // (`init_valid_columns`), parent/parenttype/parentfield come from the parent, then `idx = len(table)` when
        // `idx` is falsy (a row with idx 0 in the DB reads as its position; the order stays `ORDER BY idx`).
        let mut children = Vec::with_capacity(rows.len());
        for row in rows {
            let mut child = Document::new(child_doctype);
            child.fields = row;
            init_valid_columns(&mut child, child_meta);
            crate::child::adopt(&mut child, parent_value.clone(), &meta.name, fieldname)?;
            crate::child::push_row(&mut children, child);
        }
        doc.children.insert(fieldname.to_owned(), children);
    }
    // Registered virtual field that is not a Table (S11 `Scheduled Job Type.next_execution`): the property value is
    // computed now.
    for df in &meta.fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if !df.truthy("is_virtual") || karat_core::meta::is_table_fieldtype(df.fieldtype()) {
            continue;
        }
        if let Some(provider) = crate::virtuals::registry().get_field(&meta.name, fieldname) {
            let value = provider(ctx, &doc).await?;
            doc.set(fieldname, value);
        }
    }
    Ok(Some(Loaded {
        doc,
        metas,
        virtual_stub,
    }))
}

/// Type dispatch of `Document.load_from_db` (`model/document.py`) for a DocType that is not a Single, review finding
/// L1a-01:
///
/// - `isinstance(name, str | int)`: the SQL fast path; `bool` is a subclass of `int` and MySQLdb binds it as 1/0, an
///   int above i64 (a JSON u64 number) is bound as is (`karat_db::bind_value`: BIGINT UNSIGNED);
/// - otherwise `frappe.db.get_value(doctype, filters=name, fieldname="*")` (`database/database.py:get_values`): `None`
///   -> `None` without a query (`Ok(None)`); float, date/time -> `database/query.py:Engine.apply_filters`
///   `ValueError: Unsupported filters type: <type>` before the query; dict/list is used as filters and the document
///   then continues with a `name` that is not text (oracle: mysqlclient `TypeError` in `db_update` for a dict,
///   `ValidationError` "Value for Document Name cannot be a list" for a list): D-4.
///
/// `Ok(Some(value))` = the value bound to `WHERE name = ?`.
fn fast_path_key(name: &Value) -> FrappeResult<Option<Value>> {
    let unsupported = |tp: &str| {
        FrappeError::new(
            karat_core::ExcType::ValueError,
            format!("Unsupported filters type: {tp}"),
        )
    };
    Ok(Some(match name {
        Value::Str(_) | Value::Int(_) => name.clone(),
        Value::Json(Json::String(s)) => Value::Str(s.clone()),
        Value::Json(Json::Bool(b)) => Value::Int(i64::from(*b)),
        Value::Json(Json::Number(n)) if !n.is_f64() => name.clone(),
        Value::Null | Value::Json(Json::Null) => return Ok(None),
        Value::Float(_) | Value::Json(Json::Number(_)) => return Err(unsupported("float")),
        Value::Date(_) => return Err(unsupported("date")),
        Value::Datetime(_) => return Err(unsupported("datetime")),
        Value::Time(_) => return Err(unsupported("timedelta")),
        Value::Json(Json::Object(_) | Json::Array(_)) => {
            // STUB S-DOC-12: `frappe.get_doc(doctype, <dict/list>)` (`get_value` filters), then a document whose `name`
            // is a dict/list (`load_doc_before_save` of a client dict).
            return Err(FrappeError::not_implemented(format!(
                "loading a document with a name of type {}",
                crate::pyval::py_type_name(name)
            )));
        }
    }))
}

/// `frappe.db.get_singles_dict(doctype, for_update=...)` without cast: all values are text or None.
pub async fn singles_dict(
    ctx: &mut Ctx,
    doctype: &str,
    for_update: bool,
) -> FrappeResult<indexmap::IndexMap<String, Value>> {
    let sql = format!(
        "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = ?{}",
        if for_update { " FOR UPDATE" } else { "" }
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(doctype)]).await?;
    let mut out = indexmap::IndexMap::new();
    for r in rows {
        let Some(Value::Str(field)) = r.get("field") else {
            continue;
        };
        out.insert(
            field.clone(),
            r.get("value").cloned().unwrap_or(Value::Null),
        );
    }
    Ok(out)
}

/// `Document.init_valid_columns`: `docstatus` and `idx` default to 0, missing valid columns are filled with `None`.
pub fn init_valid_columns(doc: &mut Document, meta: &DocMeta) {
    if doc.get("docstatus").is_none_or(Value::is_null) {
        doc.set("docstatus", Value::Int(0));
    }
    if doc.get("idx").is_none_or(Value::is_null) {
        doc.set("idx", Value::Int(0));
    }
    for key in meta.valid_columns() {
        if !doc.fields.contains_key(&key) {
            doc.fields.insert(key, Value::Null);
        }
    }
}

/// `Document._fix_numeric_types`: Check is always `cint`; Int `cint` and Float/Currency/Percent `flt` when not None;
/// `docstatus` through the `DocStatus` setter (`DocStatus(value or 0)`). A `cint` of Int/Check outside i64 gives D-4
/// S-DOC-20 through [`num::cint_checked`] (VW-4, K-M5-86; upstream stores the big `int` in the document), not a
/// saturated value.
pub fn fix_numeric_types(doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    for df in &meta.fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let current = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        let fixed = match df.fieldtype() {
            "Check" => Some(Value::Int(num::cint_checked(&current)?)),
            "Int" if !current.is_null() => Some(Value::Int(num::cint_checked(&current)?)),
            "Float" | "Currency" | "Percent" if !current.is_null() => {
                Some(Value::Float(num::flt(&current)))
            }
            _ => None,
        };
        if let Some(v) = fixed {
            doc.set(fieldname, v);
        }
    }
    let docstatus = doc.get("docstatus").cloned().unwrap_or(Value::Null);
    doc.set("docstatus", Value::Int(num::cint(&docstatus)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A test Ctx on a private DB (`KARAT_TEST_SITES`, snapshot v3) as Administrator; `None` when the env is not set.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        let user_type = karat_perm::roles::user_type(&mut ctx, "Administrator")
            .await
            .unwrap();
        ctx.set_user("Administrator", user_type);
        Some(ctx)
    }

    /// L1e-02: tabSingles without a `name` row (in a transaction that is rolled back): the name stays the requested
    /// one, like `Document.__init__` (oracle: `get_singles_dict` without `name` ->
    /// `get_doc('KT Single','KT Single').name` = `'KT Single'`).
    #[tokio::test]
    async fn single_without_name_row() {
        let Some(mut ctx) = db_ctx().await else {
            return;
        };
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `field` = 'name'",
            &[],
        )
        .await
        .unwrap();
        let loaded = get_doc(&mut ctx, "KT Single", "KT Single", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.doc.get("name"), Some(&Value::from("KT Single")));
        assert_eq!(loaded.doc.get("max_items"), Some(&Value::Int(25)));
        ctx.db.rollback_and_chain().await.unwrap();
    }

    /// L1a-01: type dispatch of `Document.load_from_db` (oracle: `get_doc('KT Simple', 1.5)` -> ValueError,
    /// `get_doc('KT Simple', True)` -> fast path `name = 1`, `None` -> not found).
    #[test]
    fn load_from_db_name_type_dispatch() {
        let key = |v: Value| fast_path_key(&v).map_err(|e| (e.exc, e.message.clone()));
        assert_eq!(key(Value::from("a")), Ok(Some(Value::from("a"))));
        assert_eq!(key(Value::Int(5)), Ok(Some(Value::Int(5))));
        assert_eq!(key(Value::Json(json!(true))), Ok(Some(Value::Int(1))));
        assert_eq!(key(Value::Json(json!(false))), Ok(Some(Value::Int(0))));
        let big = Value::Json(json!(18_446_744_073_709_551_615_u64));
        assert_eq!(key(big.clone()), Ok(Some(big)));
        assert_eq!(key(Value::Null), Ok(None));
        let unsupported = |tp: &str| {
            Err((
                karat_core::ExcType::ValueError,
                format!("Unsupported filters type: {tp}"),
            ))
        };
        assert_eq!(key(Value::Float(3.0)), unsupported("float"));
        assert_eq!(key(Value::Json(json!(1.5))), unsupported("float"));
        for v in [Value::Json(json!({"name": "x"})), Value::Json(json!(["x"]))] {
            let e = fast_path_key(&v).unwrap_err();
            assert_eq!(e.exc, karat_core::ExcType::NotImplementedError, "{v:?}");
        }
    }
}
