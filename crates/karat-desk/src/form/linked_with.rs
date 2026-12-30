//! Linked documents for Desk's Cancel action (FR-DESK-3, S8 W11, M4-D8): `frappe/desk/form/linked_with.py`.
//!
//! - `get_submitted_linked_docs` (whitelisted, 20-54) and `collect_cancellation_blockers` (57-75);
//! - `SubmittableDocumentTree` (78-201): a level by level traversal of the submitted documents that refer to the root,
//!   only through submittable DocTypes (`get_link_sources`), with the limit `MAX_LINKED_DOCUMENTS_LISTED` and
//!   `truncated`;
//! - `get_child_tables_of_doctypes`, `get_references_across_doctypes(_by_link_field|_by_dynamic_link_field)`,
//!   `get_referencing_documents` (204-418, `LinkedDocumentsOverflow` from `model/delete_doc.py`);
//! - `cancel_all_linked_docs` (whitelisted, 424-459), `cancel_linked_doc`, `is_cancelled_in_background`,
//!   `keep_currently_linked`, `deduplicated`, `validate_linked_doc`, `get_exempted_doctypes`, and
//!   `process_linked_docs_in_dependency_order` (savepoint `process_linked_doc`, deferral on `DEFERRABLE_ERRORS`,
//!   `frappe.publish_progress`).
//!
//! The order of documents within one depth in the oracle comes from iterating a Python `set` (string hashes are seeded
//! per process), so it is not stable; Karat uses the order in which they are found (DB row order). Scenarios compare
//! `docs` without order.
//!
//! The queue path (`enqueue_discovery`/`enqueue_linked_docs_processing`: `docs=None`, more than
//! [`MAX_SYNCHRONOUS_LINKED_DOCS`], a root with `queue_in_background`, or a root graph above the list limit) is in
//! [`super::linked_job`].
//!
//! `capture_pending_side_effects`/`discard_side_effects_since` only restore `message_log`: the after-commit and
//! after-rollback queues of Karat's transaction (`AfterCommitQueue`, including after-commit realtime) have no truncate
//! API yet, and `frappe.flags.currently_saving` is private in `karat-doc` (handoff S8, note for karat-core/karat-doc).

use crate::client_write;
use crate::search::translate::Translator;
use indexmap::{IndexMap, IndexSet};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, py, run_list};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::pyval;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `MAX_LINKED_DOCUMENTS_LISTED`: list limit of `get_submitted_linked_docs` (more than this: empty + `truncated`).
pub const MAX_LINKED_DOCUMENTS_LISTED: usize = 500;
/// `MAX_SYNCHRONOUS_LINKED_DOCS`: above this, `cancel_all_linked_docs` moves to a job.
pub const MAX_SYNCHRONOUS_LINKED_DOCS: usize = 50;
/// Savepoint name per document in `process_linked_docs_in_dependency_order`.
const SAVE_POINT: &str = "process_linked_doc";

/// `str | list[str] | None`.
const STR_LIST_NONE: ParamType =
    ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::None]);
/// `str | list | None`.
pub(super) const STR_ANYLIST_NONE: ParamType =
    ParamType::Union(&[Atom::Str, Atom::List, Atom::None]);
/// `str | None`.
pub(super) const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);

/// One reference between DocTypes (`{"doctype", "fieldname", "doctype_fieldname"?, "is_child"}`).
#[derive(Debug, Clone, PartialEq)]
struct LinkInfo {
    doctype: String,
    fieldname: String,
    doctype_fieldname: Option<String>,
    is_child: bool,
}

/// The `action` argument for processing linked documents: `cancel_linked_doc` or `delete_linked_doc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Cancel,
    Delete,
}

impl Action {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Action::Cancel => "cancel",
            Action::Delete => "delete",
        }
    }
}

/// Document names per DocType (insertion order of a Python dict).
type DocsByType = IndexMap<String, Vec<Json>>;

/// Traversal failure: `LinkedDocumentsOverflow` or an ordinary exception.
#[derive(Debug)]
enum TreeError {
    Overflow,
    Frappe(FrappeError),
}

impl From<FrappeError> for TreeError {
    fn from(e: FrappeError) -> Self {
        TreeError::Frappe(e)
    }
}

/// Python hash key for a JSON value (`(doctype, name)` in a `set`/`dict`): `1 == 1.0 == True`, a str differs from a
/// number. `Err(type)` for unhashable values (list, dict).
pub(super) fn py_key(v: &Json) -> Result<String, &'static str> {
    Ok(match v {
        Json::Null => "N".into(),
        Json::Bool(b) => format!("n:{}", u8::from(*b)),
        Json::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => format!("n:{i}"),
            (None, Some(u), _) => format!("n:{u}"),
            (None, None, Some(f)) if f.fract() == 0.0 && f.abs() < 9.0e15 => {
                format!("n:{}", f as i64)
            }
            (None, None, Some(f)) => format!("f:{}", karat_core::json::py_float_repr(f)),
            _ => format!("n:{n}"),
        },
        Json::String(s) => format!("s:{s}"),
        Json::Array(_) => return Err("list"),
        Json::Object(_) => return Err("dict"),
    })
}

/// Python's `a == b` on JSON values (numbers across types, `True == 1`).
fn py_eq(a: &Json, b: &Json) -> bool {
    let num = |v: &Json| match v {
        Json::Bool(b) => Some(f64::from(u8::from(*b))),
        Json::Number(n) => n.as_f64(),
        _ => None,
    };
    if let (Some(x), Some(y)) = (num(a), num(b)) {
        if let (Some(i), Some(j)) = (a.as_i64(), b.as_i64()) {
            return i == j;
        }
        return x == y;
    }
    match (a, b) {
        (Json::Array(x), Json::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| py_eq(v, w)))
        }
        _ => a == b,
    }
}

/// Python's `item in container` for JSON values (`container` from `parse_json`).
fn py_in(item: &Json, container: &Json) -> FrappeResult<bool> {
    let type_error = |m: String| FrappeError::new(ExcType::TypeError, m);
    match container {
        Json::Array(items) => Ok(items.iter().any(|x| py_eq(item, x))),
        Json::String(s) => match item {
            Json::String(sub) => Ok(s.contains(sub.as_str())),
            other => Err(type_error(format!(
                "'in <string>' requires string as left operand, not {}",
                py::type_name(other)
            ))),
        },
        Json::Object(map) => match item {
            Json::String(k) => Ok(map.contains_key(k)),
            Json::Array(_) | Json::Object(_) => {
                let t = py::type_name(item);
                Err(type_error(format!(
                    "cannot use '{t}' as a dict key (unhashable type: '{t}')"
                )))
            }
            _ => Ok(false),
        },
        other => Err(type_error(format!(
            "argument of type '{}' is not a container or iterable",
            py::type_name(other)
        ))),
    }
}

/// `frappe.parse_json(v) or []`.
fn parse_or_empty(v: &Json) -> FrappeResult<Json> {
    let parsed = karat_core::json::parse_json(v)?;
    Ok(if py::truthy(&parsed) {
        parsed
    } else {
        Json::Array(Vec::new())
    })
}

