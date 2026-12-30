//! Back link checks on delete and cancel (FR-DOC-11, docs/m3/delete.md 2.3–2.5): port of
//! `frappe/model/delete_doc.py:get_linked_docs`, `check_if_doc_is_linked`, `get_dynamic_linked_docs`,
//! `check_if_doc_is_dynamically_linked`, `raise_link_exists_exception`,
//! `frappe/model/rename_doc.py:get_link_fields`,
//! `frappe/model/dynamic_links.py:get_dynamic_link_map`/`get_dynamic_links`/`fetch_distinct_link_doctypes`, and
//! `frappe/model/document.py:check_no_back_links_exist`.
//!
//! - Static links: the three `get_link_fields` queries with exactly the same SQL and **without** `ORDER BY` (the
//!   message order follows the MariaDB query plan, delete.md pitfall 2), cached per request like
//!   `frappe.flags.link_fields`. Delete does not filter `docstatus`; Cancel takes only submitted referrers, skips
//!   `amended_from`, and respects the document attribute `ignore_linked_doctypes` (`doc.get(...)`, not `flags`: set
//!   by `Document.update` from the client body or by the controller; Python semantics in [`ignored_for_cancel`] and
//!   [`ignore_contains`]).
//! - Dynamic links: the map is built per request from `select distinct <options>`; the oracle keeps that result in
//!   the Redis cache `dynamic_link_map::<doctype>::<field>` (12 hours), which `Document._get_link_doctype`
//!   invalidates every time a document with a Dynamic Link is saved with a new DocType, so over HTTP the result is
//!   the same unless the oracle cache is stale (raw SQL, internal inserts with `ignore_links`). Number DEV-26 was
//!   reserved for that difference and is not used (preamble of `docs/deviations.md`). Delete `docstatus<>2`, Cancel
//!   `=1`, Submission Queue + Delete `status='Queued'`, child rows report their parent with `at Row: <idx>`.
//! - `ignore_links_on_delete` is read from the site's hooks manifest ([`guard::hooks`]).
//! - Messages use [`karat_core::urls::get_link_to_form`]: a trailing space for an empty `row`, two spaces for
//!   Single.

use crate::{DocState, guard, pyval};
use karat_core::urls::get_link_to_form;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_meta::MetaError;
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Arc;

/// The `method` argument of `get_linked_docs`/`get_dynamic_linked_docs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkMethod {
    Delete,
    Cancel,
}

impl LinkMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            LinkMethod::Delete => "Delete",
            LinkMethod::Cancel => "Cancel",
        }
    }
}

/// One `get_link_fields(doctype)` row: a Link field (DocField, Custom Field, or Property Setter `options`) that
/// refers to that DocType.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkField {
    pub parent: String,
    pub fieldname: String,
    pub issingle: bool,
}

/// One `get_dynamic_links()` row: a Dynamic Link field with its DocType field (`options`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynLinkField {
    pub parent: String,
    pub fieldname: String,
    pub options: String,
}

/// `{"doc", "reference_doctype", "reference_docname"[, "at_position"]}` as returned by `get_linked_docs` /
/// `get_dynamic_linked_docs`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedDoc {
    pub doc: String,
    pub reference_doctype: String,
    /// `item.name` as is: a number for an autoincrement DocType, text when it comes from the `parent` column.
    pub reference_docname: Value,
    /// `"at Row: <idx>"` for a Dynamic Link child row, otherwise empty.
    pub at_position: String,
}

/// `LinkedDocumentsOverflow`: a search with a `limit` reached it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkedDocumentsOverflow;

/// `frappe.flags.link_fields` (per request).
#[derive(Debug, Default)]
struct LinkFieldsCache(HashMap<String, Arc<Vec<LinkField>>>);

/// `frappe.local.dynamic_link_map` (per request): target DocType -> the Dynamic Link fields that ever referred to
/// it.
#[derive(Debug, Default, Clone)]
pub struct DynamicLinkMap(pub HashMap<String, Vec<DynLinkField>>);

const VIRTUAL_DOCTYPES_SQL: &str =
    "SELECT `name` FROM `tabDocType` WHERE `is_virtual`=1 ORDER BY `creation` DESC";

