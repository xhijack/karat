//! Read methods of `frappe/client.py` (FR-API-3/4, docs/m2/api.md 2.11-2.17): `get_list`, `get_count`, `get`,
//! `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions`, `get_time_zone`,
//! `is_document_amended`. The write methods are in `client_write.rs`.
//!
//! Argument validation follows upstream's annotations (`@frappe.whitelist()` + `validate_argument_types`, pydantic
//! smart union in lax mode) through [`ParamType::Union`]. Internal Python calls that pass through the validation
//! wrapper (`get_value` -> `get_list`, `/api/resource` -> `get_list`) use [`karat_http::call_method`].

use crate::reportview;
use crate::rest;
use axum::http::{HeaderValue, header};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::dbutil::{self, SingleFields, SingleOpts, Values};
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryOutput, py};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::{HasPerm, PermEnv};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

/// `str | list | dict[str, typing.Any] | None`.
const FILTERS: ParamType = ParamType::Union(&[Atom::Str, Atom::List, Atom::DictStrAny, Atom::None]);
/// `str | list[str] | None`.
const STR_LIST: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::None]);
/// `bool | int` (annotation `bool | int`, default bool).
const BOOL_INT: ParamType = ParamType::Union(&[Atom::Bool, Atom::Int]);
/// `int | bool`.
const INT_BOOL: ParamType = ParamType::Union(&[Atom::Int, Atom::Bool]);
/// `str | int`.
const STR_INT: ParamType = ParamType::Union(&[Atom::Str, Atom::Int]);
/// `str | None`.
const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);

/// Signature `frappe.client.get_list`.
pub const GET_LIST_PARAMS: [Param; 12] = [
    Param::required("doctype", ParamType::Str),
    Param::with_default(
        "fields",
        ParamType::Union(&[
            Atom::Str,
            Atom::ListOf(&[Atom::Str, Atom::DictStrAny]),
            Atom::None,
        ]),
    ),
    Param::with_default("filters", FILTERS),
    Param::with_default("group_by", STR_LIST),
    Param::with_default("order_by", STR_LIST),
    Param::with_default(
        "limit_start",
        ParamType::Union(&[Atom::Int, Atom::Str, Atom::None]),
    ),
    Param::with_default(
        "limit_page_length",
        ParamType::Union(&[Atom::Int, Atom::Str]),
    ),
    Param::with_default("parent", STR_NONE),
    Param::with_default("debug", BOOL_INT),
    Param::with_default("as_dict", BOOL_INT),
    Param::with_default(
        "or_filters",
        ParamType::Union(&[
            Atom::Str,
            Atom::ListOf(&[Atom::List]),
            Atom::DictStrAny,
            Atom::None,
        ]),
    ),
    Param::with_default("expand", STR_LIST),
];

/// Type name of `frappe.parse_json(dict)` in the pydantic message.
const FRAPPE_DICT: &str = "frappe.types.frappedict._dict";

fn arg<'a>(args: &'a Args, name: &str, default: &'a Json) -> &'a Json {
    args.get(name).unwrap_or(default)
}

/// Pydantic error for an argument that already went through `frappe.parse_json` (a dict becomes `frappe._dict`): the
/// type name of the value in the `FrappeTypeError` message is `frappe.types.frappedict._dict`, not `dict`.
pub fn frappe_dict_type_error(
    mut err: FrappeError,
    parsed: &[&str],
    kwargs: &Map<String, Json>,
) -> FrappeError {
    if err.exc != ExcType::FrappeTypeError {
        return err;
    }
    for p in parsed {
        if kwargs.get(*p).is_some_and(Json::is_object)
            && err.message.starts_with(&format!("Argument '{p}' in "))
            && let Some(head) = err.message.strip_suffix("but got 'dict' instead.")
        {
            err.message = format!("{head}but got '{FRAPPE_DICT}' instead.");
            break;
        }
    }
    err
}

