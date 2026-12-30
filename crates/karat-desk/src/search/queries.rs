//! Custom queries of `search_widget` (S8 W2): the registry of Rust functions that replaces
//! `frappe.call(query, ...)`, including `frappe/core/doctype/user/user.py:user_query` (frappe's `standard_queries`
//! hook) and the decorator `frappe/__init__.py:validate_and_sanitize_search_inputs`.
//!
//! Query name resolution matches `search_widget` (`frappe/desk/search.py` 189-229): `override_whitelisted_method`,
//! `frappe.get_attr` (`App ... is not installed`, module import, attribute), then `is_whitelisted`.
//! `PermissionError`, `AppNotInstalledError`, and `ImportError` outside developer mode become the HTML 404 page of
//! `respond_as_web_page`. A whitelisted function that is not in [`QUERIES`] is called through the Karat method
//! registry (`frappe.call` with positional arguments, [`call_registered`]); one that is not registered in Karat is
//! answered with D-4 (S-DESK-02).

use super::pyfn::Cell;
use super::translate::Translator;
use super::widget::Rows;
use super::widget_queries;
use crate::masters::queries as masters;
use indexmap::IndexSet;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{QueryOutput, py};
use karat_http::pipeline::{Attr, check_app_installed};
use karat_http::pymodule::Lookup;
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// The arguments of `frappe.call(query, doctype, txt, searchfield, start, page_length, filters, as_dict=...,
/// reference_doctype=..., ignore_user_permissions=..., link_fieldname=...)`.
#[derive(Debug, Clone)]
pub struct QueryCall {
    pub doctype: String,
    pub txt: String,
    pub searchfield: String,
    pub start: i64,
    pub page_length: i64,
    pub filters: Json,
    pub as_dict: bool,
    pub reference_doctype: Option<String>,
    pub ignore_user_permissions: bool,
    pub link_fieldname: Option<String>,
    /// `frappe.flags.ignore_user_permissions_for_doctype` (search.py 199-200): the query engine ignores User
    /// Permissions for this DocType (`database/query.py:Engine.get_query` 308).
    pub ignore_user_permissions_for_doctype: Option<String>,
}

/// A Rust custom query function.
pub type QueryFn = for<'a> fn(&'a mut Ctx, QueryCall) -> BoxFuture<'a, FrappeResult<Rows>>;

/// The ported custom queries, by whitelisted path.
pub const QUERIES: &[(&str, QueryFn)] = &[
    ("frappe.core.doctype.user.user.user_query", user_query),
    // M5 S15 (S-DESK-02 split): the User Permission form (`applicable_for`) and Role.
    (
        "frappe.core.doctype.user_permission.user_permission.get_applicable_for_doctype_list",
        get_applicable_for_doctype_list,
    ),
    ("frappe.core.doctype.role.role.role_query", role_query),
    // M6 S13 (S-DESK-02): filter DocType report Permitted Documents For User.
    (QUERY_DOCTYPES, query_doctypes),
    // M6 S34: the number card and chart dialogs.
    (widget_queries::CARDS, widget_queries::cards_for_user),
    (widget_queries::CHARTS, widget_queries::charts_for_user),
    // M6 S36.
    (
        masters::FILTER_DOCTYPES,
        masters::filter_dynamic_link_doctypes,
    ),
    (masters::ADDRESS_QUERY, masters::address_query),
    (masters::CONTACT_QUERY, masters::contact_query),
    (masters::LOG_DOCTYPES, masters::get_log_doctypes),
];

const QUERY_DOCTYPES: &str =
    "frappe.core.report.permitted_documents_for_user.permitted_documents_for_user.query_doctypes";

/// The result of query name resolution.
pub enum Resolved {
    Port(QueryFn),
    /// Another whitelisted method: `frappe.call(query, ...)` through the Karat registry.
    Call(String),
    /// `PermissionError`/`AppNotInstalledError`/`ImportError` (caught by `search_widget`).
    NotFound(FrappeError),
}