const STANDARD_LINK_FIELDS_SQL: &str = "SELECT `tabDocField`.`parent`,`tabDocField`.`fieldname`,`tabDocType`.`issingle` `issingle` \
FROM `tabDocField` JOIN `tabDocType` ON `tabDocField`.`parent`=`tabDocType`.`name` \
WHERE `tabDocField`.`options`=? AND `tabDocField`.`fieldtype`='Link' AND `tabDocType`.`is_virtual`=0 AND `tabDocField`.`is_virtual`=0";

/// `select ... from tabDocField, tabDocType` and Custom Field (`dynamic_links.py:dynamic_link_queries`).
const DYNAMIC_LINK_QUERIES: [&str; 2] = [
    "select `tabDocField`.parent, `tabDocType`.read_only, `tabDocType`.in_create, `tabDocField`.fieldname, \
`tabDocField`.options from `tabDocField`, `tabDocType` where `tabDocField`.fieldtype='Dynamic Link' and \
`tabDocType`.`name`=`tabDocField`.parent and `tabDocType`.is_virtual = 0 and `tabDocField`.is_virtual = 0 \
order by `tabDocType`.read_only, `tabDocType`.in_create",
    "select `tabCustom Field`.dt as parent, `tabDocType`.read_only, `tabDocType`.in_create, \
`tabCustom Field`.fieldname, `tabCustom Field`.options from `tabCustom Field`, `tabDocType` where \
`tabCustom Field`.fieldtype='Dynamic Link' and `tabDocType`.`name`=`tabCustom Field`.dt \
order by `tabDocType`.read_only, `tabDocType`.in_create",
];

/// `NOT IN (?, ?, ...)` for the list of virtual DocTypes (empty: no clause, like `if virtual_doctypes:`).
fn not_in_clause(column: &str, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    let marks = vec!["?"; n].join(",");
    format!(" AND {column} NOT IN ({marks})")
}

/// The Custom Field and Property Setter SQL of `get_link_fields` (`rename_doc.py` 486–500) for `n` virtual
/// DocTypes.
fn custom_link_fields_sql(n_virtual: usize) -> (String, String) {
    let cf = format!(
        "SELECT `dt` `parent`,`fieldname`,(SELECT `tabDocType`.`issingle` FROM `tabDocType` WHERE `tabDocType`.`name`=`tabCustom Field`.`dt`) `issingle` \
FROM `tabCustom Field` WHERE `options`=? AND `fieldtype`='Link' AND `is_virtual`=0{}",
        not_in_clause("`dt`", n_virtual)
    );
    let ps = format!(
        "SELECT `doc_type` `parent`,`field_name` `fieldname`,(SELECT `tabDocType`.`issingle` FROM `tabDocType` WHERE `tabDocType`.`name`=`tabProperty Setter`.`doc_type`) `issingle` \
FROM `tabProperty Setter` WHERE `property`='options' AND `value`=? AND NOT `field_name` IS NULL{}",
        not_in_clause("`doc_type`", n_virtual)
    );
    (cf, ps)
}

fn row_str(row: &karat_db::Row, key: &str) -> String {
    row.get(key).map(pyval::cstr).unwrap_or_default()
}

/// `rename_doc.get_link_fields(doctype)`: DocField, then Custom Field, then Property Setter (DB order), cached per
/// request.
pub async fn get_link_fields(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<Vec<LinkField>>> {
    if let Some(found) = ctx
        .ext
        .get::<LinkFieldsCache>()
        .and_then(|c| c.0.get(doctype))
    {
        return Ok(found.clone());
    }
    let dt = Value::from(doctype);
    let virtual_doctypes: Vec<Value> = karat_db::sql(&mut ctx.db, VIRTUAL_DOCTYPES_SQL, &[])
        .await?
        .iter()
        .filter_map(|r| r.get("name").cloned())
        .collect();
    let mut out = Vec::new();
    let mut push_rows = |rows: Vec<karat_db::Row>| {
        for r in rows {
            out.push(LinkField {
                parent: row_str(&r, "parent"),
                fieldname: row_str(&r, "fieldname"),
                issingle: r.get("issingle").is_some_and(pyval::truthy),
            });
        }
    };
    push_rows(
        karat_db::sql(
            &mut ctx.db,
            STANDARD_LINK_FIELDS_SQL,
            std::slice::from_ref(&dt),
        )
        .await?,
    );
    let (cf_sql, ps_sql) = custom_link_fields_sql(virtual_doctypes.len());
    let mut params = vec![dt];
    params.extend(virtual_doctypes);
    push_rows(karat_db::sql(&mut ctx.db, &cf_sql, &params).await?);
    push_rows(karat_db::sql(&mut ctx.db, &ps_sql, &params).await?);
    let found = Arc::new(out);
    if ctx.ext.get::<LinkFieldsCache>().is_none() {
        ctx.ext.insert(LinkFieldsCache::default());
    }
    if let Some(cache) = ctx.ext.get_mut::<LinkFieldsCache>() {
        cache.0.insert(doctype.to_owned(), found.clone());
    }
    Ok(found)
}

/// MariaDB 1146 (`ER_NO_SUCH_TABLE`): `frappe.db.TableMissingError`.
fn is_table_missing(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| m.number() == 1146),
        _ => false,
    }
}