fn row_str(row: &Row, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn row_json(row: &Row, key: &str) -> Json {
    row.get(key).map_or(Json::Null, Value::to_json)
}

/// `frappe.get_all(doctype, ...)` (without permissions, `limit_page_length=0` if not given).
pub(super) async fn get_all(
    ctx: &mut Ctx,
    doctype: &str,
    args: ExecuteArgs,
) -> FrappeResult<Vec<Row>> {
    Ok(run_list(&mut CtxEnv::new(ctx), doctype, args).await?)
}

/// `frappe.get_all(doctype, filters=..., pluck="name", order_by=None[, limit=...])`.
async fn pluck_names(
    ctx: &mut Ctx,
    doctype: &str,
    filters: Json,
    limit: Option<usize>,
) -> FrappeResult<Vec<Json>> {
    let mut args = ExecuteArgs::new()
        .set("filters", filters)
        .set("fields", json!(["name"]))
        .set("order_by", Json::Null);
    if let Some(l) = limit {
        args = args.set("limit", json!(l));
    }
    let rows = get_all(ctx, doctype, args).await?;
    Ok(rows.iter().map(|r| row_json(r, "name")).collect())
}

/// `get_exempted_doctypes()`: `list(frappe.get_hooks("auto_cancel_exempted_doctypes"))`.
async fn get_exempted_doctypes(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    Ok(hooks.list("auto_cancel_exempted_doctypes").to_vec())
}

/// `get_child_tables_of_doctypes(doctypes)`: `Table` fields (DocField, then Custom Field), per parent DocType.
async fn get_child_tables_of_doctypes(
    ctx: &mut Ctx,
    doctypes: &[String],
) -> FrappeResult<IndexMap<String, Vec<String>>> {
    let mut out: IndexMap<String, Vec<String>> = IndexMap::new();
    for (source, parent_col) in [("DocField", "parent"), ("Custom Field", "dt")] {
        let mut filters = vec![json!(["fieldtype", "=", "Table"])];
        if !doctypes.is_empty() {
            filters.push(json!([parent_col, "in", doctypes]));
        }
        let parent_field = if parent_col == "dt" {
            "dt as parent"
        } else {
            "parent"
        };
        let rows = get_all(
            ctx,
            source,
            ExecuteArgs::new()
                .set(
                    "fields",
                    json!([parent_field, "fieldname", "options as child_table"]),
                )
                .set("filters", Json::Array(filters))
                .set("order_by", Json::Null),
        )
        .await?;
        for r in rows {
            let parent = row_str(&r, "parent").unwrap_or_default();
            out.entry(parent)
                .or_default()
                .push(row_str(&r, "child_table").unwrap_or_default());
        }
    }
    Ok(out)
}

/// `get_references_across_doctypes_by_link_field(to_doctypes, limit_link_doctypes)`.
async fn references_by_link_field(
    ctx: &mut Ctx,
    to_doctypes: &[String],
    limit_link_doctypes: &[String],
) -> FrappeResult<IndexMap<String, Vec<LinkInfo>>> {
    let mut out: IndexMap<String, Vec<LinkInfo>> = IndexMap::new();
    for (source, parent_col) in [("DocField", "parent"), ("Custom Field", "dt")] {
        let mut filters = vec![json!(["fieldtype", "=", "Link"])];
        if !to_doctypes.is_empty() {
            filters.push(json!(["options", "in", to_doctypes]));
        }
        if !limit_link_doctypes.is_empty() {
            filters.push(json!([parent_col, "in", limit_link_doctypes]));
        }
        let parent_field = if parent_col == "dt" {
            "dt as parent"
        } else {
            "parent"
        };
        let rows = get_all(
            ctx,
            source,
            ExecuteArgs::new()
                .set(
                    "fields",
                    json!([parent_field, "fieldname", "options as linked_to"]),
                )
                .set("filters", Json::Array(filters)),
        )
        .await?;
        for r in rows {
            // `links_by_doctype[None]` is never read by `get_doctype_references` (the key is always a str).
            let Some(linked_to) = row_str(&r, "linked_to") else {
                continue;
            };
            out.entry(linked_to).or_default().push(LinkInfo {
                doctype: row_str(&r, "parent").unwrap_or_default(),
                fieldname: row_str(&r, "fieldname").unwrap_or_default(),
                doctype_fieldname: None,
                is_child: false,
            });
        }
    }
    Ok(out)
}

/// `get_references_across_doctypes_by_dynamic_link_field(to_doctypes, limit_link_doctypes)`: the target DocTypes are
/// read from the content of the DocType column of each Dynamic Link field (`distinct`); `ProgrammingError` is skipped.
async fn references_by_dynamic_link_field(
    ctx: &mut Ctx,
    to_doctypes: &[String],
    limit_link_doctypes: &[String],
) -> FrappeResult<IndexMap<String, Vec<LinkInfo>>> {
    let mut fields = Vec::new();
    for (source, parent_col) in [("DocField", "parent"), ("Custom Field", "dt")] {
        let mut filters = vec![json!(["fieldtype", "=", "Dynamic Link"])];
        if !limit_link_doctypes.is_empty() {
            filters.push(json!([parent_col, "in", limit_link_doctypes]));
        }
        let rows = get_all(
            ctx,
            source,
            ExecuteArgs::new()
                .set(
                    "fields",
                    json!([
                        format!("{parent_col} as doctype"),
                        "fieldname",
                        "options as doctype_fieldname"
                    ]),
                )
                .set("filters", Json::Array(filters))
                .set("order_by", Json::Null),
        )
        .await?;
        fields.extend(rows);
    }
    let mut out: IndexMap<String, Vec<LinkInfo>> = IndexMap::new();
    for r in fields {
        let doctype = row_str(&r, "doctype").unwrap_or_default();
        let fieldname = row_str(&r, "fieldname").unwrap_or_default();
        // A Dynamic Link field always has `options` (DocType validation `check_dynamic_link_options`).
        let Some(doctype_fieldname) = row_str(&r, "doctype_fieldname") else {
            continue;
        };
        let filters = if to_doctypes.is_empty() {
            json!([])
        } else {
            json!([[doctype_fieldname, "in", to_doctypes]])
        };
        let res = get_all(
            ctx,
            &doctype,
            ExecuteArgs::new()
                .set("fields", json!([doctype_fieldname]))
                .set("filters", filters)
                .set("distinct", json!(1)),
        )
        .await;
        let rows = match res {
            Ok(rows) => rows,
            Err(e) if e.exc.is_a(ExcType::ProgrammingError) => continue,
            Err(e) => return Err(e),
        };
        for row in rows {
            let linked_to = row_json(&row, &doctype_fieldname);
            if !py::truthy(&linked_to) {
                continue;
            }
            out.entry(py::str_of(&linked_to))
                .or_default()
                .push(LinkInfo {
                    doctype: doctype.clone(),
                    fieldname: fieldname.clone(),
                    doctype_fieldname: Some(doctype_fieldname.clone()),
                    is_child: false,
                });
        }
    }
    Ok(out)
}

/// `get_references_across_doctypes(to_doctypes, limit_link_doctypes)`: link and dynamic link references per target
/// DocType; `is_child` if the referring DocType is a child table of one of the parents.
async fn get_references_across_doctypes(
    ctx: &mut Ctx,
    to_doctypes: &[String],
    limit_link_doctypes: &[String],
) -> FrappeResult<IndexMap<String, Vec<LinkInfo>>> {
    let child_tables = get_child_tables_of_doctypes(ctx, limit_link_doctypes).await?;
    let all_child_tables: Vec<String> = child_tables.values().flatten().cloned().collect();
    let mut limit = limit_link_doctypes.to_vec();
    if !limit_link_doctypes.is_empty() {
        limit.extend(all_child_tables.iter().cloned());
    }
    let mut references = references_by_link_field(ctx, to_doctypes, &limit).await?;
    for (k, v) in references_by_dynamic_link_field(ctx, to_doctypes, &limit).await? {
        references.entry(k).or_default().extend(v);
    }
    for link in references.values_mut().flatten() {
        link.is_child = all_child_tables.contains(&link.doctype);
    }
    Ok(references)
}

/// `get_referencing_documents(reference_doctype, reference_names, link_info, get_parent_if_child_table_doc=True,
/// parent_filters=[("docstatus", "=", 1)], allowed_parents=..., limit=...)`.
async fn get_referencing_documents(
    ctx: &mut Ctx,
    reference_doctype: &str,
    reference_names: &[Json],
    link: &LinkInfo,
    allowed_parents: &[String],
    limit: Option<usize>,
) -> Result<DocsByType, TreeError> {
    let parent_filters = [json!(["docstatus", "=", 1])];
    let mut filters = vec![json!([link.fieldname, "in", reference_names])];
    if let Some(dfn) = &link.doctype_fieldname {
        filters.push(json!([dfn, "=", reference_doctype]));
    }
    let overflow = |n: usize| limit.is_some_and(|l| n >= l);
    let mut documents = DocsByType::new();
    if !link.is_child {
        filters.extend(parent_filters.iter().cloned());
        let names = pluck_names(ctx, &link.doctype, Json::Array(filters), limit).await?;
        if overflow(names.len()) {
            return Err(TreeError::Overflow);
        }
        documents.insert(link.doctype.clone(), names);
        return Ok(documents);
    }
    let mut args = ExecuteArgs::new()
        .set("filters", Json::Array(filters))
        .set("fields", json!(["name", "parenttype", "parent"]))
        .set("order_by", Json::Null);
    if let Some(l) = limit {
        args = args.set("limit", json!(l));
    }
    let res = get_all(ctx, &link.doctype, args).await?;
    if overflow(res.len()) {
        return Err(TreeError::Overflow);
    }
    // `itertools.groupby(res, key=parenttype)`: consecutive groups.
    let mut groups: Vec<(Json, Vec<Json>)> = Vec::new();
    for row in &res {
        let parenttype = row_json(row, "parenttype");
        let parent = row_json(row, "parent");
        match groups.last_mut() {
            Some((pt, parents)) if py_eq(pt, &parenttype) => parents.push(parent),
            _ => groups.push((parenttype, vec![parent])),
        }
    }
    for (parenttype, parents) in groups {
        // An orphan row (`parenttype` None) is never in `allowed_parents` (it always holds submittable DocTypes).
        let Json::String(parent_dt) = parenttype else {
            continue;
        };
        if !allowed_parents.is_empty() && !allowed_parents.contains(&parent_dt) {
            continue;
        }
        let mut filters: Vec<Json> = parent_filters.to_vec();
        filters.push(json!(["name", "in", parents]));
        let names = pluck_names(ctx, &parent_dt, Json::Array(filters), None).await?;
        documents.entry(parent_dt).or_default().extend(names);
    }
    Ok(documents)
}

/// `SubmittableDocumentTree`.
struct SubmittableDocumentTree {
    root_doctype: String,
    root_docname: String,
    to_be_visited: DocsByType,
    visited: DocsByType,
    /// `depth_by_document[(doctype, name)]`, name key = [`py_key`].
    depth_by_document: IndexMap<(String, String), usize>,
    truncated: bool,
    fetch_limit: Option<usize>,
    link_sources: Option<Vec<String>>,
    references: Option<IndexMap<String, Vec<LinkInfo>>>,
}

impl SubmittableDocumentTree {
    fn new(doctype: &str, name: &str) -> Self {
        let mut to_be_visited = DocsByType::new();
        to_be_visited.insert(doctype.to_owned(), vec![Json::String(name.to_owned())]);
        let mut depth_by_document = IndexMap::new();
        depth_by_document.insert((doctype.to_owned(), format!("s:{name}")), 0);
        Self {
            root_doctype: doctype.to_owned(),
            root_docname: name.to_owned(),
            to_be_visited,
            visited: DocsByType::new(),
            depth_by_document,
            truncated: false,
            fetch_limit: None,
            link_sources: None,
            references: None,
        }
    }

    /// `get_all_children(ignore_doctypes_on_cancel_all, limit)`.
    async fn get_all_children(
        &mut self,
        ctx: &mut Ctx,
        ignore: &Json,
        limit: Option<usize>,
    ) -> FrappeResult<DocsByType> {
        self.fetch_limit = limit.filter(|l| *l > 0).map(|l| l + 1);
        let mut depth = 0usize;
        while !self.to_be_visited.is_empty() {
            depth += 1;
            let current_level = self.visit_current_level(ignore)?;
            let mut next_level = DocsByType::new();
            for (parent_dt, parent_docs) in current_level {
                let child_docs = match self
                    .get_next_level_children(ctx, &parent_dt, &parent_docs)
                    .await
                {
                    Ok(c) => c,
                    Err(TreeError::Overflow) => {
                        self.truncated = true;
                        return Ok(DocsByType::new());
                    }
                    Err(TreeError::Frappe(e)) => return Err(e),
                };
                for (linked_dt, linked_names) in child_docs {
                    let visited: IndexSet<String> = self
                        .visited
                        .get(&linked_dt)
                        .map(|v| v.iter().filter_map(|n| py_key(n).ok()).collect())
                        .unwrap_or_default();
                    let entry = next_level.entry(linked_dt.clone()).or_default();
                    let mut seen: IndexSet<String> =
                        entry.iter().filter_map(|n| py_key(n).ok()).collect();
                    for name in linked_names {
                        let Ok(key) = py_key(&name) else {
                            continue;
                        };
                        if visited.contains(&key) || !seen.insert(key.clone()) {
                            continue;
                        }
                        entry.push(name);
                        self.depth_by_document
                            .insert((linked_dt.clone(), key), depth);
                    }
                }
            }
            self.to_be_visited = next_level;
            if limit.is_some_and(|l| l > 0 && self.depth_by_document.len() - 1 > l) {
                self.truncated = true;
                return Ok(DocsByType::new());
            }
        }
        // Remove the root from the visited documents (`list.remove`: the first occurrence).
        let root_key = format!("s:{}", self.root_docname);
        if let Some(list) = self.visited.get_mut(&self.root_doctype)
            && let Some(pos) = list
                .iter()
                .position(|n| py_key(n).ok().as_deref() == Some(&root_key))
        {
            list.remove(pos);
        }
        Ok(std::mem::take(&mut self.visited))
    }

    /// `visit_current_level`: mark all documents of this level as visited before they are expanded.
    fn visit_current_level(&mut self, ignore: &Json) -> FrappeResult<DocsByType> {
        let mut current = DocsByType::new();
        for (parent_dt, parent_docs) in &self.to_be_visited {
            if parent_docs.is_empty()
                || (py::truthy(ignore) && py_in(&Json::String(parent_dt.clone()), ignore)?)
            {
                continue;
            }
            current.insert(parent_dt.clone(), parent_docs.clone());
            self.visited
                .entry(parent_dt.clone())
                .or_default()
                .extend(parent_docs.iter().cloned());
        }
        Ok(current)
    }

    /// `get_next_level_children(parent_dt, parent_names)`.
    async fn get_next_level_children(
        &mut self,
        ctx: &mut Ctx,
        parent_dt: &str,
        parent_names: &[Json],
    ) -> Result<DocsByType, TreeError> {
        let fields = self.get_doctype_references(ctx, parent_dt).await?;
        let allowed = self.get_link_sources(ctx).await?;
        let mut child_docs = DocsByType::new();
        for field in &fields {
            // upstream perf: `amended_from` always points to a document that is already cancelled.
            if field.fieldname == "amended_from" {
                continue;
            }
            let links = get_referencing_documents(
                ctx,
                parent_dt,
                parent_names,
                field,
                &allowed,
                self.fetch_limit,
            )
            .await?;
            for (dt, names) in links {
                child_docs.entry(dt).or_default().extend(names);
            }
        }
        Ok(child_docs)
    }

    /// `get_doctype_references(doctype)` (computed once per tree).
    async fn get_doctype_references(
        &mut self,
        ctx: &mut Ctx,
        doctype: &str,
    ) -> FrappeResult<Vec<LinkInfo>> {
        if self.references.is_none() {
            let link_sources = self.get_link_sources(ctx).await?;
            // `get_document_sources`: `list(set([*link_sources, root_doctype]))`.
            let mut sources = link_sources.clone();
            if !sources.contains(&self.root_doctype) {
                sources.push(self.root_doctype.clone());
            }
            self.references =
                Some(get_references_across_doctypes(ctx, &sources, &link_sources).await?);
        }
        Ok(self
            .references
            .as_ref()
            .and_then(|r| r.get(doctype))
            .cloned()
            .unwrap_or_default())
    }

    /// `get_link_sources()`: submittable DocTypes minus `auto_cancel_exempted_doctypes`.
    async fn get_link_sources(&mut self, ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
        if let Some(s) = &self.link_sources {
            return Ok(s.clone());
        }
        // `frappe.get_all("DocType", {"is_submittable": 1}, pluck="name", order_by=None)`.
        let submittable = pluck_names(ctx, "DocType", json!({"is_submittable": 1}), None).await?;
        let exempted = get_exempted_doctypes(ctx).await?;
        let sources: Vec<String> = submittable
            .iter()
            .filter(|dt| !exempted.iter().any(|e| py_eq(e, dt)))
            .map(py::str_of)
            .collect();
        self.link_sources = Some(sources.clone());
        Ok(sources)
    }
}

/// `collect_cancellation_blockers(doctype, name, ignore_doctypes_on_cancel_all, limit)`: submitted documents that
/// refer to it, deepest first; `(docs, truncated)`.
pub(super) async fn collect_cancellation_blockers(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    ignore: &Json,
    limit: Option<usize>,
) -> FrappeResult<(Vec<Json>, bool)> {
    let ignore = parse_or_empty(ignore)?;
    let mut tree = SubmittableDocumentTree::new(doctype, name);
    let visited = tree.get_all_children(ctx, &ignore, limit).await?;
    if tree.truncated {
        return Ok((Vec::new(), true));
    }
    let mut docs: Vec<(usize, Json)> = Vec::new();
    for (dt, names) in visited {
        for docname in names {
            let depth = py_key(&docname)
                .ok()
                .and_then(|k| tree.depth_by_document.get(&(dt.clone(), k)).copied())
                .unwrap_or(0);
            docs.push((
                depth,
                json!({"doctype": dt, "name": docname, "docstatus": 1}),
            ));
        }
    }
    // Deepest first (stable `sort(reverse=True)`), so that the referring document is cancelled before the one it refers
    // to.
    docs.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
    Ok((docs.into_iter().map(|(_, d)| d).collect(), false))
}

/// `@frappe.whitelist() def get_submitted_linked_docs(doctype: str, name: str, ignore_doctypes_on_cancel_all: str |
/// list[str] | None = None)`.
fn get_submitted_linked_docs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.str("name").unwrap_or_default().to_owned();
        let ignore = args
            .get("ignore_doctypes_on_cancel_all")
            .cloned()
            .unwrap_or(Json::Null);
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "read").name(&name))
            .await?;
        let (docs, truncated) = collect_cancellation_blockers(
            ctx,
            &doctype,
            &name,
            &ignore,
            Some(MAX_LINKED_DOCUMENTS_LISTED),
        )
        .await?;
        Ok(Some(
            json!({"docs": docs, "count": docs.len(), "truncated": truncated}),
        ))
    })
}

