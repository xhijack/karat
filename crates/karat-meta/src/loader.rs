//! Loading meta from the DB: `Meta.__init__` -> `Document.load_from_db` -> `Meta.process`
//! (`frappe/model/meta.py`, `frappe/model/document.py`). The query order equals the oracle trace
//! (docs/m1/meta.md §4, queries 1–13).

use crate::cast::cast;
use crate::error::MetaError;
use crate::schema;
use crate::sort::{order_limit, sort_fields};
use indexmap::IndexMap;
use karat_core::dateutil::ParseEnv;
use karat_core::meta::value_truthy;
use karat_core::model::{DOCTYPE_TABLE_FIELDS, SPECIAL_DOCTYPES, is_reserved_keyword};
use karat_core::{Ctx, DocMeta, Document, ExcType, MetaRow, Value};
use karat_db::Row;
use sea_query::{Alias, Asterisk, Expr, ExprTrait, Order, Query};
use std::collections::HashSet;

/// `LARGE_TABLE_SIZE_THRESHOLD`.
const LARGE_TABLE_SIZE_THRESHOLD: i64 = 100_000;
/// `LARGE_TABLE_RECENCY_THRESHOLD` (days).
const LARGE_TABLE_RECENCY_DAYS: i64 = 30;

/// `Meta(doctype)`: load meta from the DB without the cache (`frappe.get_meta(doctype, cached=False)`).
pub async fn load_meta(ctx: &mut Ctx, doctype: &str) -> Result<DocMeta, MetaError> {
    let mut meta = load_sources(ctx, doctype).await?;
    check_recent_row(ctx, &mut meta).await?;
    Ok(meta)
}

/// [`load_meta`] without [`check_recent_row`]: only reads the meta source tables and `information_schema`.
pub(crate) async fn load_sources(ctx: &mut Ctx, doctype: &str) -> Result<DocMeta, MetaError> {
    // 1. `frappe.db.get_value("DocType", name, "*", as_dict=True)`.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabDocType` WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        // `Meta.load_from_db`: special doctypes that are not imported yet are read from JSON. Upstream does not limit
        // this to installation; on an installed site all seven rows always exist, so outside `in_install` a missing row
        // means a broken DB and stays a `DoesNotExistError` (docs/m6/interfaces.md part 3).
        if ctx.flags.in_install.is_some() && SPECIAL_DOCTYPES.contains(&doctype) {
            let mut meta = load_doctype_from_file(ctx, doctype)?;
            process(ctx, &mut meta).await?;
            special_columns(ctx, &mut meta).await?;
            return Ok(meta);
        }
        return Err(MetaError::NotFound {
            doctype: "DocType".into(),
            name: doctype.to_owned(),
        });
    };
    // `init_from_dict(d)`: `name` from the DB overwrites the requested name (the DB collation is case-insensitive).
    let name = match row.get("name") {
        Some(Value::Str(s)) => s.clone(),
        _ => doctype.to_owned(),
    };
    let mut meta = DocMeta::new(&name);
    meta.attrs = without_doctype(row);

    // 2. `load_children_from_db`: the five child tables of DocType, `order_by="idx asc"`.
    for (fieldname, child_doctype) in DOCTYPE_TABLE_FIELDS {
        let stmt = Query::select()
            .column(Asterisk)
            .from(Alias::new(karat_db::table_name(child_doctype)))
            .and_where(Expr::col("parent").eq(name.as_str()))
            .and_where(Expr::col("parenttype").eq("DocType"))
            .and_where(Expr::col("parentfield").eq(fieldname))
            .order_by("idx", Order::Asc)
            .to_owned();
        let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
        if let Some(list) = meta.child_list_mut(fieldname) {
            for r in rows {
                append_child(
                    list,
                    child_doctype,
                    without_doctype(r),
                    &name,
                    fieldname,
                    None,
                );
            }
        }
    }

    process(ctx, &mut meta).await?;
    special_columns(ctx, &mut meta).await?;
    Ok(meta)
}