/// `get_dynamic_link_map()`: built once per request. A Single is always mapped to its own name; other DocTypes to
/// every distinct value of the `options` column (`TableMissingError` is swallowed).
pub async fn get_dynamic_link_map(ctx: &mut Ctx) -> FrappeResult<Arc<DynamicLinkMap>> {
    if let Some(map) = ctx.ext.get::<Arc<DynamicLinkMap>>() {
        return Ok(map.clone());
    }
    let mut fields = Vec::new();
    for query in DYNAMIC_LINK_QUERIES {
        for r in karat_db::sql(&mut ctx.db, query, &[]).await? {
            fields.push(DynLinkField {
                parent: row_str(&r, "parent"),
                fieldname: row_str(&r, "fieldname"),
                options: row_str(&r, "options"),
            });
        }
    }
    let mut map: HashMap<String, Vec<DynLinkField>> = HashMap::new();
    for df in fields {
        let meta = karat_meta::get_meta(ctx, &df.parent).await?;
        if meta.issingle() {
            map.entry(meta.name.clone()).or_default().push(df);
            continue;
        }
        // `fetch_distinct_link_doctypes`: the oracle reads a 12-hour Redis cache (invalidated by `_get_link_doctype`),
        // Karat reads directly; without a stale cache there is no difference (DEV-26 reserved, not used; see the
        // module preamble).
        let sql = format!(
            "select distinct {} from {}",
            karat_db::quote_ident(&df.options),
            karat_db::quote_ident(&karat_db::table_name(&df.parent))
        );
        let rows = match karat_db::sql(&mut ctx.db, &sql, &[]).await {
            Ok(rows) => rows,
            Err(e) if is_table_missing(&e) => continue,
            Err(e) => return Err(e.into()),
        };
        for r in rows {
            // The key `None` also exists in the oracle, but never equals `doc.doctype`.
            match r.get(&df.options) {
                None | Some(Value::Null) => {}
                Some(v) => map.entry(pyval::cstr(v)).or_default().push(df.clone()),
            }
        }
    }
    let map = Arc::new(DynamicLinkMap(map));
    ctx.ext.insert(map.clone());
    Ok(map)
}

/// `frappe.get_hooks("ignore_links_on_delete")`.
pub async fn ignore_links_on_delete(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let hooks = guard::hooks(ctx).await?;
    Ok(hooks
        .strs("ignore_links_on_delete")
        .into_iter()
        .map(str::to_owned)
        .collect())
}

/// The row loop body of `get_linked_docs` (delete_doc.py 382–405) for one query result row:
/// `Some((reference_doctype, reference_docname))` when that row blocks the delete/cancel.
#[allow(clippy::too_many_arguments)]
pub fn keep_linked_row(
    method: LinkMethod,
    link_dt: &str,
    doc_doctype: &str,
    doc_name: &Value,
    item_name: &Value,
    item_parent: Option<&Value>,
    item_parenttype: Option<&Value>,
    docstatus: i64,
    ignored: &[String],
) -> Option<(String, Value)> {
    // `getattr(item, "parent", None)`, then `item.parenttype if item_parent else link_dt`.
    let parent = item_parent.filter(|p| pyval::truthy(p));
    let linked_parent_doctype = match parent {
        Some(_) => item_parenttype.map(pyval::cstr).unwrap_or_default(),
        None => link_dt.to_owned(),
    };
    if ignored.contains(&linked_parent_doctype) {
        return None;
    }
    if method != LinkMethod::Delete && (method != LinkMethod::Cancel || docstatus != 1) {
        return None;
    }
    let reference = parent.unwrap_or(item_name);
    if link_dt == doc_doctype && pyval::py_eq(reference, doc_name) {
        return None;
    }
    Some((linked_parent_doctype, reference.clone()))
}