/// `frappe.override_whitelisted_method(query)`: the last override of the site's `override_whitelisted_methods`
/// hook.
pub async fn override_whitelisted_method(ctx: &mut Ctx, query: &str) -> FrappeResult<String> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    Ok(hooks
        .dict("override_whitelisted_methods")
        .and_then(|m| m.get(query))
        .and_then(Json::as_array)
        .and_then(|a| a.last())
        .and_then(Json::as_str)
        .unwrap_or(query)
        .to_owned())
}

/// `is_whitelisted(frappe.get_attr(query))`.
pub async fn resolve(ctx: &mut Ctx, query: &str) -> FrappeResult<Resolved> {
    if let Err(e) = check_app_installed(ctx, query).await {
        return match e.exc {
            ExcType::AppNotInstalledError => Ok(Resolved::NotFound(e)),
            _ => Err(e),
        };
    }
    let (module, attr) = query.rsplit_once('.').unwrap_or(("", query));
    // `is_whitelisted`: `throw(..., PermissionError, title="Method Not Allowed")`.
    let not_whitelisted = || {
        Resolved::NotFound(FrappeError::new(
            ExcType::PermissionError,
            format!("Function {module}.{attr} is not whitelisted."),
        ))
    };
    let whitelisted = || match QUERIES.iter().find(|(path, _)| *path == query) {
        Some((_, f)) => Resolved::Port(*f),
        None => Resolved::Call(query.to_owned()),
    };
    let found = match karat_http::api::find_attr(ctx, module, attr)? {
        Attr::Method(spec) if spec.unchecked => return Ok(not_whitelisted()),
        Attr::Method(_) => return Ok(whitelisted()),
        Attr::Source(found) => found,
    };
    match found {
        Lookup::EmptyModuleName => Err(FrappeError::new(ExcType::ValueError, "Empty module name")),
        Lookup::NoAttribute { module, attr } => Err(FrappeError::new(
            ExcType::AttributeError,
            format!("module '{module}' has no attribute '{attr}'"),
        )),
        found @ Lookup::NoModule { .. } => Ok(Resolved::NotFound(FrappeError::new(
            ExcType::ImportError,
            found.error_text().unwrap_or_default(),
        ))),
        Lookup::Function { whitelist: None } => Ok(not_whitelisted()),
        Lookup::Function { whitelist: Some(_) } | Lookup::Other => Ok(whitelisted()),
    }
}

/// A JSON value from a method as a row cell.
fn json_cell(v: &Json) -> Cell {
    Cell::plain(match v {
        Json::Null => Value::Null,
        Json::String(s) => Value::Str(s.clone()),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap_or(f64::NAN)),
        },
        other => Value::Json(other.clone()),
    })
}

/// `frappe.call(query, doctype, txt, searchfield, start, page_length, filters, as_dict=..., reference_doctype=...,
/// ignore_user_permissions=..., link_fieldname=...)` for a whitelisted method registered in the Karat registry
/// (binding and type validation of `MethodSpec::call_bind`). A method that is not registered, or a result that is
/// not a list of rows, is answered with D-4.
pub async fn call_registered(ctx: &mut Ctx, query: &str, call: QueryCall) -> FrappeResult<Rows> {
    let args = vec![
        Json::String(call.doctype),
        Json::String(call.txt),
        Json::String(call.searchfield),
        Json::from(call.start),
        Json::from(call.page_length),
        call.filters,
    ];
    let mut kwargs = Map::new();
    kwargs.insert("as_dict".into(), Json::Bool(call.as_dict));
    kwargs.insert(
        "reference_doctype".into(),
        call.reference_doctype.map_or(Json::Null, Json::String),
    );
    kwargs.insert(
        "ignore_user_permissions".into(),
        Json::Bool(call.ignore_user_permissions),
    );
    kwargs.insert(
        "link_fieldname".into(),
        call.link_fieldname.map_or(Json::Null, Json::String),
    );
    let out = match karat_http::call_method(ctx, query, args, kwargs).await {
        Ok(out) => out.unwrap_or(Json::Null),
        Err(e)
            if e.exc == ExcType::NotImplementedError
                && e.message == format!("Karat M1: frappe.call {query}") =>
        {
            // STUB S-DESK-02: a whitelisted query that is not in the Rust registries (neither QUERIES nor the method
            // registry).
            return Err(ctx.not_implemented(format!("search_widget query {query}")));
        }
        Err(e) => return Err(e),
    };
    let Json::Array(items) = out else {
        // STUB S-DESK-02: the result of the custom query is not a list of rows.
        return Err(
            ctx.not_implemented(format!("search_widget query {query} result is not a list"))
        );
    };
    if items.iter().all(Json::is_array) {
        return Ok(Rows::Lists(
            items
                .iter()
                .map(|r| {
                    r.as_array()
                        .map(|a| a.iter().map(json_cell).collect())
                        .unwrap_or_default()
                })
                .collect(),
        ));
    }
    if items.iter().all(Json::is_object) {
        return Ok(Rows::Dicts(
            items
                .iter()
                .map(|r| {
                    r.as_object()
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), json_cell(v))).collect())
                        .unwrap_or_default()
                })
                .collect(),
        ));
    }
    // STUB S-DESK-02: mixed result rows of a custom query (not list/dict).
    Err(ctx.not_implemented(format!("search_widget query {query} mixed rows")))
}