/// `deduplicated(docs)`: iterate `parse_json(docs)`, drop repeated `(doctype, name)` pairs (the order is kept).
pub(super) fn deduplicated(docs: &Json) -> FrappeResult<Vec<Map<String, Json>>> {
    let items = py::iterate(docs).map_err(|e| FrappeError::new(ExcType::TypeError, e.message))?;
    let mut seen = IndexSet::new();
    let mut unique = Vec::new();
    for item in items {
        let Json::Object(doc) = item else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'get'", py::type_name(&item)),
            ));
        };
        let field = |k: &str| doc.get(k).cloned().unwrap_or(Json::Null);
        let key = match (py_key(&field("doctype")), py_key(&field("name"))) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(t), _) | (_, Err(t)) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("cannot use 'tuple' as a set element (unhashable type: '{t}')"),
                ));
            }
        };
        if seen.insert(key) {
            unique.push(doc);
        }
    }
    Ok(unique)
}

/// `frappe.get_meta(x)` for any JSON value: not text -> `str(x)` (message `DocType <x> not found`).
async fn get_meta_any(
    ctx: &mut Ctx,
    doctype: &Json,
) -> FrappeResult<std::sync::Arc<karat_core::DocMeta>> {
    let name = py::str_of(doctype);
    Ok(karat_meta::get_meta(ctx, &name).await?)
}