/// The document attribute key that `get_linked_docs`/`get_dynamic_linked_docs` read
/// (`doc.get("ignore_linked_doctypes")`).
pub const IGNORE_LINKED_DOCTYPES: &str = "ignore_linked_doctypes";

/// `ignored_doctypes.update(v)` in `get_linked_docs` (delete_doc.py 339–340, review finding L2-01): only when `v`
/// is truthy. `set.update` iterates over `v`: list/tuple -> its elements (an element that is not a `str` never
/// equals a DocType name; list/dict -> `TypeError` unhashable), `str` -> its characters, dict -> its keys; other
/// values -> `TypeError` `'<type>' object is not iterable` (the Python 3.14 message in the oracle).
pub fn ignored_for_cancel(v: Option<&Value>) -> FrappeResult<Vec<String>> {
    let Some(v) = v.filter(|v| pyval::truthy(v)) else {
        return Ok(Vec::new());
    };
    let type_error = |m: String| FrappeError::new(ExcType::TypeError, m);
    Ok(match v {
        Value::Str(s) | Value::Json(Json::String(s)) => s.chars().map(String::from).collect(),
        Value::Json(Json::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Json::String(s) => out.push(s.clone()),
                    Json::Array(_) | Json::Object(_) => {
                        let t = pyval::py_type_name(&Value::Json(item.clone()));
                        return Err(type_error(format!(
                            "cannot use '{t}' as a set element (unhashable type: '{t}')"
                        )));
                    }
                    _ => {}
                }
            }
            out
        }
        Value::Json(Json::Object(map)) => map.keys().cloned().collect(),
        other => {
            return Err(type_error(format!(
                "'{}' object is not iterable",
                pyval::py_type_name(other)
            )));
        }
    })
}

/// `doctype in (doc.get("ignore_linked_doctypes") or [])` in `get_dynamic_linked_docs` (delete_doc.py 432–436,
/// 490): `str` -> substring, list -> element membership, dict -> keys; other values -> `TypeError`
/// `argument of type '<type>' is not a container or iterable` (Python 3.14).
pub fn ignore_contains(v: Option<&Value>, doctype: &str) -> FrappeResult<bool> {
    let Some(v) = v.filter(|v| pyval::truthy(v)) else {
        return Ok(false);
    };
    Ok(match v {
        Value::Str(s) | Value::Json(Json::String(s)) => s.contains(doctype),
        Value::Json(Json::Array(items)) => items.iter().any(|i| i.as_str() == Some(doctype)),
        Value::Json(Json::Object(map)) => map.contains_key(doctype),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "argument of type '{}' is not a container or iterable",
                    pyval::py_type_name(other)
                ),
            ));
        }
    })
}