/// `make_dict_from_filter_list(filters)` (`query_filters_as_dict`): `{f[1]: f[3] if f[2] == "=" else [f[2], f[3]]}`.
pub fn make_dict_from_filter_list(filters: &[Json]) -> FrappeResult<Json> {
    let mut out = Map::new();
    for f in filters {
        let items = match f {
            Json::Array(a) => a.clone(),
            Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not subscriptable", py::type_name(other)),
                ));
            }
        };
        let (Some(field), Some(op), Some(value)) = (items.get(1), items.get(2), items.get(3))
        else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                match f {
                    Json::String(_) => "string index out of range",
                    _ => "list index out of range",
                },
            ));
        };
        let key = match field {
            Json::String(s) => s.clone(),
            Json::Array(_) | Json::Object(_) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("unhashable type: '{}'", py::type_name(field)),
                ));
            }
            // STUB S-DESK-02: a non-str Python dict key (int/float/bool/None) cannot be represented in a JSON object.
            other => {
                return Err(FrappeError::not_implemented(format!(
                    "make_dict_from_filter_list key {}",
                    py::type_name(other)
                )));
            }
        };
        let v = if op == "=" {
            value.clone()
        } else {
            Json::Array(vec![op.clone(), value.clone()])
        };
        out.insert(key, v);
    }
    Ok(Json::Object(out))
}

/// The decorator `validate_and_sanitize_search_inputs`: `sanitize_searchfield`, `cint(start)`, `cint(page_len)`,
/// then `[]` if `doctype` is truthy but not in `tabDocType`.
pub(crate) async fn sanitize_inputs(ctx: &mut Ctx, call: &QueryCall) -> FrappeResult<bool> {
    sanitize_search_inputs(ctx, &call.doctype, &call.searchfield).await
}

/// [`sanitize_inputs`] for a query that is registered as a method in another crate; `false`: its result is `[]`.
pub async fn sanitize_search_inputs(
    ctx: &mut Ctx,
    doctype: &str,
    searchfield: &str,
) -> FrappeResult<bool> {
    super::widget::sanitize_searchfield(ctx, searchfield)?;
    if doctype.is_empty() {
        return Ok(true);
    }
    super::ignore_perm::doctype_exists(ctx, doctype).await
}