/// `validate_linked_doc(docinfo, ignore_doctypes_on_cancel_all)`.
async fn validate_linked_doc(
    ctx: &mut Ctx,
    doc: &Map<String, Json>,
    ignore: &Json,
    exempted: &Json,
) -> FrappeResult<bool> {
    let doctype = doc.get("doctype").cloned().unwrap_or(Json::Null);
    if py_in(&doctype, ignore)? {
        return Ok(false);
    }
    if !get_meta_any(ctx, &doctype).await?.is_submittable() {
        return Ok(false);
    }
    if !py_eq(doc.get("docstatus").unwrap_or(&Json::Null), &json!(1)) {
        return Ok(false);
    }
    Ok(!py_in(&doctype, exempted)?)
}

/// `enqueue_discovery(action, root_doctype, root_name, ignore)`.
pub(super) async fn enqueue_discovery(
    ctx: &mut Ctx,
    action: Action,
    root_doctype: Option<&str>,
    root_name: Option<&str>,
    ignore: &Json,
) -> MethodResult {
    let (Some(dt), Some(name)) = (
        root_doctype.filter(|s| !s.is_empty()),
        root_name.filter(|s| !s.is_empty()),
    ) else {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Either the documents to process or a root document is required",
        ));
    };
    karat_perm::has_permission_or_throw(ctx, HasPerm::new(dt, "read").name(name)).await?;
    let root = (Some(dt), Some(name));
    super::linked_job::enqueue(ctx, Vec::new(), action, root, ignore, true).await
}