/// `get_safe_filters(filters)` (`utils/__init__.py`): a JSON string that is not a number -> the parsed value; numbers
/// and text that is not JSON stay strings; a value that is not a string stays as it is. Text above the limit (DEV-82)
/// is an error.
pub fn get_safe_filters(filters: &Json) -> FrappeResult<Json> {
    let Json::String(s) = filters else {
        return Ok(filters.clone());
    };
    Ok(match karat_core::json::loads_if_json(s)? {
        Some(Json::Number(_)) | None => filters.clone(),
        Some(v) => v,
    })
}

/// `get_value`: `frappe.parse_json(fieldname)`; text that is not JSON (`TypeError`/`ValueError`) -> `[fieldname]`.
fn value_fields(fieldname: &Json) -> FrappeResult<Json> {
    Ok(match fieldname {
        Json::String(s) => {
            karat_core::json::loads_if_json(s)?.unwrap_or_else(|| json!([fieldname.clone()]))
        }
        other => other.clone(),
    })
}

/// `@frappe.whitelist() def get_list(...)`.
fn get_list<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(get_list_impl(ctx, &args).await?)) })
}

/// Body of `frappe.client.get_list` after argument validation.
pub async fn get_list_impl(ctx: &mut Ctx, args: &Args) -> FrappeResult<Json> {
    let null = Json::Null;
    let doctype = args.str("doctype").unwrap_or_default().to_owned();
    let fields = arg(args, "fields", &null).clone();
    let expand = arg(args, "expand", &null).clone();
    let twenty = Json::from(20);
    let yes = Json::Bool(true);
    let no = Json::Bool(false);
    let as_dict = arg(args, "as_dict", &yes);

    let mut data = Map::new();
    data.insert("doctype".into(), Json::String(doctype.clone()));
    data.insert("parent_doctype".into(), arg(args, "parent", &null).clone());
    data.insert("fields".into(), fields.clone());
    data.insert("filters".into(), arg(args, "filters", &null).clone());
    data.insert("or_filters".into(), arg(args, "or_filters", &null).clone());
    data.insert("group_by".into(), arg(args, "group_by", &null).clone());
    data.insert("order_by".into(), arg(args, "order_by", &null).clone());
    data.insert(
        "limit_start".into(),
        arg(args, "limit_start", &null).clone(),
    );
    data.insert(
        "limit_page_length".into(),
        arg(args, "limit_page_length", &twenty).clone(),
    );
    data.insert("debug".into(), arg(args, "debug", &no).clone());
    data.insert("as_list".into(), Json::Bool(!py::truthy(as_dict)));

    reportview::validate_args(ctx, &mut data).await?;
    let out = frappe_get_list(ctx, &doctype, data).await?;
    // B11 (K-G1-1): the query result is moved to JSON, not copied (S17 profile: copying keys/values per cell ±18% CPU
    // of T3).
    let mut list = out.into_json();

    if !py::truthy(&expand) {
        return Ok(list);
    }
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let links: HashSet<&str> = meta
        .link_fields()
        .into_iter()
        .chain(meta.dynamic_link_fields())
        .filter_map(|f| f.fieldname())
        .collect();
    let mut expand = expand_names(&expand, &links)?;
    // `if fields and not fields[0] == "*": expand = [f for f in expand if f in fields]`.
    if py::truthy(&fields) && !first_is_star(&fields) {
        expand = filter_expand(expand, &fields);
    }
    rest::expand::attach_expanded_links(ctx, &doctype, &mut list, &expand).await?;
    Ok(list)
}

/// `fields[0] == "*"` (string: the first character, list: the first element).
fn first_is_star(fields: &Json) -> bool {
    match fields {
        Json::String(s) => s.starts_with('*'),
        Json::Array(a) => a.first().and_then(Json::as_str) == Some("*"),
        _ => false,
    }
}

/// Iteration of `expand` (a string per character), only what `attach_expanded_links` reads: the names in `links`, each
/// once, and the elements that are not text. Other names and repeats do not change the result.
fn expand_names(expand: &Json, links: &HashSet<&str>) -> FrappeResult<Vec<Json>> {
    let mut seen = HashSet::new();
    let mut keep = |name: &str| links.contains(name) && seen.insert(name.to_owned());
    Ok(match expand {
        Json::String(s) => {
            let mut buf = [0; 4];
            s.chars()
                .filter_map(|c| {
                    let name: &str = c.encode_utf8(&mut buf);
                    keep(name).then(|| Json::from(name))
                })
                .collect()
        }
        Json::Array(a) => a
            .iter()
            .filter(|f| f.as_str().is_none_or(&mut keep))
            .cloned()
            .collect(),
        other => py::iterate(other).map_err(rest::py_err)?,
    })
}