/// `user_query(doctype, txt, searchfield, start, page_len, filters)`.
fn user_query<'a>(ctx: &'a mut Ctx, call: QueryCall) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        // `validate_argument_types` wraps the `validate_and_sanitize_search_inputs` wrapper (`co_argcount` 0):
        // the types of positional arguments from `search_widget` are not validated, so any `filters` is accepted.
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let like = Json::String(format!("%{}%", call.txt));
        let mut list_filters = Map::new();
        list_filters.insert("enabled".into(), Json::from(1));
        list_filters.insert("docstatus".into(), serde_json::json!(["<", 2]));
        let mut or_filters = vec![serde_json::json!([call.searchfield, "like", like])];
        if call.searchfield.contains("name") {
            for f in ["first_name", "middle_name", "last_name"] {
                or_filters.push(serde_json::json!([f, "like", like]));
            }
        }
        if py::truthy(&call.filters) {
            // `filters.get(...)`: only a dict has `get`.
            let Json::Object(filters) = call.filters.clone() else {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'get'",
                        py::type_name(&call.filters)
                    ),
                ));
            };
            let ignore_user_type = filters.get("ignore_user_type").is_some_and(py::truthy);
            // `frappe.session.data.user_type`: only a login session (`Session.start`) sets it; API token requests
            // use `session.data` without `user_type` (checked against the oracle: `ignore_user_type` does not apply).
            let session_user_type = ctx
                .ext
                .get::<karat_auth::Session>()
                .and_then(|s| s.data.get("user_type"))
                .and_then(Json::as_str);
            if !(ignore_user_type && session_user_type == Some("System User")) {
                list_filters.insert(
                    "user_type".into(),
                    serde_json::json!(["!=", "Website User"]),
                );
            }
            let mut filters = filters;
            filters.shift_remove("ignore_user_type");
            for (k, v) in filters {
                list_filters.insert(k, v);
            }
        }
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), Json::Object(list_filters));
        kwargs.insert("fields".into(), serde_json::json!(["name", "full_name"]));
        kwargs.insert("limit_start".into(), Json::from(call.start));
        kwargs.insert("limit_page_length".into(), Json::from(call.page_length));
        kwargs.insert("order_by".into(), Json::String("name asc".into()));
        kwargs.insert("or_filters".into(), Json::Array(or_filters));
        kwargs.insert("as_list".into(), Json::Bool(true));
        if call.ignore_user_permissions_for_doctype.as_deref() == Some("User") {
            kwargs.insert("ignore_user_permissions".into(), Json::Bool(true));
        }
        let out = crate::client::frappe_get_list(ctx, "User", kwargs).await?;
        Ok(match out {
            QueryOutput::Lists(rows) => Rows::Lists(
                rows.into_iter()
                    .map(|r| r.into_iter().map(Cell::plain).collect())
                    .collect(),
            ),
            QueryOutput::Dicts(rows) => Rows::Lists(
                rows.into_iter()
                    .map(|r| r.into_values().map(Cell::plain).collect())
                    .collect(),
            ),
            QueryOutput::Pluck(vals) => Rows::Lists(
                vals.into_iter()
                    .map(|v: Value| vec![Cell::plain(v)])
                    .collect(),
            ),
        })
    })
}

/// Python slice `list[start:stop]` (negative indexes count from the end, then clamped to `0..=len`).
pub fn py_slice_bounds(len: usize, start: i64, stop: i64) -> (usize, usize) {
    let n = i64::try_from(len).unwrap_or(i64::MAX);
    let clamp = |i: i64| -> usize {
        let i = if i < 0 { (i + n).max(0) } else { i.min(n) };
        usize::try_from(i).unwrap_or(0)
    };
    let (a, b) = (clamp(start), clamp(stop));
    (a, b.max(a))
}

/// Python `filters.get("doctype")` on the query's `filters` argument (only a dict has `get`).
fn filters_get(filters: &Json, key: &str) -> FrappeResult<Json> {
    match filters {
        Json::Object(m) => Ok(m.get(key).cloned().unwrap_or(Json::Null)),
        other => Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{}' object has no attribute 'get'", py::type_name(other)),
        )),
    }
}

