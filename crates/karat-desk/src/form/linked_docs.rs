//! Linked documents for the Links menu and the Delete button of a form (M6 s33, K-M6-115), the part of
//! `frappe/desk/form/linked_with.py` outside the Cancel action ([`super::linked_with`]):
//!
//! - `get` and `get_linked_docs`: the documents that refer to this document, per DocType, and the number that is not
//!   readable;
//! - `get_linked_docs_to_delete` (called by Desk before every delete from a form) and `collect_deletion_blockers`;
//! - `delete_all_linked_docs`. More than [`MAX_SYNCHRONOUS_LINKED_DOCS`] documents, or a graph above
//!   [`MAX_LINKED_DOCUMENTS_LISTED`], are processed by a job ([`super::linked_job`]).

use super::linked_with::{
    Action, MAX_LINKED_DOCUMENTS_LISTED, MAX_SYNCHRONOUS_LINKED_DOCS, STR_ANYLIST_NONE, STR_NONE,
    deduplicated, enqueue_discovery, get_all, get_linked_doctypes_map, keep_currently_linked,
    process_in_dependency_order, py_key,
};
use crate::client::frappe_get_list;
use indexmap::IndexMap;
use karat_core::model::TABLE_FIELDS;
use karat_core::pystr::{py_strip, truthy};
use karat_core::{BoxFuture, Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_db::query::dbutil::{self, OneValue, ValuesOpts};
use karat_doc::backlinks::{self, LinkMethod};
use karat_doc::{DocState, Metas, pyval};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::collections::VecDeque;

/// `@frappe.whitelist() def get(doctype: str, docname: str)`.
fn get<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.str("docname").unwrap_or_default().to_owned();
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "read").name(&name))
            .await?;
        let linkinfo = get_linked_doctypes_map(ctx, &doctype, false).await?;
        Ok(Some(Json::Object(
            get_linked_docs(ctx, &doctype, &name, &linkinfo).await?,
        )))
    })
}

/// `filters` and `or_filters` of one `linkinfo` entry; `None` = the entry is skipped.
type LinkFilters = Option<(Vec<Json>, Vec<Json>)>;

/// `get_linked_docs(doctype, name, linkinfo)`.
async fn get_linked_docs(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    linkinfo: &Map<String, Json>,
) -> FrappeResult<Map<String, Json>> {
    let mut results = Map::new();
    if linkinfo.is_empty() {
        return Ok(results);
    }
    let is_child = karat_meta::get_meta(ctx, doctype).await?.istable();
    for (linked, link) in linkinfo {
        let meta = karat_meta::get_meta(ctx, linked).await?;
        if meta.issingle() {
            continue;
        }
        let permitted =
            karat_perm::has_permission(ctx, HasPerm::new(linked, "read").quiet()).await?;
        let found = link_filters(ctx, (doctype, name, is_child), &meta, link).await?;
        let Some((filters, or_filters)) = found else {
            continue;
        };
        let args = ExecuteArgs::new()
            .set("filters", json!(filters))
            .set("or_filters", json!(or_filters))
            .set("fields", json!(["name"]))
            .set("order_by", Json::Null);
        let total = get_all(ctx, linked, args).await?.len();
        if total == 0 {
            continue;
        }
        let docs = if permitted {
            let mut kwargs = Map::new();
            kwargs.insert("fields".into(), json!(listed_fields(&meta)));
            kwargs.insert("filters".into(), json!(filters));
            kwargs.insert("or_filters".into(), json!(or_filters));
            kwargs.insert("distinct".into(), json!(true));
            kwargs.insert("order_by".into(), Json::Null);
            match frappe_get_list(ctx, linked, kwargs).await?.to_json() {
                Json::Array(rows) => rows,
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let hidden = i64::try_from(total).unwrap_or(i64::MAX)
            - i64::try_from(docs.len()).unwrap_or(i64::MAX);
        results.insert(
            linked.clone(),
            json!({"docs": docs, "hidden_count": hidden}),
        );
    }
    Ok(results)
}

/// Columns that are shown: the `in_list_view` fields of the referring DocType, then `name`, `modified`, `docstatus`.
fn listed_fields(meta: &DocMeta) -> Vec<String> {
    let hidden = |ft: &str| ["Image", "HTML", "Button"].contains(&ft) || TABLE_FIELDS.contains(&ft);
    meta.fields
        .iter()
        .filter(|d| d.get_int("in_list_view") == 1 && !hidden(d.fieldtype()))
        .filter_map(|d| d.fieldname().map(|f| py_strip(f).to_owned()))
        .chain(["name", "modified", "docstatus"].map(str::to_owned))
        .collect()
}

fn text<'a>(link: &'a Json, key: &str) -> Option<&'a str> {
    link.get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
}

