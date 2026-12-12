//! Dokumen tertaut untuk aksi Cancel Desk (FR-DESK-3, S8 W11, M4-D8): `frappe/desk/form/linked_with.py`.
//!
//! - `get_submitted_linked_docs` (whitelisted, 20-54) dan `collect_cancellation_blockers` (57-75);
//! - `SubmittableDocumentTree` (78-201): telusur bertingkat dokumen submitted yang merujuk root, hanya lewat
//!   DocType submittable (`get_link_sources`), dengan batas `MAX_LINKED_DOCUMENTS_LISTED` dan `truncated`;
//! - `get_child_tables_of_doctypes`, `get_references_across_doctypes(_by_link_field|_by_dynamic_link_field)`,
//!   `get_referencing_documents` (204-418, `LinkedDocumentsOverflow` dari `model/delete_doc.py`);
//! - `cancel_all_linked_docs` (whitelisted, 424-459), `cancel_linked_doc`, `is_cancelled_in_background`,
//!   `keep_currently_linked`, `deduplicated`, `validate_linked_doc`, `get_exempted_doctypes`, dan
//!   `process_linked_docs_in_dependency_order` (savepoint `process_linked_doc`, penundaan atas `DEFERRABLE_ERRORS`,
//!   `frappe.publish_progress`).
//!
//! Urutan dokumen dalam satu kedalaman di oracle berasal dari iterasi `set` Python (hash string ber-seed per proses),
//! jadi tidak tetap; Karat memakai urutan temuan (urutan baris DB). Skenario membandingkan `docs` tanpa urutan.
//!
//! Jalur antrean (`enqueue_discovery`/`enqueue_linked_docs_processing`: `docs=None`, lebih dari
//! [`MAX_SYNCHRONOUS_LINKED_DOCS`], root ber-`queue_in_background`, atau graf root melewati batas daftar) memanggil
//! fungsi job `process_linked_docs_in_background` lewat `frappe.call` Karat ([`karat_http::call_method`]). Fungsi
//! itu belum di-port (butuh worker dan `enqueue_create_notification`), jadi dijawab D-4 oleh `Dispatcher::call`
//! (baris S-HTTP-02). `_()` judul progress bahasa selain `en` dijawab D-4 lewat [`Translator::load`] (S-DESK-07).
//!
//! `capture_pending_side_effects`/`discard_side_effects_since` hanya memulihkan `message_log`: antrean after-commit
//! dan after-rollback transaksi Karat (`AfterCommitQueue`, termasuk realtime after-commit) belum punya API potong,
//! dan `frappe.flags.currently_saving` privat di `karat-doc` (handoff S8, catatan untuk karat-core/karat-doc).

use crate::client_write;
use crate::search::translate::Translator;
use indexmap::{IndexMap, IndexSet};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, py, run_list};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `MAX_LINKED_DOCUMENTS_LISTED`: batas daftar `get_submitted_linked_docs` (lebih dari ini: kosong + `truncated`).
pub const MAX_LINKED_DOCUMENTS_LISTED: usize = 500;
/// `MAX_SYNCHRONOUS_LINKED_DOCS`: lebih dari ini `cancel_all_linked_docs` pindah ke job.
pub const MAX_SYNCHRONOUS_LINKED_DOCS: usize = 50;
/// Nama savepoint per dokumen `process_linked_docs_in_dependency_order`.
const SAVE_POINT: &str = "process_linked_doc";
const JOB_METHOD: &str = "frappe.desk.form.linked_with.process_linked_docs_in_background";

/// `str | list[str] | None`.
const STR_LIST_NONE: ParamType =
    ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::None]);
/// `str | list | None`.
const STR_ANYLIST_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::List, Atom::None]);
/// `str | None`.
const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);

/// Satu referensi antar-DocType (`{"doctype", "fieldname", "doctype_fieldname"?, "is_child"}`).
#[derive(Debug, Clone, PartialEq)]
struct LinkInfo {
    doctype: String,
    fieldname: String,
    doctype_fieldname: Option<String>,
    is_child: bool,
}

/// Nama dokumen per DocType (urutan sisip dict Python).
type DocsByType = IndexMap<String, Vec<Json>>;

/// Kegagalan telusur: `LinkedDocumentsOverflow` atau exception biasa.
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

/// Kunci hash Python untuk nilai JSON (`(doctype, name)` di `set`/`dict`): `1 == 1.0 == True`, str beda dari
/// angka. `Err(tipe)` untuk nilai unhashable (list, dict).
fn py_key(v: &Json) -> Result<String, &'static str> {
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

/// `a == b` Python atas nilai JSON (angka lintas tipe, `True == 1`).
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

/// `item in container` Python untuk nilai JSON (`container` hasil `parse_json`).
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