/// `get_linked_docs(doc, method, limit)` (delete_doc.py 330–411).
pub async fn get_linked_docs(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
    limit: Option<usize>,
) -> FrappeResult<Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>> {
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let link_fields = get_link_fields(ctx, &doctype).await?;
    let mut ignored: Vec<String> = Vec::new();
    if method == LinkMethod::Cancel {
        ignored.extend(ignored_for_cancel(st.doc.get(IGNORE_LINKED_DOCTYPES))?);
    }
    if method == LinkMethod::Delete {
        ignored.extend(ignore_links_on_delete(ctx).await?);
    }
    let limit = limit.filter(|l| *l > 0);
    let mut linked = Vec::new();
    for lf in link_fields.iter() {
        if ignored.contains(&lf.parent)
            || (lf.fieldname == "amended_from" && method == LinkMethod::Cancel)
        {
            continue;
        }
        let meta = match karat_meta::get_meta(ctx, &lf.parent).await {
            Ok(m) => m,
            // `except frappe.DoesNotExistError: frappe.clear_last_message(); continue`: Karat's meta error message
            // is still pending in the error (not in `message_log` yet), so there is nothing to drop.
            Err(MetaError::NotFound { .. }) => continue,
            Err(e) => return Err(e.into()),
        };
        if lf.issingle {
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `value` FROM `tabSingles` WHERE `doctype`=? AND `field`=?",
                &[
                    Value::from(lf.parent.as_str()),
                    Value::from(lf.fieldname.as_str()),
                ],
            )
            .await?;
            let value = rows
                .first()
                .and_then(|r| r.get("value").cloned())
                .unwrap_or(Value::Null);
            if pyval::py_eq(&value, &name) {
                linked.push(LinkedDoc {
                    doc: pyval::cstr(&name),
                    reference_doctype: lf.parent.clone(),
                    reference_docname: Value::from(lf.parent.as_str()),
                    at_position: String::new(),
                });
            }
            continue;
        }
        let mut cols = vec!["`name`", "`docstatus`"];
        if meta.istable() {
            cols.extend(["`parent`", "`parenttype`"]);
        }
        if limit.is_some_and(|l| linked.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        let sql = format!(
            "SELECT {} FROM {} WHERE {}=?{}",
            cols.join(","),
            karat_db::quote_ident(&karat_db::table_name(&lf.parent)),
            karat_db::quote_ident(&lf.fieldname),
            limit.map(|l| format!(" LIMIT {l}")).unwrap_or_default()
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(&name)).await?;
        if limit.is_some_and(|l| rows.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        for item in &rows {
            let docstatus = item
                .get("docstatus")
                .map(crate::docstatus::docstatus_from_value)
                .transpose()?
                .unwrap_or(0);
            let item_name = item.get("name").cloned().unwrap_or(Value::Null);
            if let Some((ref_dt, ref_name)) = keep_linked_row(
                method,
                &lf.parent,
                &doctype,
                &name,
                &item_name,
                item.get("parent"),
                item.get("parenttype"),
                docstatus,
                &ignored,
            ) {
                linked.push(LinkedDoc {
                    doc: pyval::cstr(&name),
                    reference_doctype: ref_dt,
                    reference_docname: ref_name,
                    at_position: String::new(),
                });
            }
        }
    }
    Ok(Ok(linked))
}

/// `DocStatus(x)` for a raw `tabSingles` value (text): `int(x)`, `None` -> `TypeError`.
fn singles_docstatus(v: Option<&Value>) -> FrappeResult<i64> {
    match v {
        None | Some(Value::Null) => Err(FrappeError::new(
            ExcType::TypeError,
            "int() argument must be a string, a bytes-like object or a real number, not 'NoneType'",
        )),
        Some(v) => crate::docstatus::docstatus_from_value(v),
    }
}

/// The `docstatus` filter of the dynamic query (delete_doc.py 469–478): `(clause, Queued status)`.
pub fn dynamic_filter(method: LinkMethod, parent: &str) -> (&'static str, bool) {
    let queued = parent == "Submission Queue" && method == LinkMethod::Delete;
    let clause = match method {
        LinkMethod::Delete => " AND `docstatus`<>2",
        LinkMethod::Cancel => " AND `docstatus`=1",
    };
    (clause, queued)
}

/// `get_dynamic_linked_docs(doc, method, limit)` (delete_doc.py 424–509).
pub async fn get_dynamic_linked_docs(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
    limit: Option<usize>,
) -> FrappeResult<Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>> {
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let map = get_dynamic_link_map(ctx).await?;
    let Some(fields) = map.0.get(&doctype) else {
        return Ok(Ok(Vec::new()));
    };
    let on_delete = ignore_links_on_delete(ctx).await?;
    let ignore_linked = st.doc.get(IGNORE_LINKED_DOCTYPES);
    // `dt in get_hooks(...) or (dt in ignore_linked_doctypes and method == "Cancel")`: membership is evaluated
    // first (also for Delete), so a value that cannot be iterated fails here.
    let skip = |dt: &str| -> FrappeResult<bool> {
        Ok(on_delete.iter().any(|d| d == dt)
            || (ignore_contains(ignore_linked, dt)? && method == LinkMethod::Cancel))
    };
    let limit = limit.filter(|l| *l > 0);
    let mut linked = Vec::new();
    for df in fields {
        if limit.is_some_and(|l| linked.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        if skip(&df.parent)? {
            continue;
        }
        let meta = karat_meta::get_meta(ctx, &df.parent).await?;
        if meta.issingle() {
            let refdoc = crate::load::singles_dict(ctx, &df.parent, false).await?;
            let same = |key: &str, want: &Value| {
                pyval::py_eq(refdoc.get(key).unwrap_or(&Value::Null), want)
            };
            if same(&df.options, &Value::from(doctype.as_str())) && same(&df.fieldname, &name) {
                let docstatus = singles_docstatus(refdoc.get("docstatus"))?;
                let hit = (method == LinkMethod::Delete && docstatus != 2)
                    || (method == LinkMethod::Cancel && docstatus == 1);
                if hit {
                    linked.push(LinkedDoc {
                        doc: pyval::cstr(&name),
                        reference_doctype: df.parent.clone(),
                        reference_docname: Value::from(df.parent.as_str()),
                        at_position: String::new(),
                    });
                }
            }
            continue;
        }
        let mut cols = vec!["`name`", "`docstatus`"];
        if meta.istable() {
            cols.extend(["`parent`", "`parenttype`", "`idx`"]);
        }
        let (docstatus_clause, queued) = dynamic_filter(method, &df.parent);
        let sql = format!(
            "SELECT {} FROM {} WHERE {}=? AND {}=?{}{}{}",
            cols.join(","),
            karat_db::quote_ident(&karat_db::table_name(&df.parent)),
            karat_db::quote_ident(&df.options),
            karat_db::quote_ident(&df.fieldname),
            if queued { " AND `status`='Queued'" } else { "" },
            docstatus_clause,
            limit.map(|l| format!(" LIMIT {l}")).unwrap_or_default()
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[Value::from(doctype.as_str()), name.clone()],
        )
        .await?;
        if limit.is_some_and(|l| rows.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        for refdoc in &rows {
            let docstatus = refdoc
                .get("docstatus")
                .map(crate::docstatus::docstatus_from_value)
                .transpose()?
                .unwrap_or(0);
            let hit = (method == LinkMethod::Delete && docstatus != 2)
                || (method == LinkMethod::Cancel && docstatus == 1);
            if !hit {
                continue;
            }
            let get = |k: &str| refdoc.get(k).map(pyval::cstr).unwrap_or_default();
            let (reference_doctype, name_field) = if meta.istable() {
                (get("parenttype"), "parent")
            } else {
                (df.parent.clone(), "name")
            };
            if skip(&reference_doctype)? {
                continue;
            }
            let at_position = if meta.istable() {
                format!("at Row: {}", get("idx"))
            } else {
                String::new()
            };
            linked.push(LinkedDoc {
                doc: pyval::cstr(&name),
                reference_doctype,
                reference_docname: refdoc.get(name_field).cloned().unwrap_or(Value::Null),
                at_position,
            });
        }
    }
    Ok(Ok(linked))
}

/// The `raise_link_exists_exception` text from two links that are already built:
/// `{0} {1} is linked with {2} {3} {4}`, with `{2}` empty when `reference_doctype == reference_docname` (Single
/// hack).
pub fn link_exists_message(
    doctype: &str,
    doc_link: &str,
    reference_doctype: &str,
    reference_docname: &str,
    reference_link: &str,
    row: &str,
) -> String {
    let ref_dt = if reference_doctype == reference_docname {
        ""
    } else {
        reference_doctype
    };
    format!(
        "Cannot delete or cancel because {doctype} {doc_link} is linked with {ref_dt} {reference_link} {row}"
    )
}

/// `raise_link_exists_exception(doc, reference_doctype, reference_docname, row)`: `frappe.throw(...,
/// LinkExistsError)`.
pub fn raise_link_exists_exception(
    ctx: &mut Ctx,
    st: &DocState,
    reference_doctype: &str,
    reference_docname: &str,
    row: &str,
) -> FrappeError {
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let doctype = st.doc.doctype.clone();
    let doc_link = get_link_to_form(ctx, &doctype, Some(&name), Some(&name));
    let reference_link = get_link_to_form(
        ctx,
        reference_doctype,
        Some(reference_docname),
        Some(reference_docname),
    );
    let msg = link_exists_message(
        &doctype,
        &doc_link,
        reference_doctype,
        reference_docname,
        &reference_link,
        row,
    );
    ctx.throw(ExcType::LinkExistsError, msg)
}

/// A result without `limit` never overflows.
fn unbounded(r: Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>) -> FrappeResult<Vec<LinkedDoc>> {
    r.map_err(|_| FrappeError::internal("LinkedDocumentsOverflow without a limit"))
}

/// `check_if_doc_is_linked(doc, method)`: only `links[0]` is reported.
pub async fn check_if_doc_is_linked(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
) -> FrappeResult<()> {
    let links = unbounded(get_linked_docs(ctx, st, method, None).await?)?;
    match links.first() {
        Some(link) => Err(raise_link_exists_exception(
            ctx,
            st,
            &link.reference_doctype,
            &pyval::cstr(&link.reference_docname),
            "",
        )),
        None => Ok(()),
    }
}

/// `check_if_doc_is_dynamically_linked(doc, method)`.
pub async fn check_if_doc_is_dynamically_linked(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
) -> FrappeResult<()> {
    let links = unbounded(get_dynamic_linked_docs(ctx, st, method, None).await?)?;
    match links.first() {
        Some(link) => Err(raise_link_exists_exception(
            ctx,
            st,
            &link.reference_doctype,
            &pyval::cstr(&link.reference_docname),
            &link.at_position,
        )),
        None => Ok(()),
    }
}

/// `Document.check_no_back_links_exist()` (document.py 1903–1909): after `on_cancel`, skipped when
/// `flags.ignore_links`.
pub async fn check_no_back_links_exist(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.flags.ignore_links {
        return Ok(());
    }
    check_if_doc_is_linked(ctx, st, LinkMethod::Cancel).await?;
    check_if_doc_is_dynamically_linked(ctx, st, LinkMethod::Cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Value {
        Value::from(v)
    }

    fn keep(
        method: LinkMethod,
        link_dt: &str,
        item: (&str, Option<&str>, Option<&str>),
        docstatus: i64,
        ignored: &[&str],
    ) -> Option<(String, Value)> {
        let ignored: Vec<String> = ignored.iter().map(|x| (*x).to_owned()).collect();
        let parent = item.1.map(Value::from);
        let parenttype = item.2.map(Value::from);
        keep_linked_row(
            method,
            link_dt,
            "KT Simple",
            &s("s1"),
            &s(item.0),
            parent.as_ref(),
            parenttype.as_ref(),
            docstatus,
            &ignored,
        )
    }

    #[test]
    fn delete_without_docstatus_filter_cancel_only_submitted() {
        for ds in [0, 1, 2] {
            assert_eq!(
                keep(LinkMethod::Delete, "KT Parent", ("p1", None, None), ds, &[]),
                Some(("KT Parent".into(), "p1".into())),
                "delete docstatus {ds}"
            );
        }
        assert_eq!(
            keep(LinkMethod::Cancel, "KT Parent", ("p1", None, None), 0, &[]),
            None
        );
        assert_eq!(
            keep(LinkMethod::Cancel, "KT Parent", ("p1", None, None), 2, &[]),
            None
        );
        assert_eq!(
            keep(LinkMethod::Cancel, "KT Parent", ("p1", None, None), 1, &[]),
            Some(("KT Parent".into(), "p1".into()))
        );
    }

    #[test]
    fn child_reports_parent_and_self_references_skipped() {
        assert_eq!(
            keep(
                LinkMethod::Delete,
                "KT Types Tag",
                ("row1", Some("t1"), Some("KT Types")),
                0,
                &[]
            ),
            Some(("KT Types".into(), "t1".into()))
        );
        // `parenttype` is ignored (second check, against the parent).
        assert_eq!(
            keep(
                LinkMethod::Delete,
                "KT Types Tag",
                ("row1", Some("t1"), Some("KT Types")),
                0,
                &["KT Types"]
            ),
            None
        );
        // Reference to itself (same DocType, same name).
        assert_eq!(
            keep(LinkMethod::Delete, "KT Simple", ("s1", None, None), 0, &[]),
            None
        );
        assert_eq!(
            keep(LinkMethod::Delete, "KT Simple", ("s2", None, None), 0, &[]),
            Some(("KT Simple".into(), "s2".into()))
        );
        // empty parent: not treated as a child.
        assert_eq!(
            keep(
                LinkMethod::Delete,
                "KT Parent",
                ("p1", Some(""), Some("X")),
                0,
                &[]
            ),
            Some(("KT Parent".into(), "p1".into()))
        );
    }

    #[test]
    fn dynamic_filters() {
        assert_eq!(
            dynamic_filter(LinkMethod::Delete, "KT Types"),
            (" AND `docstatus`<>2", false)
        );
        assert_eq!(
            dynamic_filter(LinkMethod::Cancel, "KT Types"),
            (" AND `docstatus`=1", false)
        );
        assert_eq!(
            dynamic_filter(LinkMethod::Delete, "Submission Queue"),
            (" AND `docstatus`<>2", true)
        );
        assert_eq!(
            dynamic_filter(LinkMethod::Cancel, "Submission Queue"),
            (" AND `docstatus`=1", false)
        );
    }

    #[test]
    fn link_exists_messages() {
        let a = "<a href=\"u1\">s1</a>";
        let b = "<a href=\"u2\">p1</a>";
        assert_eq!(
            link_exists_message("KT Simple", a, "KT Parent", "p1", b, ""),
            format!("Cannot delete or cancel because KT Simple {a} is linked with KT Parent {b} ")
        );
        // Single: `{2}` empty, two spaces.
        assert_eq!(
            link_exists_message("KT Simple", a, "KT Single", "KT Single", b, ""),
            format!("Cannot delete or cancel because KT Simple {a} is linked with  {b} ")
        );
        assert_eq!(
            link_exists_message("KT Simple", a, "KT Types", "t1", b, "at Row: 3"),
            format!(
                "Cannot delete or cancel because KT Simple {a} is linked with KT Types {b} at Row: 3"
            )
        );
    }

    #[test]
    fn custom_field_sql_with_and_without_virtual() {
        let (cf, ps) = custom_link_fields_sql(0);
        assert!(cf.ends_with("`is_virtual`=0"));
        assert!(ps.ends_with("NOT `field_name` IS NULL"));
        let (cf, ps) = custom_link_fields_sql(2);
        assert!(cf.ends_with(" AND `dt` NOT IN (?,?)"));
        assert!(ps.ends_with(" AND `doc_type` NOT IN (?,?)"));
    }

    #[test]
    fn raw_single_docstatus() {
        assert_eq!(singles_docstatus(Some(&s("1"))).ok(), Some(1));
        assert_eq!(singles_docstatus(Some(&s("0"))).ok(), Some(0));
        assert_eq!(
            singles_docstatus(None).map_err(|e| e.exc).err(),
            Some(ExcType::TypeError)
        );
    }

    /// L2-01: `ignored_doctypes.update(doc.get("ignore_linked_doctypes"))` (oracle Python 3.14).
    #[test]
    fn ignore_linked_doctypes_static_cancel() {
        use serde_json::json;
        let j = |v: serde_json::Value| Value::Json(v);
        let ok = |v: Option<&Value>| ignored_for_cancel(v).unwrap();
        assert!(ok(None).is_empty());
        for falsy in [
            Value::Null,
            s(""),
            Value::Int(0),
            j(json!([])),
            j(json!({})),
            j(json!(false)),
        ] {
            assert!(ok(Some(&falsy)).is_empty());
        }
        assert_eq!(ok(Some(&j(json!(["KT Ref Doc", 1, null])))), ["KT Ref Doc"]);
        assert_eq!(ok(Some(&s("KT"))), ["K", "T"]);
        assert_eq!(ok(Some(&j(json!({"KT Ref Doc": 1})))), ["KT Ref Doc"]);
        let err = |v: Value| {
            let e = ignored_for_cancel(Some(&v)).unwrap_err();
            assert_eq!(e.exc, ExcType::TypeError);
            e.message
        };
        assert_eq!(err(Value::Int(5)), "'int' object is not iterable");
        assert_eq!(err(Value::Float(1.5)), "'float' object is not iterable");
        assert_eq!(err(j(json!(true))), "'bool' object is not iterable");
        assert_eq!(
            err(j(json!(["a", ["b"]]))),
            "cannot use 'list' as a set element (unhashable type: 'list')"
        );
        assert_eq!(
            err(j(json!([{"b": 1}]))),
            "cannot use 'dict' as a set element (unhashable type: 'dict')"
        );
    }

    /// L2-01: `df.parent in (doc.get("ignore_linked_doctypes") or [])` (oracle Python 3.14).
    #[test]
    fn ignore_linked_doctypes_dynamic_cancel() {
        use serde_json::json;
        let j = |v: serde_json::Value| Value::Json(v);
        let has = |v: &Value, dt: &str| ignore_contains(Some(v), dt).unwrap();
        assert!(!ignore_contains(None, "KT Types").unwrap());
        assert!(!has(&Value::Int(0), "KT Types"));
        assert!(has(&s("xKT Typesx"), "KT Types"));
        assert!(!has(&s("KT"), "KT Types"));
        assert!(has(&j(json!(["KT Types"])), "KT Types"));
        assert!(!has(&j(json!(["KT"])), "KT Types"));
        assert!(has(&j(json!({"KT Types": 0})), "KT Types"));
        let e = ignore_contains(Some(&Value::Int(5)), "KT Types").unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::TypeError,
                "argument of type 'int' is not a container or iterable"
            )
        );
    }
}