/// `[[doctype, fieldname, "=", name], ...]` for a text or list `fieldname`.
fn equals_name(doctype: &str, fieldname: &Json, name: &str) -> Vec<Json> {
    match fieldname {
        Json::Array(fields) => fields
            .iter()
            .map(|f| json!([doctype, f, "=", name]))
            .collect(),
        f => vec![json!([doctype, f, "=", name])],
    }
}

/// Filters of one referring DocType (`linkinfo.items()`), for the document `(doctype, name, istable)`.
async fn link_filters(
    ctx: &mut Ctx,
    (doctype, name, is_child): (&str, &str, bool),
    meta: &DocMeta,
    link: &Json,
) -> FrappeResult<LinkFilters> {
    let linked = meta.name.as_str();
    let mut filters = Vec::new();
    if link.get("get_parent").is_some_and(truthy) {
        if !is_child {
            return Ok(None);
        }
        let parent = parent_of(ctx, doctype, name).await?;
        return Ok(parent
            .filter(|(parenttype, _)| parenttype == linked)
            .map(|(_, parent)| (vec![json!([linked, "name", "=", parent])], Vec::new())));
    }
    let fieldname = link.get("fieldname").filter(|f| truthy(f));
    if let Some(child) = text(link, "child_doctype") {
        // Linked through more than one child table: `child_links`, each with its own Link fields.
        let or_filters = match link.get("child_links").and_then(Json::as_array) {
            Some(links) if !links.is_empty() => links
                .iter()
                .flat_map(|l| {
                    let child = text(l, "child_doctype").unwrap_or_default();
                    equals_name(child, &l["fieldname"], name)
                })
                .collect(),
            _ => equals_name(child, fieldname.unwrap_or(&Json::Null), name),
        };
        if let Some(df) = text(link, "doctype_fieldname") {
            filters.push(json!([child, df, "=", doctype]));
        }
        return Ok(Some((filters, or_filters)));
    }
    let Some(fieldname) = fieldname else {
        return Ok(Some((filters, Vec::new())));
    };
    if let Some(df) = text(link, "doctype_fieldname") {
        filters.push(json!([linked, df, "=", doctype]));
    }
    if meta.istable()
        && !exists(ctx, "DocField", json!({ "options": linked })).await?
        && !exists(ctx, linked, json!({"parenttype": doctype, "parent": name})).await?
    {
        return Ok(None);
    }
    Ok(Some((filters, equals_name(linked, fieldname, name))))
}