/// `[f for f in expand if f in fields]`: `in` is a substring check for a string `fields` and membership for a list.
fn filter_expand(expand: Vec<Json>, fields: &Json) -> Vec<Json> {
    // JSON text with sorted keys: exactly equal if and only if the values are equal.
    let key = |v: &Json| {
        let mut v = v.clone();
        v.sort_all_objects();
        v.to_string()
    };
    let known: HashSet<String> = match fields {
        Json::Array(list) => list.iter().map(key).collect(),
        _ => HashSet::new(),
    };
    expand
        .into_iter()
        .filter(|f| match (fields, f) {
            (Json::String(hay), Json::String(needle)) => hay.contains(needle.as_str()),
            (Json::Array(_), item) => known.contains(&key(item)),
            _ => false,
        })
        .collect()
}

/// `frappe.get_list(**args)`: `qb_query.DatabaseQuery(doctype).execute(**kwargs)` with the permissions of the session
/// user, then `_save_user_settings` (the visible effect: the `_user_settings` cache is filled; the rest is swallowed).
pub async fn frappe_get_list(
    ctx: &mut Ctx,
    doctype: &str,
    mut kwargs: Map<String, Json>,
) -> FrappeResult<QueryOutput> {
    kwargs.shift_remove("doctype");
    let save = kwargs.get("save_user_settings").is_some_and(py::truthy);
    let args = ExecuteArgs::from_kwargs(kwargs)?;
    let mut log = Vec::new();
    let res = {
        let mut env = PermEnv::new(ctx, None);
        DatabaseQuery { doctype }
            .execute(&mut env, &args, &mut log)
            .await
    };
    ctx.debug_log.extend(log);
    let out = res?;
    if save
        && !doctype.is_empty()
        && let Err(e) = karat_meta::user_settings::get_user_settings(ctx, doctype, false).await
    {
        tracing::debug!(error = %e, "_save_user_settings error swallowed as upstream does");
    }
    Ok(out)
}

/// `@frappe.whitelist() def get_count(doctype, filters, debug, cache)`: fills `form_dict`, then
/// `reportview.get_count()`, which reads the whole `form_dict` (the key `cache` is passed on to
/// `DatabaseQuery.execute`).
fn get_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let no = Json::Bool(false);
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        ctx.form_dict
            .insert("doctype".into(), Json::String(doctype));
        let filters = get_safe_filters(arg(&args, "filters", &null))?;
        ctx.form_dict.insert("filters".into(), filters);
        ctx.form_dict
            .insert("debug".into(), arg(&args, "debug", &no).clone());
        reportview::get_count_from_form(ctx).await
    })
}

/// `@frappe.whitelist() def get(doctype, name, filters, parent)`.
fn get<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = arg(&args, "name", &null).clone();
        let filters = arg(&args, "filters", &null).clone();
        let target = if py::truthy(&name) {
            rest::DocTarget::Name(name)
        } else if py::truthy(&filters) || filters == json!({}) {
            rest::DocTarget::from_json(karat_core::json::parse_json(&filters)?)
        } else {
            rest::DocTarget::Single
        };
        let mut loaded = rest::get_doc(ctx, &doctype, target).await?;
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        let d = karat_doc::as_dict(&loaded.doc, &loaded.metas, karat_doc::AsDict::default())?;
        Ok(Some(Json::Object(d)))
    })
}

/// `frappe.throw(_("No permission for {0}").format(_(doctype)), frappe.PermissionError)`.
fn no_permission_for(ctx: &mut Ctx, doctype: &str) -> FrappeError {
    ctx.throw(
        ExcType::PermissionError,
        format!("No permission for {doctype}"),
    )
}