/// `Meta(doc)` (`frappe.get_meta(doc, cached=False)`) for a DocType document that is not written yet: attributes and
/// the five children from the document, then [`process`] as in [`load_meta`] (Custom Field, Property Setter, Custom
/// DocPerm from the DB). The meta cache, L1 or Redis, is neither read nor filled: the result belongs to one request
/// that may be cancelled.
pub async fn meta_from_doc(ctx: &mut Ctx, doc: &Document) -> Result<DocMeta, MetaError> {
    let name = match doc.fields.get("name") {
        Some(Value::Str(s)) => s.clone(),
        _ => {
            return Err(MetaError::Frappe(karat_core::FrappeError::internal(
                "meta_from_doc: DocType document without a name",
            )));
        }
    };
    let mut meta = DocMeta::new(&name);
    meta.attrs = without_doctype(doc.fields.clone());
    for (fieldname, child_doctype) in DOCTYPE_TABLE_FIELDS {
        let Some(list) = meta.child_list_mut(fieldname) else {
            continue;
        };
        for row in doc.children.get(fieldname).into_iter().flatten() {
            let values = without_doctype(row.fields.clone());
            append_child(list, child_doctype, values, &name, fieldname, None);
        }
    }
    process(ctx, &mut meta).await?;
    special_columns(ctx, &mut meta).await?;
    check_recent_row(ctx, &mut meta).await?;
    Ok(meta)
}

/// `Meta._valid_columns`: a special doctype whose table exists uses `get_table_columns(self.name)` (QRY-1). A missing
/// table (only during install) gives an empty list: the field formula is still used.
async fn special_columns(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if meta.is_special() {
        let cols = schema::table_columns(ctx, &meta.name).await?;
        if !cols.is_empty() {
            meta.table_columns = Some(cols);
        }
    }
    Ok(())
}

/// `load_doctype_from_file(doctype)` (`model/meta.py:108-123`): `frappe/core/doctype/<x>/<x>.json` from the app sources
/// of the process ([`karat_http::ServerPaths`]; a `Ctx` without it = an error, not empty meta).
fn load_doctype_from_file(ctx: &Ctx, doctype: &str) -> Result<DocMeta, MetaError> {
    let fail = |why: String| {
        MetaError::Frappe(karat_core::FrappeError::internal(format!(
            "{doctype}: {why}"
        )))
    };
    let paths = karat_http::ServerPaths::of(ctx)
        .ok_or_else(|| fail("ServerPaths is missing from ctx.ext".into()))?;
    let scrubbed = doctype.replace([' ', '-'], "_").to_lowercase();
    let rel = format!("core/doctype/{scrubbed}/{scrubbed}.json");
    let bytes = paths
        .apps
        .read("frappe", &rel)
        .map_err(|e| fail(e.to_string()))?
        .ok_or_else(|| fail(format!("{rel} does not exist")))?;
    let mut txt: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&bytes).map_err(|e| fail(e.to_string()))?;

    let mut meta = DocMeta::new(doctype);
    for (fieldname, child_doctype) in DOCTYPE_TABLE_FIELDS {
        let rows = txt.remove(fieldname).unwrap_or_default();
        let Some(list) = meta.child_list_mut(fieldname) else {
            continue;
        };
        for row in rows.as_array().into_iter().flatten() {
            // `Document(d)`: `init_valid_columns` sets `docstatus` and `idx` to 0; without `parent`.
            let mut values: IndexMap<String, Value> = row
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), json_value(v)))
                .collect();
            values.entry("docstatus".into()).or_insert(Value::Int(0));
            values.entry("idx".into()).or_insert(Value::Int(0));
            list.push(MetaRow::new(child_doctype, values));
        }
    }
    meta.attrs = txt
        .iter()
        .filter(|(k, _)| k.as_str() != "doctype")
        .map(|(k, v)| (k.clone(), json_value(v)))
        .collect();
    Ok(meta)
}

/// `json.loads` -> value of a `Document` attribute.
fn json_value(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::String(s) => Value::Str(s.clone()),
        serde_json::Value::Number(n) if n.is_i64() => Value::Int(n.as_i64().unwrap_or_default()),
        serde_json::Value::Number(n) => Value::Float(n.as_f64().unwrap_or_default()),
        other => Value::Json(other.clone()),
    }
}

/// `Meta.process()`.
async fn process(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if meta.is_special() {
        // "don't process for special doctypes, prevents circular dependency"
        if meta.name == "DocPerm" {
            add_custom_fields(ctx, meta).await?;
        }
        return Ok(());
    }
    add_custom_fields(ctx, meta).await?;
    apply_property_setters(ctx, meta).await?;
    let fields = std::mem::take(&mut meta.fields);
    meta.fields = sort_fields(fields, meta.get("field_order"))?;
    set_custom_permissions(ctx, meta).await?;
    add_custom_links_and_actions(ctx, meta).await?;
    check_table_size(ctx, meta).await?;
    Ok(())
}

