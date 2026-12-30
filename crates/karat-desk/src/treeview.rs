//! Desk tree view: `frappe/desk/treeview.py` and `frappe/utils/nestedset.py:rebuild_tree_for_doctype`.

use crate::client_write::doc_from_dict;
use crate::search::queries::{self, Resolved};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::ast::Term;
use karat_db::query::{Access, GetQuery, QueryMode, RunOpts, exec};
use karat_doc::{lifecycle, nestedset, shadow};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::PermEnv;
use karat_perm::user_perm::scrub;
use serde_json::{Map, Value as Json, json};

const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
const STR_INT_BOOL: ParamType = ParamType::Union(&[Atom::Str, Atom::Int, Atom::Bool]);

/// The tree depth that `get_all_nodes` walks; a deeper tree is a `ValidationError`.
const MAX_DEPTH: usize = 1_000;

/// `get_children(doctype, parent="", include_disabled=False, **filters)`: the direct children of one node that the
/// user may read.
fn get_children<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default();
        let parent = args.str("parent").unwrap_or_default();
        let include_disabled = match args.get("include_disabled") {
            Some(v @ Json::String(_)) => karat_core::pystr::truthy(&crate::rest::sbool(v)),
            v => v.is_some_and(karat_core::pystr::truthy),
        };
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        let title = meta
            .get_str("title_field")
            .filter(|f| !f.is_empty())
            .unwrap_or("name");
        let fields = json!([
            "name as value",
            format!("{title} as title"),
            "is_group as expandable"
        ]);
        let mut filters = vec![json!(["docstatus", "<", 2])];
        if !include_disabled
            && karat_doc::custom::custom_field::has_column(ctx, doctype, "disabled").await?
        {
            filters.push(json!(["disabled", "=", 0]));
        }
        let (filters, order_by) = (Json::Array(filters), json!("name asc"));
        let mut q = GetQuery::new(doctype, &fields);
        q.mode = QueryMode::Qb;
        q.access = Access::Perm;
        q.filters = Some(&filters);
        q.order_by = Some(&order_by);
        let mut env = PermEnv::new(ctx, None);
        let mut query = karat_db::query::get_query(&q, &mut env).await?;
        let column = Term::col(&query.ast().from, &nestedset::parent_field(&meta));
        query.and_where(column.if_null(Term::val("")).eq(Term::val(parent)));
        let mut log = Vec::new();
        let rows = exec::run(&query, &mut env, &RunOpts::default(), &mut log).await?;
        Ok(Some(rows.into_json()))
    })
}

/// `d.get("value")` of nodes that are `expandable`.
fn expandable(data: &Json) -> impl Iterator<Item = Json> + '_ {
    data.as_array()
        .into_iter()
        .flatten()
        .filter(|d| d.get("expandable").is_some_and(karat_core::pystr::truthy))
        .map(|d| d.get("value").cloned().unwrap_or(Json::Null))
}

/// `get_all_nodes(doctype, label, parent, tree_method, **filters)` ("Expand All"): all nodes through `tree_method`.
fn get_all_nodes<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut filters = args.into_map();
        let mut take = |k: &str| filters.shift_remove(k).unwrap_or(Json::Null);
        let [doctype, label, parent, tree_method] =
            ["doctype", "label", "parent", "tree_method"].map(&mut take);
        take("cmd");
        take("data");
        let method = tree_method_path(ctx, &tree_method).await?;
        let call = |parent: &Json| vec![doctype.clone(), parent.clone()];
        let data = karat_http::call_method(ctx, &method, call(&parent), filters.clone())
            .await?
            .unwrap_or(Json::Null);
        filters.insert("is_root".to_owned(), Json::Bool(false));
        let mut to_check: Vec<(Json, usize)> = expandable(&data).map(|v| (v, 1)).collect();
        let mut out = vec![json!({"parent": label, "data": data})];
        while let Some((parent, depth)) = to_check.pop() {
            if depth > MAX_DEPTH {
                return Err(ctx.throw(ExcType::ValidationError, "The tree is too deep to expand"));
            }
            let data = karat_http::call_method(ctx, &method, call(&parent), filters.clone())
                .await?
                .unwrap_or(Json::Null);
            to_check.extend(expandable(&data).map(|v| (v, depth + 1)));
            out.push(json!({"parent": parent, "data": data}));
        }
        Ok(Some(Json::Array(out)))
    })
}