/// `@frappe.whitelist() def get_value(doctype, fieldname, filters, as_dict, debug, parent)`.
fn get_value<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let yes = Json::Bool(true);
        let no = Json::Bool(false);
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let parent = args.get("parent").and_then(Json::as_str).map(str::to_owned);
        let allowed = karat_perm::has_permission(
            ctx,
            HasPerm::new(&doctype, "read")
                .parent(parent.as_deref())
                .quiet(),
        )
        .await?;
        if !allowed {
            return Err(no_permission_for(ctx, &doctype));
        }
        let mut filters = get_safe_filters(arg(&args, "filters", &null))?;
        if let Json::String(s) = &filters {
            filters = json!({ "name": s });
        }
        let fieldname = arg(&args, "fieldname", &null).clone();
        let fields = value_fields(&fieldname)?;
        let filters = py::truthy(&filters).then_some(filters);
        let as_dict = arg(&args, "as_dict", &yes).clone();
        let debug = arg(&args, "debug", &no).clone();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;

        let value: Vec<Json> = if meta.issingle() {
            let field_list: Vec<Json> = match &fields {
                // pypika's `isin("text")` iterates over the characters.
                Json::String(s) if s != "*" => {
                    s.chars().map(|c| Json::String(c.to_string())).collect()
                }
                Json::Array(a) => a.clone(),
                _ => Vec::new(),
            };
            let which = match &fields {
                Json::String(s) if s == "*" => SingleFields::Star,
                Json::String(_) | Json::Array(_) => SingleFields::List(&field_list),
                other => {
                    // STUB S-HTTP-02: `get_values_from_single` with `fields` that is not str/list (dict, number, None).
                    return Err(FrappeError::not_implemented(format!(
                        "frappe.client.get_value Single with a fieldname of type {}",
                        py::type_name(other)
                    )));
                }
            };
            let mut log = Vec::new();
            let res = {
                let mut env = karat_meta::query_env::CtxEnv::new(ctx);
                dbutil::get_values_from_single(
                    &mut env,
                    which,
                    filters.as_ref(),
                    &doctype,
                    &SingleOpts {
                        as_dict: py::truthy(&as_dict),
                        debug: py::truthy(&debug),
                        ..SingleOpts::default()
                    },
                    &mut log,
                )
                .await
            };
            ctx.debug_log.extend(log);
            match res? {
                Values::None | Values::EmptyDict => Vec::new(),
                Values::Rows(out) => match out.to_json() {
                    Json::Array(a) => a,
                    other => vec![other],
                },
            }
        } else {
            if fields.is_object() {
                // `frappe.parse_json` turns a dict into `frappe._dict`; pydantic rejects that for `fields`.
                let spec = get_list_spec();
                if let Some(p) = spec.param("fields") {
                    return Err(spec.type_error(p, FRAPPE_DICT));
                }
            }
            let mut kwargs = Map::new();
            kwargs.insert("filters".into(), filters.clone().unwrap_or(Json::Null));
            kwargs.insert("fields".into(), fields.clone());
            kwargs.insert("debug".into(), debug.clone());
            kwargs.insert("limit_page_length".into(), Json::from(1));
            kwargs.insert(
                "parent".into(),
                parent.clone().map_or(Json::Null, Json::String),
            );
            kwargs.insert("as_dict".into(), as_dict.clone());
            let out = karat_http::call_method(
                ctx,
                "frappe.client.get_list",
                vec![Json::String(doctype.clone())],
                kwargs,
            )
            .await?;
            match out {
                Some(Json::Array(a)) => a,
                _ => Vec::new(),
            }
        };

        if py::truthy(&as_dict) {
            return Ok(Some(value.into_iter().next().unwrap_or_else(|| json!({}))));
        }
        let Some(first) = value.into_iter().next() else {
            return Ok(None);
        };
        let many = match &fields {
            Json::String(s) => s.chars().count() > 1,
            Json::Array(a) => a.len() > 1,
            Json::Null => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "object of type 'NoneType' has no len()",
                ));
            }
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("object of type '{}' has no len()", py::type_name(other)),
                ));
            }
        };
        if many {
            return Ok(Some(first));
        }
        match first {
            Json::Array(row) => Ok(row.into_iter().next()),
            other => Err(FrappeError::new(
                ExcType::KeyError,
                format!("'{}'", py::type_name(&other)),
            )),
        }
    })
}