/// `frappe.db.get_value(doctype, name, ["parenttype", "parent"], as_dict=True, order_by=None)`.
async fn parent_of(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
) -> FrappeResult<Option<(String, Json)>> {
    let mut log = Vec::new();
    let got = dbutil::get_value(
        &mut CtxEnv::new(ctx),
        doctype,
        Some(&json!(name)),
        &json!(["parenttype", "parent"]),
        &ValuesOpts::default(),
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    let row = got
        .map_err(FrappeError::from)?
        .as_ref()
        .map_or(Json::Null, OneValue::to_json);
    Ok(row[0]
        .as_str()
        .map(|parenttype| (parenttype.to_owned(), row[1].clone())))
}

/// `frappe.db.exists(doctype, filters)`.
async fn exists(ctx: &mut Ctx, doctype: &str, filters: Json) -> FrappeResult<bool> {
    let mut log = Vec::new();
    let got = dbutil::exists(
        &mut CtxEnv::new(ctx),
        &json!(doctype),
        Some(&filters),
        false,
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    Ok(got.map_err(FrappeError::from)?.is_some())
}

// ---------------------------------------------------------------------------------------------------------------
// Delete a document together with the documents that refer to it
// ---------------------------------------------------------------------------------------------------------------

/// `(doctype, name)` in the graph of referring documents; the name goes through [`py_key`], so `5` and `"5"` are two
/// documents as in a Python dict.
type Key = (String, String);

/// A document in the graph of referring documents: the name as in the DB (a number for autoincrement) and its distance
/// from the root.
struct Found {
    name: Value,
    depth: usize,
}

fn key_of(doctype: &str, name: &Value) -> FrappeResult<Key> {
    let name = py_key(&name.to_json())
        .map_err(|t| FrappeError::internal(format!("document name of type {t}")))?;
    Ok((doctype.to_owned(), name))
}

/// `collect_deletion_blockers(doctype, name, limit)`: the documents that block the delete, deepest first; `None` =
/// the graph exceeds `limit`. Documents that the user cannot read are not returned and not traversed.
pub(super) async fn collect_deletion_blockers(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    limit: Option<usize>,
) -> FrappeResult<Option<Vec<Json>>> {
    let root = Value::from(name);
    let mut queue = VecDeque::from([(doctype.to_owned(), root.clone(), 0)]);
    let root_key = key_of(doctype, &root)?;
    let mut graph = IndexMap::from([(
        root_key,
        Found {
            name: root,
            depth: 0,
        },
    )]);
    while let Some((doctype, name, depth)) = queue.pop_front() {
        let st = stand_in(&doctype, name);
        let (method, fetch) = (LinkMethod::Delete, limit.map(|n| n + 1));
        let Ok(mut links) = backlinks::get_linked_docs(ctx, &st, method, fetch).await? else {
            return Ok(None);
        };
        let Ok(dynamic) = backlinks::get_dynamic_linked_docs(ctx, &st, method, fetch).await? else {
            return Ok(None);
        };
        links.extend(dynamic);
        for link in links {
            let (doctype, name) = (link.reference_doctype, link.reference_docname);
            let key = key_of(&doctype, &name)?;
            if graph.contains_key(&key) {
                continue;
            }
            if limit.is_some_and(|n| graph.len() > n) {
                return Ok(None);
            }
            let text = pyval::cstr(&name);
            let perm = HasPerm::new(&doctype, "read").name(&text).quiet();
            if !karat_perm::has_permission(ctx, perm).await? {
                continue;
            }
            let depth = depth + 1;
            graph.insert(
                key,
                Found {
                    name: name.clone(),
                    depth,
                },
            );
            queue.push_back((doctype, name, depth));
        }
    }
    Ok(Some(deepest_first(graph)))
}

/// `frappe._dict(doctype=..., name=...)`: the link search only reads the DocType and the name.
fn stand_in(doctype: &str, name: Value) -> DocState {
    let mut doc = Document::new(doctype);
    doc.set("name", name);
    DocState::from_loaded(doc, Metas::single(DocMeta::new(doctype)))
}

/// Deepest referring documents first; the order in which they were found is kept within one depth. The root is not
/// included.
fn deepest_first(graph: IndexMap<Key, Found>) -> Vec<Json> {
    let mut docs: Vec<(Key, Found)> = graph.into_iter().skip(1).collect();
    docs.sort_by_key(|(_, found)| std::cmp::Reverse(found.depth));
    docs.into_iter()
        .map(|((dt, _), found)| json!({"doctype": dt, "name": found.name.to_json()}))
        .collect()
}

/// `@frappe.whitelist() def get_linked_docs_to_delete(doctype: str, name: str) -> dict`.
fn get_linked_docs_to_delete<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.str("name").unwrap_or_default().to_owned();
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "read").name(&name))
            .await?;
        let limit = Some(MAX_LINKED_DOCUMENTS_LISTED);
        let found = collect_deletion_blockers(ctx, &doctype, &name, limit).await?;
        let truncated = found.is_none();
        let docs = found.unwrap_or_default();
        Ok(Some(
            json!({"docs": docs, "count": docs.len(), "truncated": truncated}),
        ))
    })
}

