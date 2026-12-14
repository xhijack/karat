//! Method baca `frappe/client.py` (FR-API-3/4, docs/m2/api.md 2.11-2.17): `get_list`, `get_count`, `get`,
//! `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions`, `get_time_zone`,
//! `is_document_amended`. Method tulis `frappe.client.*` tetap jalur S-HTTP-02 (M3).
//!
//! Validasi argumen mengikuti anotasi upstream (`@frappe.whitelist()` + `validate_argument_types`, pydantic smart
//! union mode lax) lewat [`ParamType::Union`]. Pemanggilan internal Python yang melewati wrapper validasi
//! (`get_value` -> `get_list`, `/api/resource` -> `get_list`) memakai [`karat_http::call_method`].

use crate::reportview;
use crate::rest;
use axum::http::{HeaderValue, header};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::dbutil::{self, SingleFields, SingleOpts, Values};
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryOutput, py};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::{HasPerm, PermEnv};
use serde_json::{Map, Value as Json, json};

/// `str | list | dict[str, typing.Any] | None`.
const FILTERS: ParamType = ParamType::Union(&[Atom::Str, Atom::List, Atom::DictStrAny, Atom::None]);
/// `str | list[str] | None`.
const STR_LIST: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::None]);
/// `bool | int` (anotasi `bool | int`, default bool).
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

/// Nama tipe `frappe.parse_json(dict)` di pesan pydantic.
const FRAPPE_DICT: &str = "frappe.types.frappedict._dict";

fn arg<'a>(args: &'a Args, name: &str, default: &'a Json) -> &'a Json {
    args.get(name).unwrap_or(default)
}

/// Error pydantic untuk argumen yang sudah melewati `frappe.parse_json` (dict menjadi `frappe._dict`): nama tipe
/// nilai di pesan `FrappeTypeError` adalah `frappe.types.frappedict._dict`, bukan `dict`.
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

/// `get_safe_filters(filters)` (`utils/__init__.py`): string JSON yang bukan angka -> nilai hasil parse; angka dan
/// teks bukan JSON tetap string; nilai bukan string apa adanya.
pub fn get_safe_filters(filters: &Json) -> Json {
    let Json::String(s) = filters else {
        return filters.clone();
    };
    match karat_core::json::orjson_loads(s) {
        Ok(Json::Number(_)) | Err(_) => filters.clone(),
        Ok(v) => v,
    }
}

/// `@frappe.whitelist() def get_list(...)`.
fn get_list<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(get_list_impl(ctx, &args).await?)) })
}

/// Isi `frappe.client.get_list` setelah validasi argumen.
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
    // B11 (K-G1-1): hasil query dipindah ke JSON, tidak disalin (profil S17: salinan key/nilai per sel ±18% CPU T3).
    let mut list = out.into_json();

    if !py::truthy(&expand) {
        return Ok(list);
    }
    // `if fields and not fields[0] == "*": expand = [f for f in expand if f in fields]`.
    let expand = if py::truthy(&fields) && !first_is_star(&fields) {
        filter_expand(&expand, &fields)
    } else {
        py::iterate(&expand).map_err(rest::py_err)?
    };
    rest::expand::attach_expanded_links(ctx, &doctype, &mut list, &expand).await?;
    Ok(list)
}

/// `fields[0] == "*"` (string: karakter pertama, list: elemen pertama).
fn first_is_star(fields: &Json) -> bool {
    match fields {
        Json::String(s) => s.starts_with('*'),
        Json::Array(a) => a.first().and_then(Json::as_str) == Some("*"),
        _ => false,
    }
}

/// `[f for f in expand if f in fields]`: iterasi `expand` (string per karakter), `in` substring untuk string
/// `fields` dan keanggotaan untuk list.
fn filter_expand(expand: &Json, fields: &Json) -> Vec<Json> {
    let items = match expand {
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        Json::Array(a) => a.clone(),
        _ => Vec::new(),
    };
    items
        .into_iter()
        .filter(|f| match (fields, f) {
            (Json::String(hay), Json::String(needle)) => hay.contains(needle.as_str()),
            (Json::Array(list), item) => list.contains(item),
            _ => false,
        })
        .collect()
}

/// `frappe.get_list(**args)`: `qb_query.DatabaseQuery(doctype).execute(**kwargs)` ber-permission sebagai session
/// user, lalu `_save_user_settings` (efek yang terlihat: cache `_user_settings` terisi; sisanya ditelan).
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
        tracing::debug!(error = %e, "_save_user_settings ditelan seperti upstream");
    }
    Ok(out)
}