/// `core/doctype/user_permission/user_permission.py:get_applicable_for_doctype_list(doctype, txt, searchfield,
/// start, page_len, filters)` (decorator `validate_and_sanitize_search_inputs`): the keys of
/// `frappe.desk.form.linked_with.get_linked_doctypes(filters["doctype"], True)` plus the `child_doctype` of each
/// entry, then the DocType itself; `txt` filters with `txt.lower() in d.lower()`; `sort()`; slice
/// `[start:page_len]` (not `[start:start + page_len]`, docs/m5/users.md J13: the second page is empty; duplicates
/// are kept, replicated).
fn get_applicable_for_doctype_list<'a>(
    ctx: &'a mut Ctx,
    call: QueryCall,
) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let actual = filters_get(&call.filters, "doctype")?;
        // `get_linked_doctypes` is whitelisted: even a Python call from inside goes through v16 type validation
        // (`typing_validations.transform_parameter_types`), so a `filters.doctype` that is not str becomes
        // `FrappeTypeError` 417 "Argument 'doctype' in 'frappe.desk.form.linked_with.get_linked_doctypes' should be of
        // type 'str' ..." (oracle, filters `{}`). It goes through the Karat method registry so that the message is the
        // same.
        let out = karat_http::call_method(
            ctx,
            "frappe.desk.form.linked_with.get_linked_doctypes",
            vec![actual.clone(), Json::Bool(true)],
            Map::new(),
        )
        .await?;
        let Some(Json::Object(map)) = out else {
            return Err(FrappeError::internal(
                "get_linked_doctypes did not return a dict",
            ));
        };
        let actual = actual.as_str().unwrap_or_default().to_owned();
        let mut list: Vec<String> = Vec::new();
        for (dt, info) in &map {
            list.push(dt.clone());
            // `linked_doctype_values.get("child_doctype")` truthy.
            if let Some(Json::String(child)) = info.get("child_doctype")
                && !child.is_empty()
            {
                list.push(child.clone());
            }
        }
        list.push(actual);
        if !call.txt.is_empty() {
            let needle = call.txt.to_lowercase();
            list.retain(|d| d.to_lowercase().contains(&needle));
        }
        list.sort();
        let (a, b) = py_slice_bounds(list.len(), call.start, call.page_length);
        Ok(Rows::Lists(
            list[a..b]
                .iter()
                .map(|d| vec![Cell::plain(Value::from(d.as_str()))])
                .collect(),
        ))
    })
}

/// `core/doctype/role/role.py:role_query(doctype, txt, searchfield, start, page_len, filters)`:
/// `frappe.get_all("Role", limit_start=start, limit_page_length=page_len, filters=[name like %txt%, is_custom = 0,
/// name != All], as_list=True)` (the `filters` argument is ignored).
fn role_query<'a>(ctx: &'a mut Ctx, call: QueryCall) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let args = karat_db::query::ExecuteArgs::new()
            .set("limit_start", Json::from(call.start))
            .set("limit_page_length", Json::from(call.page_length))
            .set(
                "filters",
                serde_json::json!([
                    ["Role", "name", "like", format!("%{}%", call.txt)],
                    ["Role", "is_custom", "=", 0],
                    ["Role", "name", "!=", "All"]
                ]),
            );
        let rows =
            karat_db::query::run_list(&mut karat_meta::query_env::CtxEnv::new(ctx), "Role", args)
                .await?;
        Ok(Rows::Lists(
            rows.into_iter()
                .map(|r| r.into_values().map(Cell::plain).collect())
                .collect(),
        ))
    })
}