/// `cancel_linked_doc(docinfo)`: cancel if still submitted (the `on_cancel` hook of another document may have
/// cancelled it already).
async fn cancel_linked_doc(ctx: &mut Ctx, doc: &Map<String, Json>) -> FrappeResult<()> {
    let doctype = doc.get("doctype").cloned().unwrap_or(Json::Null);
    let name = doc.get("name").cloned().unwrap_or(Json::Null);
    let mut st = client_write::get_doc2(ctx, &doctype, &name).await?;
    if st.doc.get("docstatus") == Some(&Value::Int(1)) {
        karat_doc::lifecycle::cancel(ctx, &mut st).await?;
    }
    Ok(())
}

/// `delete_linked_doc(docinfo)`: permissions and status are checked by `frappe.delete_doc`; a document that the
/// `on_trash` of another document has already deleted is skipped.
async fn delete_linked_doc(ctx: &mut Ctx, doc: &Map<String, Json>) -> FrappeResult<()> {
    let doctype = doc.get("doctype").map(py::str_of).unwrap_or_default();
    let name = doc.get("name").map_or(Value::Null, pyval::from_json);
    delete_doc(ctx, &doctype, &name, &DeleteOpts::default()).await?;
    Ok(())
}

/// `process(doc)`.
async fn process_linked_doc(
    ctx: &mut Ctx,
    action: Action,
    doc: &Map<String, Json>,
) -> FrappeResult<()> {
    match action {
        Action::Cancel => cancel_linked_doc(ctx, doc).await,
        Action::Delete => delete_linked_doc(ctx, doc).await,
    }
}

/// `DEFERRABLE_ERRORS = (ValidationError, PermissionError, QueryTimeoutError)`.
pub(super) fn is_deferrable(e: &FrappeError) -> bool {
    [
        ExcType::ValidationError,
        ExcType::PermissionError,
        ExcType::QueryTimeoutError,
    ]
    .iter()
    .any(|t| e.exc.is_a(*t))
}

/// `frappe.publish_progress(percent, title=...)`: a `progress` event to the room of the session user, immediately (not
/// after-commit).
async fn publish_progress(ctx: &mut Ctx, processed: usize, total: usize, title: Option<&str>) {
    let Some(title) = title else {
        return;
    };
    let percent = processed as f64 / total as f64 * 100.0;
    let msg = RealtimeMsg::new(
        "progress",
        json!({"percent": percent, "title": title, "description": null}),
    )
    .user(ctx.user.clone());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
}

/// `process_linked_docs_in_dependency_order(docs, process, progress_title)`: a document that fails with an error that
/// can be deferred is rolled back to the savepoint and tried again in the next round; a round without progress repeats
/// the first deferred document without a savepoint, so that its error is raised.
pub(super) async fn process_in_dependency_order(
    ctx: &mut Ctx,
    mut docs: Vec<Map<String, Json>>,
    action: Action,
    title: Option<&str>,
) -> FrappeResult<()> {
    let total = docs.len();
    let mut processed = 0usize;
    while !docs.is_empty() {
        let mut deferred = Vec::new();
        for doc in &docs {
            let message_log = ctx.message_log.clone();
            ctx.db.savepoint(SAVE_POINT).await?;
            match process_linked_doc(ctx, action, doc).await {
                Ok(()) => {}
                Err(e) if is_deferrable(&e) => {
                    ctx.db.rollback_to(SAVE_POINT).await?;
                    ctx.message_log = message_log;
                    deferred.push(doc.clone());
                    continue;
                }
                Err(e) => return Err(e),
            }
            ctx.db.release_savepoint(SAVE_POINT).await?;
            processed += 1;
            publish_progress(ctx, processed, total, title).await;
        }
        if deferred.len() == docs.len() {
            // Show the blocking error; if it passes now, the block was temporary.
            let first = deferred.remove(0);
            process_linked_doc(ctx, action, &first).await?;
            processed += 1;
            publish_progress(ctx, processed, total, title).await;
        }
        docs = deferred;
    }
    Ok(())
}

/// `keep_currently_linked(docs, action, root_doctype, root_name, ignore, limit)`: drop entries that are no longer
/// linked to the root (the list from the previous request can be stale). `Ok(None)` = `LinkedDocumentsOverflow`.
pub(super) async fn keep_currently_linked(
    ctx: &mut Ctx,
    docs: Vec<Map<String, Json>>,
    action: Action,
    (root_doctype, root_name): (&str, &str),
    ignore: &Json,
    limit: Option<usize>,
) -> FrappeResult<Option<Vec<Map<String, Json>>>> {
    let current_docs = match action {
        Action::Cancel => {
            let (docs, truncated) =
                collect_cancellation_blockers(ctx, root_doctype, root_name, ignore, limit).await?;
            (!truncated).then_some(docs)
        }
        Action::Delete => {
            super::linked_docs::collect_deletion_blockers(ctx, root_doctype, root_name, limit)
                .await?
        }
    };
    let Some(current_docs) = current_docs else {
        return Ok(None);
    };
    let key_of = |d: &Map<String, Json>| {
        (
            py_key(d.get("doctype").unwrap_or(&Json::Null)).ok(),
            py_key(d.get("name").unwrap_or(&Json::Null)).ok(),
        )
    };
    let current: IndexSet<_> = current_docs
        .iter()
        .filter_map(Json::as_object)
        .map(key_of)
        .collect();
    Ok(Some(
        docs.into_iter()
            .filter(|d| current.contains(&key_of(d)))
            .collect(),
    ))
}