/// `@frappe.whitelist() def delete_all_linked_docs(docs: str | list | None = None, root_doctype: str | None = None,
/// root_name: str | None = None) -> dict | None`: all or nothing, root last.
fn delete_all_linked_docs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let action = Action::Delete;
        let root_doctype = args.str("root_doctype").map(str::to_owned);
        let root_name = args.str("root_name").map(str::to_owned);
        let (rdt, rname) = (root_doctype.as_deref(), root_name.as_deref());
        let none = Json::Null;
        let docs = match args.get("docs") {
            None | Some(Json::Null) => {
                return enqueue_discovery(ctx, action, rdt, rname, &none).await;
            }
            Some(v) => deduplicated(&karat_core::json::parse_json(v)?)?,
        };
        let mut to_delete = docs;
        if to_delete.len() > MAX_SYNCHRONOUS_LINKED_DOCS {
            let docs = to_delete.into_iter().map(Json::Object).collect();
            return super::linked_job::enqueue(ctx, docs, action, (rdt, rname), &none, false).await;
        }
        if let (Some(dt), Some(name)) = (
            rdt.filter(|s| !s.is_empty()),
            rname.filter(|s| !s.is_empty()),
        ) {
            let limit = Some(MAX_LINKED_DOCUMENTS_LISTED);
            let kept =
                keep_currently_linked(ctx, to_delete, action, (dt, name), &none, limit).await?;
            let Some(kept) = kept else {
                return enqueue_discovery(ctx, action, rdt, rname, &none).await;
            };
            to_delete = kept;
            // Root last: its `on_trash` can remove a blocker that cannot be removed in any other way.
            let mut root = Map::new();
            root.insert("doctype".into(), json!(dt));
            root.insert("name".into(), json!(name));
            to_delete.push(root);
        }
        process_in_dependency_order(ctx, to_delete, action, None).await?;
        Ok(None)
    })
}

/// Register the methods of the Links menu and of the cascading delete.
pub fn register(reg: &mut Registry) {
    let str_ = |name| Param::required(name, ParamType::Str);
    let m = |f: &str, h| MethodSpec::new(&format!("frappe.desk.form.linked_with.{f}"), h);
    reg.method(m("get", get).params(&[str_("doctype"), str_("docname")]));
    reg.method(
        m("get_linked_docs_to_delete", get_linked_docs_to_delete)
            .params(&[str_("doctype"), str_("name")]),
    );
    reg.method(
        m("delete_all_linked_docs", delete_all_linked_docs).params(&[
            Param::with_default("docs", STR_ANYLIST_NONE),
            Param::with_default("root_doctype", STR_NONE),
            Param::with_default("root_name", STR_NONE),
        ]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn deepest_first_without_root() {
        let graph: IndexMap<Key, Found> = [
            (Value::from("akar"), 0),
            (Value::Int(5), 1),
            (Value::from("5"), 1),
            (Value::from("c"), 2),
        ]
        .into_iter()
        .map(|(name, depth)| (key_of("ToDo", &name).unwrap(), Found { name, depth }))
        .collect();
        let names: Vec<Json> = deepest_first(graph)
            .into_iter()
            .map(|d| d["name"].clone())
            .collect();
        assert_eq!(names, [json!("c"), json!(5), json!("5")]);
    }

    #[test]
    fn filter_per_field_link() {
        assert_eq!(
            equals_name("KT Child", &json!(["a", "b"]), "x"),
            [
                json!(["KT Child", "a", "=", "x"]),
                json!(["KT Child", "b", "=", "x"])
            ]
        );
        assert_eq!(
            equals_name("ToDo", &json!("role"), "x"),
            [json!(["ToDo", "role", "=", "x"])]
        );
    }
}