/// `@frappe.whitelist() def get_single_value(doctype, field)`.
fn get_single_value<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let field = args.str("field").unwrap_or_default().to_owned();
        if !karat_perm::has_permission(ctx, HasPerm::new(&doctype, "read").quiet()).await? {
            return Err(no_permission_for(ctx, &doctype));
        }
        let mut log = Vec::new();
        let res = {
            let mut env = karat_meta::query_env::CtxEnv::new(ctx);
            dbutil::get_single_value(&mut env, &doctype, &field, true, &mut log).await
        };
        ctx.debug_log.extend(log);
        Ok(Some(res?.to_json()))
    })
}

/// `@frappe.whitelist() def has_permission(doctype, docname, perm_type="read")`.
fn has_permission<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let raw = args.get("docname");
        let docname = name_text(raw);
        let ptype = args.str("perm_type").unwrap_or("read").to_lowercase();
        let mut req = HasPerm::new(&doctype, &ptype).quiet();
        // `permissions.py:has_permission` `if doc:`: int 0 (and "", see `Target::truthy`) means no document
        // (review M2 finding PERM-1); the text "0" is truthy.
        if !is_int_zero(raw) {
            req = req.name(&docname);
        }
        let ok = karat_perm::has_permission(ctx, req).await?;
        Ok(Some(json!({ "has_permission": ok })))
    })
}

/// `docname` in JSON with the value int 0 (falsy in Python; pydantic `str | int`).
fn is_int_zero(v: Option<&Json>) -> bool {
    matches!(v, Some(Json::Number(n)) if n.as_i64() == Some(0) || n.as_u64() == Some(0))
}

/// Document name `str | int` as text (pydantic already validated `str | int`).
fn name_text(v: Option<&Json>) -> String {
    match v {
        Some(Json::String(s)) => s.clone(),
        Some(Json::Null) | None => "None".into(),
        Some(other) => other.to_string(),
    }
}

/// `@frappe.whitelist() def get_doc_permissions(doctype, docname)`: missing document or no `read` ->
/// `{"permissions": {}}` (the `not found` message of `frappe.throw` stays in `message_log`).
fn get_doc_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        // `frappe.get_lazy_doc(doctype, docname)`: without children (virtual children are not loaded).
        let doc = match rest::get_lazy_doc(ctx, &doctype, &docname).await {
            Ok(d) => d,
            Err(mut e) if e.exc.is_a(ExcType::DoesNotExistError) => {
                ctx.absorb_pending_message(&mut e);
                return Ok(Some(json!({ "permissions": {} })));
            }
            Err(e) => return Err(e),
        };
        let perms = karat_perm::get_doc_permissions(ctx, &doc, None, None).await?;
        if !perms.has("read") {
            return Ok(Some(json!({ "permissions": {} })));
        }
        Ok(Some(json!({ "permissions": perms.to_json() })))
    })
}

/// `@frappe.whitelist() def get_password(doctype: str, name: str | int, fieldname: str)` (`frappe/client.py` 356-364;
/// FR-AUTH-6 decryption, M5 S8): `frappe.only_for("System Manager")` (403 without `_server_messages`), `get_lazy_doc`
/// (404 if missing; an int name is compared like the fast path of `load_from_db`), then `Document.get_password(
/// fieldname)` with `raise_exception=True` (`karat_doc::password::get_password`).
fn get_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let fieldname = args.str("fieldname").unwrap_or_default().to_owned();
        let doc = rest::get_lazy_doc(ctx, &doctype, &name).await?;
        let pwd = karat_doc::password::get_password(ctx, &doc, &fieldname, true).await?;
        Ok(pwd.map(Json::String))
    })
}