/// `@frappe.whitelist() def cancel_all_linked_docs(docs: str | list | None = None, ignore_doctypes_on_cancel_all:
/// str | list[str] | None = None, root_doctype: str | None = None, root_name: str | None = None)`.
fn cancel_all_linked_docs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let ignore = parse_or_empty(
            args.get("ignore_doctypes_on_cancel_all")
                .unwrap_or(&Json::Null),
        )?;
        let root_doctype = args.str("root_doctype").map(str::to_owned);
        let root_name = args.str("root_name").map(str::to_owned);
        let (rdt, rname) = (root_doctype.as_deref(), root_name.as_deref());
        let docs_arg = match args.get("docs") {
            None | Some(Json::Null) => {
                return enqueue_discovery(ctx, Action::Cancel, rdt, rname, &ignore).await;
            }
            Some(v) => karat_core::json::parse_json(v)?,
        };
        let docs = deduplicated(&docs_arg)?;
        let exempted = Json::Array(get_exempted_doctypes(ctx).await?);
        let mut to_cancel = Vec::new();
        for doc in docs {
            if validate_linked_doc(ctx, &doc, &ignore, &exempted).await? {
                to_cancel.push(doc);
            }
        }
        if to_cancel.len() > MAX_SYNCHRONOUS_LINKED_DOCS
            || is_cancelled_in_background(ctx, rdt).await?
        {
            let docs = to_cancel.into_iter().map(Json::Object).collect();
            return super::linked_job::enqueue(
                ctx,
                docs,
                Action::Cancel,
                (rdt, rname),
                &ignore,
                false,
            )
            .await;
        }
        if let (Some(dt), Some(name)) = (
            rdt.filter(|s| !s.is_empty()),
            rname.filter(|s| !s.is_empty()),
        ) {
            let limit = Some(MAX_LINKED_DOCUMENTS_LISTED);
            let root = (dt, name);
            let Some(kept) =
                keep_currently_linked(ctx, to_cancel, Action::Cancel, root, &ignore, limit).await?
            else {
                return enqueue_discovery(ctx, Action::Cancel, rdt, rname, &ignore).await;
            };
            to_cancel = kept;
            // Root last, in the same transaction as its linked documents.
            let mut root = Map::new();
            root.insert("doctype".into(), json!(dt));
            root.insert("name".into(), json!(name));
            to_cancel.push(root);
        }
        let title = if to_cancel.is_empty() {
            String::new()
        } else {
            Translator::load(ctx, "cancel_all_linked_docs (progress title)")
                .await?
                .tr("Cancelling documents")
        };
        process_in_dependency_order(ctx, to_cancel, Action::Cancel, Some(&title)).await?;
        Ok(None)
    })
}

/// `is_cancelled_in_background(doctype)`: the root DocType has `queue_in_background` and the scheduler is active.
async fn is_cancelled_in_background(ctx: &mut Ctx, doctype: Option<&str>) -> FrappeResult<bool> {
    match doctype.filter(|s| !s.is_empty()) {
        Some(dt) => Ok(karat_meta::get_meta(ctx, dt)
            .await?
            .truthy("queue_in_background")
            && !crate::misc::scheduler::is_scheduler_inactive(ctx)),
        None => Ok(false),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// `get_linked_doctypes` (M5 S15, FR-DESK-9; used by the User Permission form and `check_applicable_doc_perm`)
// ---------------------------------------------------------------------------------------------------------------

/// `frappe.model.table_fields`.
const TABLE_FIELDS: [&str; 2] = ["Table", "Table MultiSelect"];
/// Redis hash `get_linked_doctypes` (`cache_manager.py:doctype_cache_keys` holds `linked_doctypes`, cleared by
/// `clear_doctype_cache(doctype)`; the variant without `ignore_user_permissions` is cleared by
/// `clear_linked_doctype_cache` and a full `frappe.clear_cache()`).
const LINKED_DOCTYPES_KEY: &str = "linked_doctypes";
const LINKED_DOCTYPES_NO_IGNORE_KEY: &str =
    "linked_doctypes_without_ignore_user_permissions_enabled";

/// Filter `ignore_user_permissions != 1` if `without_ignore_user_permissions_enabled`.
fn with_ignore_filter(mut filters: Vec<Json>, without: bool) -> Json {
    if without {
        filters.push(json!(["ignore_user_permissions", "!=", 1]));
    }
    Json::Array(filters)
}

/// `get_all(doctype, fields, filters, as_list=1)` as string pairs of the first two columns.
async fn pairs(
    ctx: &mut Ctx,
    doctype: &str,
    fields: Json,
    filters: Json,
) -> FrappeResult<Vec<(Option<String>, Option<String>)>> {
    let rows = get_all(
        ctx,
        doctype,
        ExecuteArgs::new()
            .set("fields", fields)
            .set("filters", filters),
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let mut it = r.into_values().map(|v| v.as_str().map(str::to_owned));
            (it.next().flatten(), it.next().flatten())
        })
        .collect())
}

/// `get_parent_doctypes(child_doctypes, without)`: the DocTypes that embed each child in a Table field (DocField, then
/// Custom Field `dt as parent`). `parents[row.options]` with the exact key: an `options` whose case differs from the
/// key (MariaDB is case insensitive) becomes a `KeyError`, as upstream.
async fn get_parent_doctypes(
    ctx: &mut Ctx,
    children: &[String],
    without: bool,
) -> FrappeResult<IndexMap<String, Vec<String>>> {
    let mut parents: IndexMap<String, Vec<String>> =
        children.iter().map(|c| (c.clone(), Vec::new())).collect();
    if parents.is_empty() {
        return Ok(parents);
    }
    let filters = with_ignore_filter(
        vec![
            json!(["fieldtype", "in", TABLE_FIELDS]),
            json!(["options", "in", children]),
        ],
        without,
    );
    let mut rows = pairs(
        ctx,
        "DocField",
        json!(["parent", "options"]),
        filters.clone(),
    )
    .await?;
    rows.extend(
        pairs(
            ctx,
            "Custom Field",
            json!(["dt as parent", "options"]),
            filters,
        )
        .await?,
    );
    for (parent, options) in rows {
        let key = options.unwrap_or_default();
        match parents.get_mut(&key) {
            Some(list) => list.push(parent.unwrap_or_default()),
            None => return Err(FrappeError::new(ExcType::KeyError, format!("'{key}'"))),
        }
    }
    Ok(parents)
}