/// `override_whitelisted_method`, `get_attr`, then `is_whitelisted` on `tree_method`.
async fn tree_method_path(ctx: &mut Ctx, tree_method: &Json) -> FrappeResult<String> {
    let Json::String(asked) = tree_method else {
        let why = "'NoneType' object has no attribute 'split'";
        return Err(no_method(ctx, "None", why));
    };
    let path = queries::override_whitelisted_method(ctx, asked).await?;
    match queries::resolve(ctx, &path).await {
        Ok(Resolved::NotFound(e)) if e.exc == ExcType::PermissionError => {
            let (module, name) = path.rsplit_once('.').unwrap_or(("", &path));
            Err(crate::rest::not_whitelisted(ctx, module, name))
        }
        Ok(Resolved::NotFound(e)) => Err(no_method(ctx, &path, &e.message)),
        Ok(_) => Ok(path),
        Err(e) if e.exc == ExcType::NotImplementedError => Err(e),
        Err(e) => Err(no_method(ctx, &path, &e.message)),
    }
}

fn no_method(ctx: &mut Ctx, method: &str, why: &str) -> FrappeError {
    let msg = format!("Failed to get method for command {method} with {why}");
    ctx.throw(ExcType::ValidationError, msg)
}

/// `make_tree_args(**frappe.form_dict)`.
fn make_tree_args(mut args: Map<String, Json>) -> FrappeResult<Map<String, Json>> {
    let missing = |k: &str| FrappeError::new(ExcType::KeyError, format!("'{k}'"));
    args.shift_remove("cmd");
    let doctype = args
        .get("doctype")
        .cloned()
        .ok_or_else(|| missing("doctype"))?;
    let field = format!("parent_{}", scrub(doctype.as_str().unwrap_or_default()));
    let is_root = args.get_mut("is_root").ok_or_else(|| missing("is_root"))?;
    match is_root.as_str() {
        Some("false") => *is_root = Json::Bool(false),
        Some("true") => *is_root = Json::Bool(true),
        _ => {}
    }
    let parent = args
        .get("parent")
        .filter(|v| karat_core::pystr::truthy(v))
        .or_else(|| args.get(&field))
        .cloned()
        .unwrap_or(Json::Null);
    if doctype != parent {
        args.insert(field, parent);
    }
    Ok(args)
}

/// `add_node()`: a new node from the tree view dialog.
fn add_node<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let args = make_tree_args(ctx.form_dict.clone())?;
        let mut st = doc_from_dict(ctx, args).await?;
        st.shadow_path = Some(shadow::path_of(&st));
        lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

/// `rebuild_tree_for_doctype(doctype)` (the "Rebuild Tree" button).
fn rebuild_tree<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        nestedset::rebuild_tree(ctx, args.str("doctype").unwrap_or_default()).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.treeview.get_children", get_children)
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::with_default("parent", ParamType::Str),
                Param::with_default("include_disabled", STR_INT_BOOL),
            ])
            .kwargs(),
    );
    reg.method(
        MethodSpec::new("frappe.desk.treeview.get_all_nodes", get_all_nodes)
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("label", ParamType::Str),
                Param::required("parent", ParamType::Str),
                Param::required("tree_method", STR_NONE),
            ])
            .kwargs(),
    );
    reg.method(MethodSpec::new("frappe.desk.treeview.add_node", add_node));
    reg.method(
        MethodSpec::new(
            "frappe.utils.nestedset.rebuild_tree_for_doctype",
            rebuild_tree,
        )
        .params(&[Param::required("doctype", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn args(v: Json) -> FrappeResult<Map<String, Json>> {
        make_tree_args(v.as_object().unwrap().clone())
    }

    #[test]
    fn new_node_arguments() {
        let out = args(
            json!({"cmd": "x", "doctype": "Sales Area", "parent": "Asia", "is_root": "false"}),
        );
        assert_eq!(
            Json::Object(out.unwrap()),
            json!({"doctype": "Sales Area", "parent": "Asia", "is_root": false, "parent_sales_area": "Asia"})
        );
        // Root: `parent` = the DocType name, the parent field is not filled.
        let out = args(json!({"doctype": "Sales Area", "parent": "Sales Area", "is_root": "true"}));
        assert_eq!(out.unwrap().get("parent_sales_area"), None);
        // Empty `parent`: the parent field sent by the client is used.
        let out = args(json!({"doctype": "A B", "parent": "", "parent_a_b": "X", "is_root": 0}));
        assert_eq!(out.unwrap()["parent_a_b"], json!("X"));
        let err = args(json!({"doctype": "A B"})).unwrap_err();
        assert_eq!(
            (err.exc, err.message.as_str()),
            (ExcType::KeyError, "'is_root'")
        );
    }

    #[test]
    fn expanded_nodes() {
        let data = json!([{"value": "a", "expandable": 1}, {"value": "b", "expandable": 0}, {"value": "c"}]);
        assert_eq!(expandable(&data).collect::<Vec<_>>(), [json!("a")]);
        assert_eq!(expandable(&Json::Null).count(), 0);
    }
}