/// `@frappe.whitelist(allow_guest=True) def get_time_zone()`.
fn get_time_zone<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = ctx.user.clone();
        let defaults = crate::boot::defaults::get_defaults(ctx, &user).await?;
        let tz = defaults.get("time_zone").cloned().unwrap_or(Json::Null);
        Ok(Some(json!({ "time_zone": tz })))
    })
}

/// `Cache-Control` `@http_cache(max_age=10 * 60)`.
const AMENDED_CACHE_CONTROL: &str = "private,max-age=600";

/// `@frappe.whitelist() @http_cache(max_age=600) def is_document_amended(doctype, docname)`.
fn is_document_amended<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        let mut out = Some(Json::Bool(false));
        // `frappe.permissions.has_permission(doctype)`: print_logs default True.
        if karat_perm::has_permission(ctx, HasPerm::new(&doctype, "read")).await? {
            let filters = json!({ "amended_from": docname });
            let mut log = Vec::new();
            let res = {
                let mut env = karat_meta::query_env::CtxEnv::new(ctx);
                dbutil::exists(
                    &mut env,
                    &Json::String(doctype.clone()),
                    Some(&filters),
                    false,
                    &mut log,
                )
                .await
            };
            ctx.debug_log.extend(log);
            match res {
                Ok(v) => out = v.map(|v| v.to_json()),
                // `except frappe.db.InternalError: pass`.
                Err(e) => {
                    let e: FrappeError = e.into();
                    if !e.exc.is_a(ExcType::InternalError) {
                        return Err(e);
                    }
                }
            }
        }
        // `http_cache`: only GET, and the path contains `frappe.client.is_document_amended`.
        if ctx.request.method == "GET"
            && ctx
                .request
                .path
                .contains("frappe.client.is_document_amended")
        {
            ctx.response_headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(AMENDED_CACHE_CONTROL),
            );
        }
        Ok(out)
    })
}

/// `MethodSpec` of `frappe.client.get_list` (also used for the error text of internal callers).
pub fn get_list_spec() -> MethodSpec {
    MethodSpec::new("frappe.client.get_list", get_list).params(&GET_LIST_PARAMS)
}