/// `get_linked_fields(doctype, without)`: the DocTypes that have a Link field to `doctype` (`{"fieldname": [...]}`),
/// child table entries are moved to their parents (`child_doctype`, `child_links` if through more than one child
/// table), virtual DocTypes are dropped.
async fn get_linked_fields(
    ctx: &mut Ctx,
    doctype: &str,
    without: bool,
) -> FrappeResult<Map<String, Json>> {
    let filters = with_ignore_filter(
        vec![
            json!(["fieldtype", "=", "Link"]),
            json!(["options", "=", doctype]),
        ],
        without,
    );
    let mut links = pairs(
        ctx,
        "DocField",
        json!(["parent", "fieldname"]),
        filters.clone(),
    )
    .await?;
    links.extend(
        pairs(
            ctx,
            "Custom Field",
            json!(["dt as parent", "fieldname"]),
            filters,
        )
        .await?,
    );
    let mut ret = Map::new();
    if links.is_empty() {
        return Ok(ret);
    }
    let mut links_dict: IndexMap<String, Vec<Json>> = IndexMap::new();
    for (dt, fieldname) in links {
        links_dict
            .entry(dt.unwrap_or_default())
            .or_default()
            .push(fieldname.map_or(Json::Null, Json::String));
    }
    for (dt, fieldnames) in &links_dict {
        ret.insert(dt.clone(), json!({ "fieldname": fieldnames }));
    }
    let names: Vec<&String> = links_dict.keys().collect();
    let table_doctypes = pluck_names(
        ctx,
        "DocType",
        json!([
            ["istable", "=", "1"],
            ["is_virtual", "=", "0"],
            ["name", "in", names]
        ]),
        None,
    )
    .await?;
    let child_filters = with_ignore_filter(
        vec![
            json!(["fieldtype", "in", TABLE_FIELDS]),
            json!(["options", "in", table_doctypes]),
        ],
        without,
    );
    for (parent, options) in
        pairs(ctx, "DocField", json!(["parent", "options"]), child_filters).await?
    {
        let parent = parent.unwrap_or_default();
        let options = options.unwrap_or_default();
        // `links_dict[options]` (KeyError if the case of `options` differs from the key).
        let Some(fieldnames) = links_dict.get(&options) else {
            return Err(FrappeError::new(ExcType::KeyError, format!("'{options}'")));
        };
        let child_link = json!({ "child_doctype": options, "fieldname": fieldnames });
        let existing_child = ret
            .get(&parent)
            .and_then(Json::as_object)
            .is_some_and(|m| m.contains_key("child_doctype"));
        if existing_child {
            if let Some(Json::Object(entry)) = ret.get_mut(&parent) {
                if !entry.contains_key("child_links") {
                    let first = Json::Object(entry.clone());
                    entry.insert("child_links".into(), Json::Array(vec![first]));
                }
                if let Some(Json::Array(list)) = entry.get_mut("child_links") {
                    list.push(child_link);
                }
            }
        } else {
            ret.insert(parent, child_link);
        }
        ret.shift_remove(&options);
    }
    let virtual_doctypes = pluck_names(ctx, "DocType", json!({ "is_virtual": 1 }), None).await?;
    for dt in virtual_doctypes {
        if let Json::String(dt) = dt {
            ret.shift_remove(&dt);
        }
    }
    Ok(ret)
}

/// The value of the module attribute `exclude_from_linked_with`
/// (`getattr(load_doctype_module(dt), "exclude_from_linked_with", False)`) is read from the app source (`KARAT_APPS`,
/// D-3). `Ok(None)` = the module cannot be imported (`ImportError`, skipped by upstream).
async fn exclude_from_linked_with(ctx: &mut Ctx, dt: &str) -> FrappeResult<Option<bool>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `module` FROM `tabDocType` WHERE `name` = ?",
        &[Value::from(dt)],
    )
    .await?;
    let module = rows
        .iter()
        .find(|r| matches!(r.get("name"), Some(Value::Str(n)) if n == dt))
        .and_then(|r| match r.get("module") {
            Some(Value::Str(m)) if !m.is_empty() => Some(m.clone()),
            _ => None,
        });
    let Some(module) = module else {
        // `get_doctype_module`: `frappe.throw("DocType {} not found", DoesNotExistError)` (not caught).
        return Err(FrappeError::throw(
            ExcType::DoesNotExistError,
            format!("DocType {dt} not found"),
        ));
    };
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(FrappeError::internal(
            "get_linked_doctypes outside the pipeline (ServerPaths)",
        ));
    };
    let apps = paths.apps.clone();
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let dir = karat_meta::modules::DoctypeDir::resolve(&apps, &installed, &module, dt)?;
    let rel = format!("{}/{}.py", dir.dir, karat_meta::modules::scrub(dt));
    let source = match apps.read_to_string(&dir.app, &rel) {
        Ok(Some(t)) => t,
        Ok(None) => return Ok(None),
        Err(e) => return Err(FrappeError::internal(format!("read {rel}: {e}"))),
    };
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("exclude_from_linked_with") else {
            continue;
        };
        let Some(value) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.split('#').next().unwrap_or("").trim();
        return match value {
            "True" | "1" => Ok(Some(true)),
            "False" | "0" | "None" => Ok(Some(false)),
            // STUB S-HTTP-02: a Python module attribute is read heuristically; a value that is not a literal is not
            // evaluated.
            other => Err(FrappeError::not_implemented(format!(
                "exclude_from_linked_with = {other} in {rel}"
            ))),
        };
    }
    Ok(Some(false))
}

/// `remove_excluded_doctypes(linked_doctypes)`: drop the DocTypes whose module has `exclude_from_linked_with` (File,
/// DocShare, Communication, ToDo in frappe); custom DocTypes and modules that fail to import are skipped.
async fn remove_excluded_doctypes(
    ctx: &mut Ctx,
    mut linked: Map<String, Json>,
) -> FrappeResult<Map<String, Json>> {
    let keys: Vec<String> = linked.keys().cloned().collect();
    let custom = pluck_names(
        ctx,
        "DocType",
        json!([["custom", "=", 1], ["name", "in", keys]]),
        None,
    )
    .await?;
    for dt in keys {
        if custom.iter().any(|c| c.as_str() == Some(dt.as_str())) {
            continue;
        }
        let excluded = match exclude_from_linked_with(ctx, &dt).await {
            Ok(v) => v,
            // `except (ImportError, KeyError)`: the module does not exist, or `Module ... not found` of the module map.
            Err(e) if e.exc.is_a(ExcType::ImportError) || e.exc.is_a(ExcType::KeyError) => None,
            Err(e) => return Err(e),
        };
        if excluded == Some(true) {
            linked.shift_remove(&dt);
        }
    }
    Ok(linked)
}

/// `_get_linked_doctypes(doctype, without)`: Link fields to this DocType, then the parents that embed it as a child
/// (`{"get_parent": True}`), then `remove_excluded_doctypes`.
async fn get_linked_doctypes_uncached(
    ctx: &mut Ctx,
    doctype: &str,
    without: bool,
) -> FrappeResult<Map<String, Json>> {
    let mut ret = get_linked_fields(ctx, doctype, without).await?;
    let parents = get_parent_doctypes(ctx, &[doctype.to_owned()], without).await?;
    for dt in parents.get(doctype).cloned().unwrap_or_default() {
        if ret.contains_key(&dt) {
            continue;
        }
        ret.insert(dt, json!({ "get_parent": true }));
    }
    remove_excluded_doctypes(ctx, ret).await
}