/// `@frappe.whitelist() def get_count(doctype, filters, debug, cache)`: isi `form_dict` lalu
/// `reportview.get_count()` yang membaca seluruh `form_dict` (key `cache` ikut ke `DatabaseQuery.execute`).
fn get_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let no = Json::Bool(false);
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        ctx.form_dict
            .insert("doctype".into(), Json::String(doctype));
        let filters = get_safe_filters(arg(&args, "filters", &null));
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
        let mut filters = get_safe_filters(arg(&args, "filters", &null));
        if let Json::String(s) = &filters {
            filters = json!({ "name": s });
        }
        let fieldname = arg(&args, "fieldname", &null).clone();
        // `frappe.parse_json(fieldname)`; gagal (TypeError/ValueError) -> `[fieldname]`.
        let fields = match &fieldname {
            Json::String(s) => {
                karat_core::json::orjson_loads(s).unwrap_or_else(|_| json!([fieldname.clone()]))
            }
            other => other.clone(),
        };
        let filters = py::truthy(&filters).then_some(filters);
        let as_dict = arg(&args, "as_dict", &yes).clone();
        let debug = arg(&args, "debug", &no).clone();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;

        let value: Vec<Json> = if meta.issingle() {
            let field_list: Vec<Json> = match &fields {
                // pypika `isin("teks")` mengiterasi karakter.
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
                    // STUB S-HTTP-02: `get_values_from_single` dengan `fields` bukan str/list (dict, angka, None).
                    return Err(FrappeError::not_implemented(format!(
                        "frappe.client.get_value Single dengan fieldname bertipe {}",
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
                // `frappe.parse_json` mengubah dict menjadi `frappe._dict`; pydantic menolaknya untuk `fields`.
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
        // `permissions.py:has_permission` `if doc:`: int 0 (dan "", lihat `Target::truthy`) berarti tanpa dokumen
        // (temuan review M2 PERM-1); teks "0" truthy.
        if !is_int_zero(raw) {
            req = req.name(&docname);
        }
        let ok = karat_perm::has_permission(ctx, req).await?;
        Ok(Some(json!({ "has_permission": ok })))
    })
}

/// `docname` JSON bernilai int 0 (falsy Python; `str | int` pydantic).
fn is_int_zero(v: Option<&Json>) -> bool {
    matches!(v, Some(Json::Number(n)) if n.as_i64() == Some(0) || n.as_u64() == Some(0))
}

/// Nama dokumen `str | int` sebagai teks (`str | int` sudah divalidasi pydantic).
fn name_text(v: Option<&Json>) -> String {
    match v {
        Some(Json::String(s)) => s.clone(),
        Some(Json::Null) | None => "None".into(),
        Some(other) => other.to_string(),
    }
}

/// `@frappe.whitelist() def get_doc_permissions(doctype, docname)`: dokumen tidak ada atau tanpa `read` ->
/// `{"permissions": {}}` (pesan `not found` dari `frappe.throw` tetap di `message_log`).
fn get_doc_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        // `frappe.get_lazy_doc(doctype, docname)`: tanpa child (child virtual tidak dimuat).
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
/// FR-AUTH-6 dekripsi, M5 S8): `frappe.only_for("System Manager")` (403 tanpa `_server_messages`), `get_lazy_doc`
/// (404 bila tidak ada; nama int dibandingkan seperti jalur cepat `load_from_db`), lalu `Document.get_password(
/// fieldname)` dengan `raise_exception=True` (`karat_doc::password::get_password`).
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
        // `http_cache`: hanya GET dan path memuat `frappe.client.is_document_amended`.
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

/// `MethodSpec` `frappe.client.get_list` (dipakai juga untuk teks error pemanggil internal).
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
    fn get_safe_filters_angka_tetap_string() {
        assert_eq!(get_safe_filters(&json!("3E002")), json!("3E002"));
        assert_eq!(get_safe_filters(&json!("12")), json!("12"));
        assert_eq!(get_safe_filters(&json!("x")), json!("x"));
        assert_eq!(get_safe_filters(&json!("\"x\"")), json!("x"));
        assert_eq!(get_safe_filters(&json!("{\"a\":1}")), json!({"a": 1}));
        assert_eq!(get_safe_filters(&json!("true")), json!(true));
        assert_eq!(get_safe_filters(&json!("null")), json!(null));
        assert_eq!(get_safe_filters(&json!([1])), json!([1]));
    }

    #[test]
    fn filter_expand_substring_dan_list() {
        assert_eq!(
            filter_expand(&json!(["user", "x"]), &json!(["name", "user"])),
            vec![json!("user")]
        );
        // `expand` string diiterasi per karakter; `in` substring pada string `fields`.
        let chars = filter_expand(&json!("[\"u\"]"), &json!("[\"name\",\"user\"]"));
        assert_eq!(chars.len(), 5);
        assert!(first_is_star(&json!(["*", "name"])));
        assert!(!first_is_star(&json!([{"COUNT": "*"}])));
        assert!(first_is_star(&json!("*")));
    }

    #[test]
    fn teks_tipe_union_get_list() {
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
}