pub fn register(reg: &mut Registry) {
    reg.method(get_list_spec());
    reg.method(
        MethodSpec::new("frappe.client.get_count", get_count).params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default("filters", FILTERS),
            Param::with_default("debug", INT_BOOL),
            Param::with_default("cache", INT_BOOL),
        ]),
    );
    reg.method(MethodSpec::new("frappe.client.get", get).params(&[
        Param::required("doctype", ParamType::Str),
        Param::with_default(
            "name",
            ParamType::Union(&[Atom::Str, Atom::Int, Atom::None]),
        ),
        Param::with_default("filters", FILTERS),
        Param::with_default("parent", STR_NONE),
    ]));
    reg.method(
        MethodSpec::new("frappe.client.get_value", get_value).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required(
                "fieldname",
                ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::DictStrAny]),
            ),
            Param::with_default("filters", FILTERS),
            Param::with_default("as_dict", INT_BOOL),
            Param::with_default("debug", INT_BOOL),
            Param::with_default("parent", STR_NONE),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.get_single_value", get_single_value).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("field", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.has_permission", has_permission).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("docname", STR_INT),
            Param::with_default("perm_type", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.get_doc_permissions", get_doc_permissions).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("docname", STR_INT),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.get_password", get_password).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", STR_INT),
            Param::required("fieldname", ParamType::Str),
        ]),
    );
    reg.method(MethodSpec::new("frappe.client.get_time_zone", get_time_zone).allow_guest());
    reg.method(
        MethodSpec::new("frappe.client.is_document_amended", is_document_amended).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("docname", STR_INT),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_safe_filters_numbers_stay_strings() {
        let get_safe_filters = |v: &Json| super::get_safe_filters(v).unwrap();
        assert_eq!(get_safe_filters(&json!("3E002")), json!("3E002"));
        assert_eq!(get_safe_filters(&json!("12")), json!("12"));
        assert_eq!(get_safe_filters(&json!("x")), json!("x"));
        assert_eq!(get_safe_filters(&json!("\"x\"")), json!("x"));
        assert_eq!(get_safe_filters(&json!("{\"a\":1}")), json!({"a": 1}));
        assert_eq!(get_safe_filters(&json!("true")), json!(true));
        assert_eq!(get_safe_filters(&json!("null")), json!(null));
        assert_eq!(get_safe_filters(&json!([1])), json!([1]));
    }

    /// The fallback value is only for text that is not JSON, not for JSON above the limit (DEV-82).
    #[test]
    fn argument_over_limit_is_an_error() {
        assert_eq!(value_fields(&json!("title")).unwrap(), json!(["title"]));
        assert_eq!(value_fields(&json!("[\"a\"]")).unwrap(), json!(["a"]));
        assert_eq!(value_fields(&json!(["a"])).unwrap(), json!(["a"]));
        let over = json!(format!(
            "[0{}]",
            ",0".repeat(karat_core::limits::JSON_VALUES)
        ));
        for parse in [value_fields, super::get_safe_filters] {
            let e = parse(&over).unwrap_err();
            assert_eq!(e.exc, ExcType::OrjsonJSONDecodeError);
        }
    }

    #[test]
    fn filter_expand_substring_and_list() {
        assert_eq!(
            filter_expand(vec![json!("user"), json!("x")], &json!(["name", "user"])),
            vec![json!("user")]
        );
        // `in` as a substring check on a string `fields`.
        let chars = py::iterate(&json!("[\"u\"]")).unwrap();
        assert_eq!(filter_expand(chars, &json!("[\"name\",\"user\"]")).len(), 5);
        assert!(first_is_star(&json!(["*", "name"])));
        assert!(!first_is_star(&json!([{"COUNT": "*"}])));
        assert!(first_is_star(&json!("*")));
    }

    #[test]
    fn get_list_union_type_text() {
        let spec = get_list_spec();
        let e = spec
            .bind(
                &serde_json::from_value(json!({"doctype": "X", "limit_page_length": 1.5}))
                    .unwrap_or_default(),
            )
            .err()
            .map(|e| e.message);
        assert_eq!(
            e.as_deref(),
            Some(
                "Argument 'limit_page_length' in 'frappe.client.get_list' should be of type 'int | str' but got \
                 'float' instead."
            )
        );
        let fields = spec
            .param("fields")
            .map(|p| spec.type_error(p, FRAPPE_DICT).message);
        assert_eq!(
            fields.as_deref(),
            Some(
                "Argument 'fields' in 'frappe.client.get_list' should be of type 'str | list[str | dict[str, \
                 typing.Any]] | None' but got 'frappe.types.frappedict._dict' instead."
            )
        );
    }

    /// Membership is computed once for all `fields`: text, and function dicts in any key order.
    #[test]
    fn long_filter_expand() {
        let fields = json!([{"SUM": "a", "as": "b"}, "owner", "name"]);
        assert_eq!(
            filter_expand(
                vec![
                    json!("name"),
                    json!({"as": "b", "SUM": "a"}),
                    json!({"SUM": "a"}),
                    json!(1),
                    json!("x"),
                ],
                &fields
            ),
            vec![json!("name"), json!({"as": "b", "SUM": "a"})]
        );
        let names: Vec<String> = (0..20_000).map(|i| format!("field_{i}")).collect();
        let expand = vec![json!("tidak_ada"); 200_000];
        let start = std::time::Instant::now();
        assert!(filter_expand(expand, &json!(names)).is_empty());
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }

    /// Only link field names are looked up, each once; elements that are not text are still passed on.
    #[test]
    fn link_names_expanded_once() {
        let links = HashSet::from(["user", "u"]);
        assert_eq!(
            expand_names(&json!(["user", "x", "user", 1, {"a": 1}, "u"]), &links).unwrap(),
            vec![json!("user"), json!(1), json!({"a": 1}), json!("u")]
        );
        // A string per character.
        assert_eq!(
            expand_names(&json!("user_u"), &links).unwrap(),
            vec![json!("u")]
        );
        assert!(expand_names(&json!("x"), &links).unwrap().is_empty());
        let e = expand_names(&json!(1), &links).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
    }
}