/// `permitted_documents_for_user.py:query_doctypes(doctype, txt, searchfield, start, page_len, filters)`: no child
/// tables; Singles only with `include_single_doctypes`. `start` and `page_len` are ignored.
///
/// The list is the DocTypes that the SESSION user can read plus the DocShares of `filters.user`: upstream's
/// `UserPermissions(user)` calls `get_valid_perms()` and `get_shared_doctypes()` without a user.
fn query_doctypes<'a>(ctx: &'a mut Ctx, call: QueryCall) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        // `UserPermissions(user)`: `name or frappe.session.user`.
        let session = ctx.user.clone();
        let user = match filters_get(&call.filters, "user")? {
            u if py::truthy(&u) => py::str_of(&u),
            _ => session.clone(),
        };
        let roles = karat_perm::roles::session_roles(ctx).await?;
        let lists = karat_perm::boot::build_permissions(ctx, &session, &roles).await?;
        let with_single = py::truthy(&filters_get(&call.filters, "include_single_doctypes")?);
        let singles: HashSet<String> = names(
            ctx,
            "SELECT `name` FROM `tabDocType` WHERE `issingle` = 1",
            &[],
        )
        .await?
        .into_iter()
        .collect();
        let shared = names(
            ctx,
            "SELECT DISTINCT `share_doctype` AS `name` FROM `tabDocShare` WHERE `user` = ? AND `read` = 1",
            &[Value::from(user.as_str())],
        )
        .await?;
        let mut doctypes: IndexSet<String> = lists.can_read.into_iter().collect();
        // A readable `read_only` DocType is only in `all_read` and is removed from `can_read` again
        // (`no_list_view_link`).
        let hidden: HashSet<String> = lists
            .all_read
            .into_iter()
            .filter(|dt| !doctypes.contains(dt))
            .collect();
        doctypes.extend(shared.into_iter().filter(|dt| !hidden.contains(dt)));
        let tr = Translator::load(ctx, "query_doctypes").await?;
        let needle = call.txt.to_lowercase().replace('%', "");
        Ok(Rows::Lists(
            doctypes
                .into_iter()
                .filter(|dt| tr.tr(dt).to_lowercase().contains(&needle))
                .filter(|dt| with_single || !singles.contains(dt))
                .map(|dt| vec![Cell::plain(Value::Str(dt))])
                .collect(),
        ))
    })
}

/// The `name` column of the `sql` result.
async fn names(ctx: &mut Ctx, sql: &str, args: &[Value]) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, args).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect())
}

/// The arguments of a query that is called directly through `/api/method`.
pub(super) fn direct_call(args: &Args) -> QueryCall {
    let text = |k: &str| args.str(k).unwrap_or_default().to_owned();
    QueryCall {
        doctype: text("doctype"),
        txt: text("txt"),
        searchfield: text("searchfield"),
        start: args.int("start").unwrap_or(0),
        page_length: args.int("page_len").unwrap_or(0),
        filters: args.get("filters").cloned().unwrap_or_default(),
        as_dict: false,
        reference_doctype: None,
        ignore_user_permissions: false,
        link_fieldname: None,
        ignore_user_permissions_for_doctype: None,
    }
}

/// `query_doctypes` called directly through `/api/method`.
fn query_doctypes_method(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let call = direct_call(&args);
        Ok(Some(query_doctypes(ctx, call).await?.to_json()))
    })
}

pub fn register(reg: &mut Registry) {
    widget_queries::register(reg);
    reg.method(
        MethodSpec::new(QUERY_DOCTYPES, query_doctypes_method).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("txt", ParamType::Str),
            Param::required("searchfield", ParamType::Str),
            Param::required("start", ParamType::Int),
            Param::required("page_len", ParamType::Int),
            Param::required("filters", ParamType::Union(&[Atom::DictStrAny])),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn python_slice() {
        // `[start:page_len]`: the second page (start 10, page_len 10) is empty (J13).
        assert_eq!(py_slice_bounds(12, 10, 10), (10, 10));
        assert_eq!(py_slice_bounds(12, 0, 10), (0, 10));
        assert_eq!(py_slice_bounds(5, 0, 20), (0, 5));
        assert_eq!(py_slice_bounds(5, -2, 20), (3, 5));
        assert_eq!(py_slice_bounds(5, 3, 1), (3, 3));
        assert_eq!(py_slice_bounds(5, 0, -1), (0, 4));
    }

    #[test]
    fn filter_list_to_dict() {
        let f = vec![
            json!(["User", "user_type", "=", "System User"]),
            json!(["User", "name", "like", "%a%"]),
        ];
        assert_eq!(
            make_dict_from_filter_list(&f).unwrap(),
            json!({"user_type": "System User", "name": ["like", "%a%"]})
        );
        assert!(make_dict_from_filter_list(&[json!(["User", "x"])]).is_err());
        assert!(make_dict_from_filter_list(&[json!(5)]).is_err());
    }
}