/// `frappe.get_all(doctype, ...)` (tanpa izin, `limit_page_length=0` bila tidak diisi).
async fn get_all(ctx: &mut Ctx, doctype: &str, args: ExecuteArgs) -> FrappeResult<Vec<Row>> {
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

/// `get_child_tables_of_doctypes(doctypes)`: field `Table` (DocField lalu Custom Field), per DocType induk.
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
            // `links_by_doctype[None]` tidak pernah dibaca `get_doctype_references` (kunci selalu str).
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

/// `get_references_across_doctypes_by_dynamic_link_field(to_doctypes, limit_link_doctypes)`: DocType tujuan dibaca
/// dari isi kolom DocType tiap field Dynamic Link (`distinct`); `ProgrammingError` dilewati.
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
        // Field Dynamic Link selalu punya `options` (validasi DocType `check_dynamic_link_options`).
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

/// `get_references_across_doctypes(to_doctypes, limit_link_doctypes)`: referensi link dan dynamic link per DocType
/// tujuan; `is_child` bila DocType perujuk adalah child table salah satu induk.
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
    // `itertools.groupby(res, key=parenttype)`: kelompok berurutan.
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
        // Baris yatim (`parenttype` None) tidak pernah ada di `allowed_parents` (selalu berisi DocType submittable).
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
    /// `depth_by_document[(doctype, name)]`, kunci nama = [`py_key`].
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
        // Buang root dari dokumen yang dikunjungi (`list.remove`: kemunculan pertama).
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

    /// `visit_current_level`: tandai semua dokumen tingkat ini sebagai dikunjungi sebelum diperluas.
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
            // perf upstream: `amended_from` selalu menunjuk dokumen yang sudah dibatalkan.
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

    /// `get_doctype_references(doctype)` (dihitung sekali per pohon).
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

    /// `get_link_sources()`: DocType submittable dikurangi `auto_cancel_exempted_doctypes`.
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

/// `collect_cancellation_blockers(doctype, name, ignore_doctypes_on_cancel_all, limit)`: dokumen submitted yang
/// merujuk, terdalam lebih dulu; `(docs, truncated)`.
async fn collect_cancellation_blockers(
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
    // Terdalam dulu (`sort(reverse=True)` stabil), agar perujuk dibatalkan sebelum yang dirujuk.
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

/// `deduplicated(docs)`: iterasi `parse_json(docs)`, buang `(doctype, name)` berulang (urutan dipertahankan).
fn deduplicated(docs: &Json) -> FrappeResult<Vec<Map<String, Json>>> {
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

/// `frappe.get_meta(x)` untuk nilai JSON apa pun: bukan teks -> `str(x)` (pesan `DocType <x> not found`).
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

/// `enqueue_linked_docs_processing(...)`: `frappe.enqueue(process_linked_docs_in_background, ...)`; fungsi job
/// belum di-port, panggilannya dijawab D-4 oleh `Dispatcher::call` (S-HTTP-02).
async fn enqueue_linked_docs_processing(
    ctx: &mut Ctx,
    docs: Vec<Json>,
    root_doctype: Option<&str>,
    root_name: Option<&str>,
    ignore: &Json,
    discover: bool,
) -> MethodResult {
    let root = match (root_doctype, root_name) {
        (Some(dt), Some(n)) if !dt.is_empty() && !n.is_empty() => json!([dt, n]),
        _ => Json::Null,
    };
    let mut kwargs = Map::new();
    kwargs.insert("docs".into(), Json::Array(docs));
    kwargs.insert("action".into(), json!("cancel"));
    kwargs.insert("root".into(), root);
    kwargs.insert("discover".into(), json!(discover));
    kwargs.insert("ignore_doctypes_on_cancel_all".into(), ignore.clone());
    karat_http::call_method(ctx, JOB_METHOD, Vec::new(), kwargs).await
}

/// `enqueue_discovery("cancel", root_doctype, root_name, ignore)`.
async fn enqueue_discovery(
    ctx: &mut Ctx,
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
    enqueue_linked_docs_processing(ctx, Vec::new(), Some(dt), Some(name), ignore, true).await
}

/// `cancel_linked_doc(docinfo)`: batalkan bila masih submitted (hook `on_cancel` dokumen lain bisa sudah
/// membatalkannya).
async fn cancel_linked_doc(ctx: &mut Ctx, doc: &Map<String, Json>) -> FrappeResult<()> {
    let doctype = doc.get("doctype").cloned().unwrap_or(Json::Null);
    let name = doc.get("name").cloned().unwrap_or(Json::Null);
    let mut st = client_write::get_doc2(ctx, &doctype, &name).await?;
    if st.doc.get("docstatus") == Some(&Value::Int(1)) {
        karat_doc::lifecycle::cancel(ctx, &mut st).await?;
    }
    Ok(())
}

/// `DEFERRABLE_ERRORS = (ValidationError, PermissionError, QueryTimeoutError)`.
fn is_deferrable(e: &FrappeError) -> bool {
    [
        ExcType::ValidationError,
        ExcType::PermissionError,
        ExcType::QueryTimeoutError,
    ]
    .iter()
    .any(|t| e.exc.is_a(*t))
}

/// `frappe.publish_progress(percent, title=...)`: event `progress` ke room user sesi, segera (bukan after-commit).
async fn publish_progress(ctx: &mut Ctx, processed: usize, total: usize, title: &str) {
    let percent = processed as f64 / total as f64 * 100.0;
    let msg = RealtimeMsg::new(
        "progress",
        json!({"percent": percent, "title": title, "description": null}),
    )
    .user(ctx.user.clone());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
}

/// `process_linked_docs_in_dependency_order(docs, cancel_linked_doc, _("Cancelling documents"))`: dokumen yang gagal
/// dengan error yang bisa ditunda di-rollback ke savepoint dan dicoba lagi di putaran berikut; putaran tanpa kemajuan
/// mengulang dokumen tertunda pertama tanpa savepoint supaya error-nya naik.
async fn process_in_dependency_order(
    ctx: &mut Ctx,
    mut docs: Vec<Map<String, Json>>,
    title: &str,
) -> FrappeResult<()> {
    let total = docs.len();
    let mut processed = 0usize;
    while !docs.is_empty() {
        let mut deferred = Vec::new();
        for doc in &docs {
            let message_log = ctx.message_log.clone();
            ctx.db.savepoint(SAVE_POINT).await?;
            match cancel_linked_doc(ctx, doc).await {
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
            // Tampilkan error pemblokir; bila kini lulus, blokirnya sementara.
            let first = deferred.remove(0);
            cancel_linked_doc(ctx, &first).await?;
            processed += 1;
            publish_progress(ctx, processed, total, title).await;
        }
        docs = deferred;
    }
    Ok(())
}

/// `keep_currently_linked(docs, "cancel", root_doctype, root_name, ignore, limit)`: buang entri yang tidak lagi
/// tertaut ke root (daftar dari request sebelumnya bisa basi). `Ok(None)` = `LinkedDocumentsOverflow`.
async fn keep_currently_linked(
    ctx: &mut Ctx,
    docs: Vec<Map<String, Json>>,
    root_doctype: &str,
    root_name: &str,
    ignore: &Json,
) -> FrappeResult<Option<Vec<Map<String, Json>>>> {
    let (current_docs, truncated) = collect_cancellation_blockers(
        ctx,
        root_doctype,
        root_name,
        ignore,
        Some(MAX_LINKED_DOCUMENTS_LISTED),
    )
    .await?;
    if truncated {
        return Ok(None);
    }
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
            None | Some(Json::Null) => return enqueue_discovery(ctx, rdt, rname, &ignore).await,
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
            return enqueue_linked_docs_processing(ctx, docs, rdt, rname, &ignore, false).await;
        }
        if let (Some(dt), Some(name)) = (
            rdt.filter(|s| !s.is_empty()),
            rname.filter(|s| !s.is_empty()),
        ) {
            let Some(kept) = keep_currently_linked(ctx, to_cancel, dt, name, &ignore).await? else {
                return enqueue_discovery(ctx, rdt, rname, &ignore).await;
            };
            to_cancel = kept;
            // Root terakhir, dalam transaksi yang sama dengan dokumen tertautnya.
            let mut root = Map::new();
            root.insert("doctype".into(), json!(dt));
            root.insert("name".into(), json!(name));
            to_cancel.push(root);
        }
        let title = if to_cancel.is_empty() {
            String::new()
        } else {
            Translator::load(ctx, "cancel_all_linked_docs (judul progress)")
                .await?
                .tr("Cancelling documents")
        };
        process_in_dependency_order(ctx, to_cancel, &title).await?;
        Ok(None)
    })
}

/// `is_cancelled_in_background(doctype)`: DocType root ber-`queue_in_background` (scheduler dianggap aktif).
async fn is_cancelled_in_background(ctx: &mut Ctx, doctype: Option<&str>) -> FrappeResult<bool> {
    match doctype.filter(|s| !s.is_empty()) {
        Some(dt) => Ok(karat_meta::get_meta(ctx, dt)
            .await?
            .truthy("queue_in_background")),
        None => Ok(false),
    }
}

pub fn register(reg: &mut Registry) {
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
    fn kunci_dan_kesamaan_python() {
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
    fn dedup_urutan_dan_galat() {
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
    fn error_yang_ditunda() {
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