/// DB row without the key `doctype` (`RESERVED_KEYWORDS`: `update(d)` does not overwrite `doctype`).
fn without_doctype(mut row: Row) -> IndexMap<String, Value> {
    row.shift_remove("doctype");
    row
}

/// `Document.append(key, d)` for a DocType child: `child.__init__(d)` (`init_valid_columns`), then `_init_child`, then
/// `idx` = position when empty. `valid_columns`: columns of the child table that are filled with `None` when absent in
/// `d` (Custom Fields that go into `fields`).
fn append_child(
    list: &mut Vec<MetaRow>,
    child_doctype: &str,
    mut values: IndexMap<String, Value>,
    parent: &str,
    parentfield: &str,
    valid_columns: Option<&[String]>,
) {
    // init_valid_columns
    if values.get("docstatus").is_none_or(Value::is_null) {
        values.insert("docstatus".into(), Value::Int(0));
    }
    if values.get("idx").is_none_or(Value::is_null) {
        values.insert("idx".into(), Value::Int(0));
    }
    if let Some(cols) = valid_columns {
        for c in cols {
            if !values.contains_key(c) {
                values.insert(c.clone(), Value::Null);
            }
        }
    }
    // _init_child
    values.insert("parent".into(), Value::from(parent));
    values.insert("parenttype".into(), Value::from("DocType"));
    values.insert("parentfield".into(), Value::from(parentfield));
    // append: `if not getattr(d, "idx", False): d.idx = len(table)`
    if !value_truthy(values.get("idx")) {
        values.insert("idx".into(), Value::Int(list.len() as i64 + 1));
    }
    list.push(MetaRow::new(child_doctype, values));
}