/// `get_dynamic_linked_fields(doctype, without)`: the Dynamic Link fields that have ever pointed to `doctype`
/// (`get_dynamic_link_map`, Singles are skipped), child entries are moved to each of their parents.
async fn get_dynamic_linked_fields(
    ctx: &mut Ctx,
    doctype: &str,
    without: bool,
) -> FrappeResult<Map<String, Json>> {
    let map = karat_doc::backlinks::get_dynamic_link_map(ctx).await?;
    let mut fields: Vec<(karat_doc::backlinks::DynLinkField, bool)> = Vec::new();
    for df in map.0.get(doctype).cloned().unwrap_or_default() {
        let meta = karat_meta::get_meta(ctx, &df.parent).await?;
        if meta.issingle() {
            continue;
        }
        if without
            && meta
                .get_field(&df.fieldname)
                .is_some_and(|f| f.truthy("ignore_user_permissions"))
        {
            continue;
        }
        fields.push((df, meta.istable()));
    }
    let mut children: Vec<String> = Vec::new();
    for (df, is_child) in &fields {
        if *is_child && !children.contains(&df.parent) {
            children.push(df.parent.clone());
        }
    }
    let parents = get_parent_doctypes(ctx, &children, without).await?;
    let mut ret = Map::new();
    for (df, is_child) in fields {
        if is_child {
            for parenttype in parents.get(&df.parent).cloned().unwrap_or_default() {
                ret.insert(
                    parenttype,
                    json!({
                        "child_doctype": df.parent,
                        "fieldname": [df.fieldname],
                        "doctype_fieldname": df.options,
                    }),
                );
            }
        } else {
            ret.insert(
                df.parent.clone(),
                json!({ "fieldname": [df.fieldname], "doctype_fieldname": df.options }),
            );
        }
    }
    Ok(ret)
}

/// `get_linked_doctypes(doctype, without_ignore_user_permissions_enabled)`: the static part from the Redis cache
/// (`frappe.cache.hget(<hash>, doctype, generator)`), merged (`|`) with the dynamic links, which are always computed
/// again, then filtered by `remove_excluded_doctypes`.
pub async fn get_linked_doctypes_map(
    ctx: &mut Ctx,
    doctype: &str,
    without: bool,
) -> FrappeResult<Map<String, Json>> {
    let key = if without {
        LINKED_DOCTYPES_NO_IGNORE_KEY
    } else {
        LINKED_DOCTYPES_KEY
    };
    let cached = ctx
        .site
        .cache
        .hget::<Json>(key, doctype)
        .await
        .ok()
        .flatten();
    let mut linked = match cached {
        Some(Json::Object(m)) => m,
        _ => {
            let fresh = get_linked_doctypes_uncached(ctx, doctype, without).await?;
            let _ = ctx
                .site
                .cache
                .hset(key, doctype, &Json::Object(fresh.clone()))
                .await;
            fresh
        }
    };
    let dynamic = get_dynamic_linked_fields(ctx, doctype, without).await?;
    let dynamic = remove_excluded_doctypes(ctx, dynamic).await?;
    for (k, v) in dynamic {
        linked.insert(k, v);
    }
    Ok(linked)
}

/// `@frappe.whitelist() def get_linked_doctypes(doctype: str, without_ignore_user_permissions_enabled: int | bool =
/// False)`.
fn get_linked_doctypes<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let without = args.truthy("without_ignore_user_permissions_enabled");
        let map = get_linked_doctypes_map(ctx, &doctype, without).await?;
        Ok(Some(Json::Object(map)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(
            "frappe.desk.form.linked_with.get_linked_doctypes",
            get_linked_doctypes,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default(
                "without_ignore_user_permissions_enabled",
                ParamType::IntOrBool,
            ),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.form.linked_with.get_submitted_linked_docs",
            get_submitted_linked_docs,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", ParamType::Str),
            Param::with_default("ignore_doctypes_on_cancel_all", STR_LIST_NONE),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.form.linked_with.cancel_all_linked_docs",
            cancel_all_linked_docs,
        )
        .params(&[
            Param::with_default("docs", STR_ANYLIST_NONE),
            Param::with_default("ignore_doctypes_on_cancel_all", STR_LIST_NONE),
            Param::with_default("root_doctype", STR_NONE),
            Param::with_default("root_name", STR_NONE),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_keys_and_equality() {
        assert_eq!(py_key(&json!(1)), py_key(&json!(true)));
        assert_eq!(py_key(&json!(1)), py_key(&json!(1.0)));
        assert_ne!(py_key(&json!("1")), py_key(&json!(1)));
        assert_eq!(py_key(&json!([1])), Err("list"));
        assert_eq!(py_key(&json!({})), Err("dict"));
        assert!(py_eq(&json!(1.0), &json!(true)));
        assert!(!py_eq(&json!("1"), &json!(1)));
        assert!(py_eq(&json!([1, "a"]), &json!([true, "a"])));
    }

    #[test]
    fn operator_in_python() {
        let s = json!("KT Simple");
        assert!(py_in(&json!("Simple"), &s).unwrap());
        assert_eq!(
            py_in(&json!(5), &s).unwrap_err().message,
            "'in <string>' requires string as left operand, not int"
        );
        assert!(py_in(&json!(1), &json!([true])).unwrap());
        assert!(py_in(&json!("a"), &json!({"a": 1})).unwrap());
        assert!(!py_in(&json!(1), &json!({"1": 1})).unwrap());
        assert_eq!(
            py_in(&json!("a"), &json!(5)).unwrap_err().message,
            "argument of type 'int' is not a container or iterable"
        );
    }

    #[test]
    fn dedup_order_and_errors() {
        let docs = json!([
            {"doctype": "A", "name": 1},
            {"doctype": "A", "name": true},
            {"doctype": "A", "name": "1"},
        ]);
        let out = deduplicated(&docs).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].get("name"), Some(&json!("1")));
        assert!(deduplicated(&json!({})).unwrap().is_empty());
        let e = deduplicated(&json!(["a"])).unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::AttributeError,
                "'str' object has no attribute 'get'"
            )
        );
        let e = deduplicated(&json!(5)).unwrap_err();
        assert_eq!(e.message, "'int' object is not iterable");
        let e = deduplicated(&json!([{"doctype": ["x"]}])).unwrap_err();
        assert_eq!(
            e.message,
            "cannot use 'tuple' as a set element (unhashable type: 'list')"
        );
    }

    #[test]
    fn deferred_errors() {
        assert!(is_deferrable(&FrappeError::new(
            ExcType::DoesNotExistError,
            ""
        )));
        assert!(is_deferrable(&FrappeError::new(
            ExcType::LinkExistsError,
            ""
        )));
        assert!(is_deferrable(&FrappeError::new(
            ExcType::PermissionError,
            ""
        )));
        assert!(!is_deferrable(&FrappeError::new(
            ExcType::QueryDeadlockError,
            ""
        )));
        assert!(!is_deferrable(&FrappeError::new(ExcType::TypeError, "")));
    }
}