/// `Meta.add_custom_fields`.
async fn add_custom_fields(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if !schema::table_exists(ctx, "Custom Field").await? {
        return Ok(());
    }
    // `order_by="idx"` without a direction: the v16 query builder gives DESC (`database/query.py`, [oracle]).
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabCustom Field` WHERE `dt` = ? ORDER BY `idx` DESC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    // `get_valid_columns()` of DocField = the table columns (`DOCTYPES_FOR_DOCTYPE`).
    let docfield_columns = schema::table_columns(ctx, "DocField").await?;
    let name = meta.name.clone();
    for r in rows {
        let mut values = without_doctype(r);
        values.insert("is_custom_field".into(), Value::Int(1));
        append_child(
            &mut meta.fields,
            "DocField",
            values,
            &name,
            "fields",
            Some(docfield_columns.as_slice()),
        );
    }
    Ok(())
}

/// `Meta.apply_property_setters`. Order `creation DESC`: old setters are applied last.
async fn apply_property_setters(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if !schema::table_exists(ctx, "Property Setter").await? {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabProperty Setter` WHERE `doc_type` = ? ORDER BY `creation` DESC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    for ps in rows {
        let text = |k: &str| match ps.get(k) {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        let Some(property) = text("property") else {
            continue;
        };
        if is_reserved(property) {
            continue;
        }
        // `cast(property_type, value)`: Date/Datetime/Time through `dateutil` with the process clock of `Ctx`.
        let value = cast(
            text("property_type").unwrap_or(""),
            ps.get("value").unwrap_or(&Value::Null),
            &ParseEnv::from_clock(ctx.clock.as_ref()),
        )?;
        match text("doctype_or_field") {
            Some("DocType") => {
                if DOCTYPE_TABLE_FIELDS.iter().any(|(f, _)| *f == property) {
                    set_table_property(meta, property, &value)?;
                    continue;
                }
                meta.set_attr(property, value);
            }
            Some("DocField") => {
                let target = text("field_name");
                if let Some(d) = meta.fields.iter_mut().find(|d| d.fieldname() == target) {
                    d.set(property, value);
                }
            }
            Some(kind @ ("DocType Link" | "DocType Action" | "DocType State")) => {
                let list = match kind {
                    "DocType Link" => &mut meta.links,
                    "DocType Action" => &mut meta.actions,
                    _ => &mut meta.states,
                };
                let target = text("row_name");
                if let Some(d) = list.iter_mut().find(|d| d.name() == target) {
                    d.set(property, value);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `key in RESERVED_KEYWORDS` (`model/document.py`: six fixed names + the `CACHED_PROPERTIES` of the class `Document`):
/// `Document.set` ignores it.
fn is_reserved(key: &str) -> bool {
    is_reserved_keyword(key)
}

/// `Document.set(key, value)` for a Meta table key (`fields`, `permissions`, `actions`, `links`, `states`) from a
/// DocType-level Property Setter: the list is emptied, then a truthy value goes to `extend` (`model/document.py:set`,
/// `extend`, `append`, `_init_child`). The Property Setter value is always a `cast` result: non-empty text fails at
/// `value["doctype"] = doctype` (`TypeError`), other truthy values (int, float, date) fail at
/// `iter(value)` (`raise ValueError` without a message). Both make the meta fail to load (500), as upstream.
fn set_table_property(meta: &mut DocMeta, property: &str, value: &Value) -> Result<(), MetaError> {
    if let Some(list) = meta.child_list_mut(property) {
        list.clear();
    }
    if !value_truthy(Some(value)) {
        return Ok(());
    }
    Err(match value {
        Value::Str(_) | Value::Json(serde_json::Value::String(_)) => MetaError::Py {
            exc: ExcType::TypeError,
            message: "'str' object does not support item assignment".into(),
        },
        _ => MetaError::Py {
            exc: ExcType::ValueError,
            message: String::new(),
        },
    })
}

/// `Meta.set_custom_permissions`: `permissions` is replaced entirely by `Custom DocPerm` when there are any. Not read
/// while patching or installing an app (640-641; a migration reads it): its table is only created midway through the
/// frappe installation. Meta loaded during that time enters the L1, so the owner of the flag must drop the site cache
/// after turning it off (`frappe.clear_cache()` at the end of `installer.py:install_app`;
/// `karat_cli::install::install_app`).
async fn set_custom_permissions(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if ctx.flags.in_patch || ctx.flags.in_install.is_some() {
        return Ok(());
    }
    if meta.istable()
        || matches!(
            meta.name.as_str(),
            "DocType" | "DocField" | "DocPerm" | "Custom DocPerm"
        )
    {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabCustom DocPerm` WHERE `parent` = ? ORDER BY `creation` ASC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    // `Document(d)` with `doctype = "Custom DocPerm"`: not a child (no `_init_child`). Upstream fills valid
    // `Custom DocPerm` columns that are not in the row with `None`; those values are only visible with
    // `as_dict(no_nulls=False)`, which no M1 endpoint uses, so this is not replicated.
    meta.permissions = rows
        .into_iter()
        .map(|r| {
            let mut values = without_doctype(r);
            if values.get("docstatus").is_none_or(Value::is_null) {
                values.insert("docstatus".into(), Value::Int(0));
            }
            if values.get("idx").is_none_or(Value::is_null) {
                values.insert("idx".into(), Value::Int(0));
            }
            MetaRow::new("Custom DocPerm", values)
        })
        .collect();
    Ok(())
}

/// `Meta.add_custom_links_and_actions`.
async fn add_custom_links_and_actions(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    const SOURCES: [(&str, &str, &str); 3] = [
        (
            "DocType Link",
            "links",
            "SELECT * FROM `tabDocType Link` WHERE `parent` = ? AND `custom` = 1 ORDER BY `creation` DESC",
        ),
        (
            "DocType Action",
            "actions",
            "SELECT * FROM `tabDocType Action` WHERE `parent` = ? AND `custom` = 1 ORDER BY `creation` DESC",
        ),
        (
            "DocType State",
            "states",
            "SELECT * FROM `tabDocType State` WHERE `parent` = ? AND `custom` = 1 ORDER BY `creation` DESC",
        ),
    ];
    let name = meta.name.clone();
    for (child_doctype, fieldname, sql) in SOURCES {
        // `ignore_ddl=True`: the column `custom` was added later by a patch.
        let rows = match karat_db::sql(&mut ctx.db, sql, &[Value::from(name.as_str())]).await {
            Ok(rows) => rows,
            Err(e) if e.is_missing_table_or_column() => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let order_raw = match meta.get(&format!("{fieldname}_order")) {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let Some(list) = meta.child_list_mut(fieldname) else {
            continue;
        };
        for r in rows {
            append_child(
                list,
                child_doctype,
                without_doctype(r),
                &name,
                fieldname,
                None,
            );
        }
        // `order = json.loads(self.get(f"{fieldname}_order") or "[]")`
        let order: Vec<serde_json::Value> = match order_raw {
            Some(raw) => match serde_json::from_str::<serde_json::Value>(&raw)
                .map_err(|e| MetaError::Json(e.to_string()))?
            {
                serde_json::Value::Array(a) => a,
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
        if !order.is_empty() {
            *list = reorder(std::mem::take(list), &order);
        }
    }
    Ok(())
}

/// Sort a list by the names in `order`, the rest (not mentioned) goes at the end in the original order.
fn reorder(list: Vec<MetaRow>, order: &[serde_json::Value]) -> Vec<MetaRow> {
    if order.len() > order_limit(list.len()) {
        return list;
    }
    // `name_map = {d.name: d for d in ...}`: the last name wins.
    let mut name_map: IndexMap<String, usize> = IndexMap::new();
    for (i, d) in list.iter().enumerate() {
        name_map.insert(d.name().unwrap_or_default().to_owned(), i);
    }
    let mut picked: Vec<usize> = order
        .iter()
        .filter_map(|n| n.as_str())
        .filter_map(|n| name_map.get(n).copied())
        .collect();
    let named: HashSet<usize> = picked.iter().copied().collect();
    picked.extend((0..list.len()).filter(|i| !named.contains(i)));
    picked
        .into_iter()
        .filter_map(|i| list.get(i).cloned())
        .collect()
}

/// `Meta.check_if_large_table`, the size part. `Some(true)` only means that the estimated row count is above the
/// threshold; the age of the rows is checked by [`check_recent_row`].
async fn check_table_size(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    let large = !meta.istable()
        && schema::table_exists(ctx, &meta.name).await?
        && schema::estimate_count(ctx, &meta.name).await? > LARGE_TABLE_SIZE_THRESHOLD;
    meta.is_large_table = Some(large);
    Ok(())
}

/// `Meta.check_if_large_table`, the age part: a large table whose newest row is older than 30 days does not count as
/// large.
///
/// The only read of the meta loader on a document table, so it must not happen inside [`crate::cache::FreshRead`]
/// (K-M6-98): its detached connection could queue behind an ALTER that waits for this very request transaction, and
/// MariaDB does not see that cycle. An open request transaction already holds its own lock. A request without a
/// transaction holds no lock at all and reads through a connection from the transaction pool, like
/// [`karat_db::singles::get_detached`].
pub(crate) async fn check_recent_row(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if meta.is_large_table != Some(true) {
        return Ok(());
    }
    let stmt = Query::select()
        .column("creation")
        .from(Alias::new(karat_db::table_name(&meta.name)))
        .order_by("creation", Order::Desc)
        .limit(1)
        .to_owned();
    let rows = if ctx.db.in_transaction() {
        karat_db::qb::select(&mut ctx.db, &stmt).await?
    } else {
        let mut tx = karat_core::Tx::new(ctx.site.pool.clone());
        let rows = karat_db::qb::select(&mut tx, &stmt).await;
        tx.rollback_and_chain()
            .await
            .map_err(karat_db::DbError::from)?;
        rows?
    };
    // `datetime.now()` of the Python process: local time of the oracle container (UTC), not the System Settings time
    // zone.
    let now = ctx.clock.now_utc();
    let threshold = time::PrimitiveDateTime::new(now.date(), now.time())
        - time::Duration::days(LARGE_TABLE_RECENCY_DAYS);
    meta.is_large_table = Some(newest_is_recent(&rows, threshold));
    Ok(())
}

/// The latest `creation` is newer than `threshold`. NULL counts as new: `get_datetime(None)` = now.
fn newest_is_recent(rows: &[Row], threshold: time::PrimitiveDateTime) -> bool {
    match rows.first().and_then(|r| r.get("creation")) {
        Some(Value::Datetime(recent)) => *recent > threshold,
        Some(Value::Null) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn age_of_newest_row() {
        let date = time::Date::from_calendar_date(2026, time::Month::December, 1).unwrap();
        let limit = time::PrimitiveDateTime::new(date, time::Time::MIDNIGHT);
        let day = time::Duration::DAY;
        for (creation, new) in [
            (Value::Datetime(limit + day), true),
            (Value::Datetime(limit - day), false),
            (Value::Null, true),
        ] {
            let rows = [Row::from_iter([("creation".to_owned(), creation)])];
            assert_eq!(newest_is_recent(&rows, limit), new, "{rows:?}");
        }
        assert!(!newest_is_recent(&[], limit));
    }

    fn row(name: &str, idx: i64) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("name".into(), Value::from(name));
        v.insert("idx".into(), Value::Int(idx));
        MetaRow::new("DocType Link", v)
    }

    #[test]
    fn append_child_sets_parent_and_idx() {
        let mut list = Vec::new();
        let mut v = IndexMap::new();
        v.insert("name".into(), Value::from("cf"));
        v.insert("docstatus".into(), Value::Int(0));
        v.insert("idx".into(), Value::Int(0));
        v.insert("fieldname".into(), Value::from("x"));
        v.insert("is_custom_field".into(), Value::Int(1));
        let cols: Vec<String> = [
            "name",
            "docstatus",
            "parent",
            "parentfield",
            "parenttype",
            "idx",
            "in_filter",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        append_child(&mut list, "DocField", v, "KT", "fields", Some(&cols));
        let keys: Vec<&str> = list[0].values.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "docstatus",
                "idx",
                "fieldname",
                "is_custom_field",
                "parent",
                "parentfield",
                "parenttype",
                "in_filter"
            ]
        );
        // idx 0 -> position in the list.
        assert_eq!(list[0].get_int("idx"), 1);
        assert_eq!(list[0].get_str("parenttype"), Some("DocType"));
        let json = list[0].to_json(true);
        assert!(!json.contains_key("in_filter"));
    }

    #[test]
    fn property_setter_doctype_tables() {
        let mut meta = DocMeta::new("X");
        meta.links.push(row("l1", 1));
        // Falsy value: the table is emptied.
        set_table_property(&mut meta, "links", &Value::from("")).unwrap();
        assert!(meta.links.is_empty());
        meta.links.push(row("l1", 1));
        set_table_property(&mut meta, "links", &Value::Int(0)).unwrap();
        assert!(meta.links.is_empty());
        set_table_property(&mut meta, "links", &Value::Time(time::Duration::ZERO)).unwrap();
        // Text: TypeError at `value["doctype"] = doctype`.
        let err = set_table_property(&mut meta, "fields", &Value::from("[]")).unwrap_err();
        let MetaError::Py { exc, message } = err else {
            panic!("not a MetaError::Py");
        };
        assert_eq!(exc, ExcType::TypeError);
        assert_eq!(message, "'str' object does not support item assignment");
        // Not iterable: `raise ValueError` without a message.
        for v in [Value::Int(1), Value::Float(2.5)] {
            let MetaError::Py { exc, message } =
                set_table_property(&mut meta, "permissions", &v).unwrap_err()
            else {
                panic!("not a MetaError::Py");
            };
            assert_eq!((exc, message.as_str()), (ExcType::ValueError, ""));
        }
        let fe: karat_core::FrappeError = set_table_property(&mut meta, "states", &Value::Int(1))
            .unwrap_err()
            .into();
        assert_eq!(fe.exception_line(), "ValueError");
        assert_eq!(fe.http_status_code(), 500);
    }

    #[test]
    fn reserved_is_complete() {
        for k in [
            "meta",
            "permitted_fieldnames",
            "_weakref",
            "doctype",
            "flags",
        ] {
            assert!(is_reserved(k), "{k}");
        }
        assert!(!is_reserved("label"));
    }

    #[test]
    fn reorder_by_links_order() {
        let list = vec![row("a", 1), row("b", 2), row("c", 3)];
        let order = vec![
            serde_json::json!("c"),
            serde_json::json!("x"),
            serde_json::json!("a"),
        ];
        let out = reorder(list, &order);
        let names: Vec<&str> = out.iter().filter_map(MetaRow::name).collect();
        assert_eq!(names, ["c", "a", "b"]);
        // idx is not rewritten.
        assert_eq!(out[0].get_int("idx"), 3);
    }

    /// Duplicate names in `links_order` and the like duplicate their rows as upstream, up to [`order_limit`].
    #[test]
    fn duplicate_order_is_limited() {
        let list = || vec![row("x", 1), row("y", 2), row("z", 3)];
        let names = |rows: &[MetaRow]| -> Vec<String> {
            rows.iter()
                .map(|r| r.name().unwrap_or_default().to_owned())
                .collect()
        };
        let order = |n: usize| vec![serde_json::Value::from("y"); n];
        assert_eq!(names(&reorder(list(), &order(2))), ["y", "y", "x", "z"]);
        let max = order_limit(3);
        assert_eq!(reorder(list(), &order(max)).len(), max + 2);
        assert_eq!(names(&reorder(list(), &order(max + 1))), ["x", "y", "z"]);
    }
}
