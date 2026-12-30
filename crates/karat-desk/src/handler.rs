//! `run_doc_method` (FR-API-1, FR-API-2 document method path; M3 S13): runs a whitelisted `Document` method
//! on a document in memory, then sends that document in `docs` and its result in `message` (v1) or
//! `data` (v2). The response is built from the document in memory (M3-D10).
//!
//! - v1 `frappe/handler.py:run_doc_method(method, docs, dt, dn, arg, args)`: called through
//!   `/api/method/run_doc_method` or `/api/method/frappe.handler.run_doc_method`. This function is not whitelisted,
//!   but `handler.py:execute_cmd` skips `is_whitelisted`/`is_valid_http_method` if `method ==
//!   run_doc_method` ([`MethodSpec::unchecked`]); the v2 path `/api/v2/method/frappe.handler.run_doc_method`
//!   rejects it (403).
//! - v2 `frappe/api/v2.py:run_doc_method(method, document, kwargs)`: route `GET|POST /method/run_doc_method`
//!   (`frappe.call(run_doc_method, **frappe.form_dict)`, without pydantic type validation).
//!
//! Methods that are run: `submit`, `cancel`, `discard`, `add_comment`, and the whitelisted methods of ported
//! controllers ([`ops::run_method_on`], signatures [`ops::doc_method_params`]); arguments are passed on as upstream
//! since G3-fix-u (K-M5-45 a): v1 [`v1_kwargs`] (`inspect.signature` + `args`/`arg`), v2 [`v2_newargs`]
//! (`get_newargs`). The rest (`rename`, controller methods that are not ported yet) is D-4 S-HTTP-21. A client dict key
//! that shadows a `Document` method is answered according to the recorded call order ([`karat_doc::shadow::RunDoc`]).
//! v1 `as_csv` (`build_csv_response`) is ported through [`crate::export::to_csv`] (S9 M4).

use crate::client_write::{check_controller, first_arg_error, get_doc2};
use crate::form::load::{push_doc, restore_masked};
use crate::rest::{DocTarget, document_methods, get_doc, getattr_whitelisted};
use karat_core::json::parse_json;
use karat_core::pystr::{cint, truthy};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{dbutil, py};
use karat_doc::ops::{self, RunResult};
use karat_doc::shadow::{self, RunDoc};
use karat_doc::{AsDict, DocState, lifecycle, pyval};
use karat_http::{
    ApiArgs, Args, Endpoint, MethodResult, MethodSet, MethodSpec, Param, ParamType, Registry,
};
use karat_perm::check::HasPerm;
use serde_json::{Map, Value as Json};

/// The v1 path of this function (`frappe.handler.run_doc_method`); the `globals()` of `handler.py` also hold
/// `run_doc_method`.
const V1_PATH: &str = "frappe.handler.run_doc_method";

/// v1 signature `run_doc_method(method, docs=None, dt=None, dn=None, arg=None, args=None)` (without annotations).
const V1_PARAMS: [Param; 6] = [
    Param::required("method", ParamType::Any),
    Param::optional("docs", ParamType::Any),
    Param::optional("dt", ParamType::Any),
    Param::optional("dn", ParamType::Any),
    Param::optional("arg", ParamType::Any),
    Param::optional("args", ParamType::Any),
];

/// v2 signature `run_doc_method(method: str, document: dict | str, kwargs=None)`; called through `frappe.call`
/// (not the `@whitelist` wrapper), so the annotations are not validated.
const V2_PARAMS: [Param; 3] = [
    Param::required("method", ParamType::Any),
    Param::required("document", ParamType::Any),
    Param::optional("kwargs", ParamType::Any),
];

fn arg(args: &Args, name: &str) -> Json {
    args.get(name).cloned().unwrap_or(Json::Null)
}

/// `frappe.get_doc(x)` with one positional argument (`simple_singledispatch` on the type of `x`): dict ->
/// `get_doc_from_dict`, str -> `get_doc_str(x)` (name None: a Single is loaded, an ordinary DocType
/// `"<dt> None not found"`), otherwise `ValueError`. A client dict sets the [`RunDoc`] path from construction on.
async fn get_doc1(ctx: &mut Ctx, x: Json) -> FrappeResult<DocState> {
    match x {
        Json::Object(map) => {
            if let Some(Json::String(doctype)) = map.get("doctype")
                && !doctype.is_empty()
            {
                check_controller(ctx, doctype).await?;
            }
            DocState::from_client_dict(ctx, map, Some(shadow::Path::RunDoc(RunDoc::Prepare))).await
        }
        Json::String(doctype) => {
            let loaded = get_doc(ctx, &doctype, DocTarget::Single).await?;
            Ok(DocState::from_loaded(loaded.doc, loaded.metas))
        }
        _ => Err(first_arg_error()),
    }
}

/// `doc.run_method(method, ...)` is about to be called on a client dict document: set the path of that method, then D-4
/// for keys that may shadow a method outside the recording ([`shadow::unrecorded_key`]), then `run_method` itself.
fn enter_run_method(ctx: &Ctx, st: &mut DocState, method: &str) -> FrappeResult<()> {
    shadow::enter_run_doc(st, method);
    let unknown = shadow::unrecorded_key(st, &ctx.user, |key| {
        document_methods::WHITELISTED.contains(&key)
            || document_methods::NOT_WHITELISTED
                .iter()
                .any(|(n, _)| *n == key)
    })?;
    if let Some(key) = unknown {
        // STUB S-HTTP-21: a client dict key of `run_doc_method` that shadows a `Document` method, a controller method,
        // or an event outside the recorded order (controller methods, DocTypes with their own controller, the permlevel
        // path of users other than Administrator).
        return Err(FrappeError::not_implemented(format!(
            "run_doc_method {}.{method}: document key {key:?} hides the method",
            st.doc.doctype
        )));
    }
    shadow::reach(st, "run_method")
}

/// `stored = not doc.is_new() or doc.meta.issingle or frappe.db.exists(doc.doctype, doc.name)`.
async fn is_stored(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    shadow::reach(st, "get")?;
    if !st.is_new() || st.meta().issingle() {
        return Ok(true);
    }
    let name = st.doc.get("name").map(Value::to_json);
    let dn = name.as_ref().filter(|n| !n.is_null());
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::exists(
            &mut env,
            &Json::String(st.doc.doctype.clone()),
            dn,
            false,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(res
        .map_err(FrappeError::from)?
        .is_some_and(|v| truthy(&v.to_json())))
}

/// `frappe.has_permission(doc.doctype, ptype, doc.name, throw=True)` for a stored document, otherwise
/// `doc.check_permission(ptype)`.
async fn check_doc_permission(
    ctx: &mut Ctx,
    st: &mut DocState,
    stored: bool,
    ptype: &str,
) -> FrappeResult<()> {
    if !stored {
        shadow::call(st, "check_permission")?;
        shadow::call(st, "has_permission")?;
        return lifecycle::check_permission(ctx, st, ptype).await;
    }
    let doctype = st.doc.doctype.clone();
    let name = st
        .doc
        .get("name")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr);
    let req = HasPerm::new(&doctype, ptype);
    let req = match &name {
        Some(n) => req.name(n),
        None => req,
    };
    karat_perm::has_permission_or_throw(ctx, req).await?;
    Ok(())
}

/// `doc._original_modified = doc.modified; doc.check_if_latest()`.
async fn check_if_latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.original_modified = st.doc.get("modified").cloned().unwrap_or(Value::Null);
    ops::check_if_latest(ctx, st).await
}

/// `getattr(doc, method)` (the attribute name must be text), `is_whitelisted(fn)`, then `is_valid_http_method(fn)`
/// (whitelisted `Document` methods use the default HTTP methods).
fn whitelisted_method(ctx: &mut Ctx, st: &DocState, method: &Json) -> FrappeResult<String> {
    let Json::String(method) = method else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "attribute name must be string, not '{}'",
                py::type_name(method)
            ),
        ));
    };
    getattr_whitelisted(ctx, &st.doc, st.meta(), method)?;
    if !MethodSet::DEFAULT.allows(&ctx.request.method) {
        return Err(ctx.permission_error());
    }
    Ok(method.clone())
}

/// `isinstance(dn, str | int)` (bool counts as int).
fn dn_is_str_or_int(dn: &Json) -> bool {
    match dn {
        Json::String(_) | Json::Bool(_) => true,
        Json::Number(n) => n.is_i64() || n.is_u64(),
        _ => false,
    }
}

/// `get_newargs(fn, kwargs)` (`frappe/__init__.py` 1182-1204) for a whitelisted `Document`/controller method (without
/// `**kwargs`; the `inspect.signature` of the whitelist wrapper follows `__wrapped__`, so the parameters are `self` +
/// `params`), then `doc.run_method(method, **new_kwargs)`: dict -> keys outside the parameters are dropped, the
/// client's key order is kept (`flags`/`ignore_permissions` are dropped too, they are not parameters of the method that
/// runs), `self` conflicts with the positional parameter of `run_method`; other values fail at `kwargs.items()`.
fn v2_newargs(kwargs: &Json, params: &[&str]) -> FrappeResult<Map<String, Json>> {
    match kwargs {
        Json::Object(map) if map.contains_key("self") => Err(FrappeError::new(
            ExcType::TypeError,
            "Document.run_method() got multiple values for argument 'self'",
        )),
        Json::Object(map) => Ok(map
            .iter()
            .filter(|(k, _)| params.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()),
        other => Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{}' object has no attribute 'items'", py::type_name(other)),
        )),
    }
}

/// `doc.apply_fieldlevel_read_permissions()`, `frappe.response.docs.append(doc)` (serialised with
/// `as_dict(no_nulls=True)`), then the method result in JSON form (the same document for `submit`/`cancel`).
///
/// The serialisation of `frappe.response.docs` happens in `utils/response.py:build_response`, and `handle_exception`
/// serialises the same `docs` again: a client key that shadows `__json__`, `as_dict`, or `get_valid_dict` escapes to
/// gunicorn (HTML 500 without a commit), like [`shadow::json_handler`].
async fn finish(ctx: &mut Ctx, st: &mut DocState, result: RunResult) -> FrappeResult<Option<Json>> {
    shadow::reach(st, "apply_fieldlevel_read_permissions")?;
    let masked = karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut st.doc).await?;
    let uncaught = |e: FrappeError| FrappeError::uncaught(e.exc, e.message);
    if let Some(v) = st.doc.fields.get("__json__") {
        return Err(uncaught(ops::not_callable(Some(&v.to_json()))));
    }
    // `as_dict`, then `get_valid_dict`: the second one is already reached at `db_insert`/`db_update` on the save path.
    for name in ["as_dict", "get_valid_dict"] {
        shadow::reach(st, name).map_err(uncaught)?;
    }
    let mut d = karat_doc::as_dict(&st.doc, &st.metas, AsDict { no_nulls: true })?;
    restore_masked(&mut d, &st.doc, &masked);
    let d = Json::Object(d);
    push_doc(ctx, d.clone());
    Ok(match result {
        RunResult::None => None,
        RunResult::Value(v) => Some(v),
        RunResult::SelfDoc => Some(d),
    })
}

/// Arguments of the v1 `doc.run_method(method, ...)` (`handler.py:run_doc_method` 300-301, 325-344): `args = arg` if
/// `args` is falsy and `arg` is truthy; `frappe.parse_json(args)` (`orjson.loads` of text; `ValueError` is swallowed,
/// the text stays); then by `list(signature(method_obj).parameters)` (`params`, without `self`): empty ->
/// `run_method(method)` (the arguments are dropped); a parameter `args`, or `args` that is not a dict (including None
/// if it is not sent) -> `run_method(method, args)`, one positional argument = the first parameter (mapped to its key;
/// `transform_parameter_types` and CPython's binding treat both the same); otherwise `run_method(method, **args)`.
fn v1_kwargs(params: &[&str], raw: &Args) -> FrappeResult<Map<String, Json>> {
    let Some(first) = params.first() else {
        return Ok(Map::new());
    };
    let mut value = arg(raw, "args");
    if !truthy(&value) {
        let a = arg(raw, "arg");
        if truthy(&a) {
            value = a;
        }
    }
    if let Json::String(s) = &value
        && let Some(parsed) = karat_core::json::loads_if_json(s)?
    {
        value = parsed;
    }
    Ok(match value {
        Json::Object(map) if !params.contains(&"args") => map,
        other => {
            let mut m = Map::new();
            m.insert((*first).to_owned(), other);
            m
        }
    })
}

/// `handler.py:run_doc_method`: the document and `read` permission, `getattr`/`is_whitelisted`/`is_valid_http_method`,
/// then `doc.run_method` with the arguments of [`v1_kwargs`].
fn run_doc_method_v1<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let dt = arg(&args, "dt");
        let mut st = if truthy(&dt) {
            let mut dn = arg(&args, "dn");
            if !truthy(&dn) {
                dn = dt.clone();
            }
            if !dn_is_str_or_int(&dn) {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    "'dn' must be a string or an integer",
                ));
            }
            // `frappe.get_doc(dt, dn, check_permission=True)`: `doc.check_permission("read")`.
            let st = get_doc2(ctx, &dt, &dn).await?;
            lifecycle::check_permission(ctx, &st, "read").await?;
            st
        } else {
            let docs = parse_json(&arg(&args, "docs"))?;
            let mut st = get_doc1(ctx, docs).await?;
            let stored = is_stored(ctx, &st).await?;
            check_doc_permission(ctx, &mut st, stored, "read").await?;
            check_if_latest(ctx, &mut st).await?;
            // K32 L1b-1 (S15 R1): the depth of `doc.run_method` -> `Document.hook` -> `submit` (oracle 483/483).
            st.email_frames = karat_doc::validators::EmailFrames::RunDocMethod;
            st
        };
        let method = whitelisted_method(ctx, &st, &arg(&args, "method"))?;
        // A method that Karat does not run yet (unknown signature) stays D-4 in `run_method_on`.
        let kwargs = ops::doc_method_params(&st, &method)
            .map(|params| v1_kwargs(params, &args))
            .transpose()?
            .unwrap_or_default();
        enter_run_method(ctx, &mut st, &method)?;
        let result = ops::run_method_on(ctx, &mut st, &method, kwargs).await?;
        let Some(response) = finish(ctx, &mut st, result).await? else {
            return Ok(None);
        };
        if cint(ctx.form_dict.get("as_csv").unwrap_or(&Json::Null)) != 0 {
            // `build_csv_response(response, _(doc.doctype).replace(" ", ""))` (`utils/csvutils.py`, S9 M4).
            let filename = crate::search::translate::Translator::load(ctx, "run_doc_method as_csv")
                .await?
                .tr(&st.doc.doctype)
                .replace(' ', "");
            let result = crate::export::to_csv(&response)?;
            karat_http::response::set_response_type(
                ctx,
                karat_http::response::ResponseType::Csv(karat_http::response::TextFile {
                    doctype: filename,
                    result,
                }),
            );
            return Ok(None);
        }
        Ok(Some(response))
    })
}

/// Binding spec of the v2 `frappe.call(run_doc_method, **frappe.form_dict)` (`get_newargs`, then the required
/// arguments).
fn v2_spec() -> MethodSpec {
    MethodSpec::new("frappe.api.v2.run_doc_method", run_doc_method_v2_bound).params(&V2_PARAMS)
}

/// Route `/api/v2/method/run_doc_method`.
fn run_doc_method_v2<'a>(ctx: &'a mut Ctx, _args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let args = v2_spec().bind(&ctx.form_dict)?;
        run_doc_method_v2_bound(ctx, args).await
    })
}

/// `api/v2.py:run_doc_method` after the arguments are bound.
fn run_doc_method_v2_bound<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let document = match arg(&args, "document") {
            s @ Json::String(_) => parse_json(&s)?,
            other => other,
        };
        let kwargs = match arg(&args, "kwargs") {
            Json::Null => Json::Object(Map::new()),
            other => other,
        };
        let mut st = get_doc1(ctx, document).await?;
        // `PERMISSION_MAP`: POST `write`, GET/QUERY `read`; a document that is not stored yet needs `create`.
        let mut ptype = if ctx.request.method == "POST" {
            "write"
        } else {
            "read"
        };
        let stored = is_stored(ctx, &st).await?;
        if ptype == "write" && !stored {
            ptype = "create";
        }
        check_doc_permission(ctx, &mut st, stored, ptype).await?;
        check_if_latest(ctx, &mut st).await?;
        // K32 L1b-1 (S15 R1): `api/v2.py:run_doc_method` (oracle 484/484).
        st.email_frames = karat_doc::validators::EmailFrames::RunDocMethodV2;
        let method = whitelisted_method(ctx, &st, &arg(&args, "method"))?;
        let params = ops::doc_method_params(&st, &method).unwrap_or_default();
        let new_kwargs = v2_newargs(&kwargs, params)?;
        enter_run_method(ctx, &mut st, &method)?;
        let result = ops::run_method_on(ctx, &mut st, &method, new_kwargs).await?;
        finish(ctx, &mut st, result).await
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(V1_PATH, run_doc_method_v1)
            .unchecked()
            .params(&V1_PARAMS),
    );
    reg.alias("run_doc_method", V1_PATH);
    reg.api_endpoint(Endpoint::V2RunDocMethod, run_doc_method_v2);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dn_only_str_or_int() {
        assert!(dn_is_str_or_int(&json!("x")));
        assert!(dn_is_str_or_int(&json!(5)));
        assert!(dn_is_str_or_int(&json!(true)));
        assert!(!dn_is_str_or_int(&json!(5.5)));
        assert!(!dn_is_str_or_int(&json!({"a": 1})));
        assert!(!dn_is_str_or_int(&json!([1])));
    }

    /// Observed in the oracle on 9 Dec 2026 (POST `/api/v2/method/run_doc_method`, `cancel` on a new document).
    #[test]
    fn get_newargs_v2() {
        let msg = |v: Json| v2_newargs(&v, &[]).map_err(|e| (e.exc, e.message));
        assert_eq!(msg(json!({})), Ok(Map::new()));
        assert_eq!(
            msg(json!({"flags": 1, "ignore_permissions": 1, "x": 2})),
            Ok(Map::new())
        );
        // G3-fix-u (K-M5-45 a): the method's parameters are kept in the client's key order, the rest is dropped.
        let params = ["cur_role", "new_role"];
        let kept = v2_newargs(
            &json!({"new_role": "B", "x": 1, "cur_role": "A", "flags": {}}),
            &params,
        )
        .ok()
        .map(|m| m.into_iter().collect::<Vec<_>>());
        assert_eq!(
            kept,
            Some(vec![
                ("new_role".to_owned(), json!("B")),
                ("cur_role".to_owned(), json!("A"))
            ])
        );
        assert_eq!(
            msg(json!({"self": 1})),
            Err((
                ExcType::TypeError,
                "Document.run_method() got multiple values for argument 'self'".into()
            ))
        );
        for (v, t) in [
            (json!(["self"]), "list"),
            (json!(5), "int"),
            (json!(1.5), "float"),
            (json!(true), "bool"),
            (json!("abc"), "str"),
        ] {
            assert_eq!(
                msg(v),
                Err((
                    ExcType::AttributeError,
                    format!("'{t}' object has no attribute 'items'")
                ))
            );
        }
    }

    /// `handler.py:run_doc_method` 300-344 (G3-fix-u, K-M5-45 a): `args or arg`, a `parse_json` that swallows
    /// `ValueError`, then the three signature branches.
    #[test]
    fn v1_arguments_follow_signature() {
        let raw = |v: Json| Args(v.as_object().cloned().unwrap_or_default());
        let params: &[&str] = &["cur_role", "new_role"];
        let kw = |p: &[&str], v: Json| {
            v1_kwargs(p, &raw(v))
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>()
        };
        // No parameters: the arguments are dropped.
        assert_eq!(kw(&[], json!({"args": "{\"a\": 1}"})), vec![]);
        // JSON dict -> **args (the client's key order).
        assert_eq!(
            kw(params, json!({"args": "{\"new_role\": \"B\", \"zz\": 1}"})),
            vec![
                ("new_role".to_owned(), json!("B")),
                ("zz".to_owned(), json!(1))
            ]
        );
        // `args` falsy -> `arg`.
        assert_eq!(
            kw(params, json!({"args": "", "arg": "{\"cur_role\": \"A\"}"})),
            vec![("cur_role".to_owned(), json!("A"))]
        );
        // Not a dict (text that is not JSON, list, None) -> one positional argument.
        assert_eq!(
            kw(params, json!({"args": "System Manager"})),
            vec![("cur_role".to_owned(), json!("System Manager"))]
        );
        assert_eq!(
            kw(params, json!({"args": "[1, 2]"})),
            vec![("cur_role".to_owned(), json!([1, 2]))]
        );
        assert_eq!(
            kw(params, json!({})),
            vec![("cur_role".to_owned(), Json::Null)]
        );
        // JSON above the limit (DEV-82) is not "text that is not JSON".
        let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
        let e = v1_kwargs(params, &raw(json!({"args": over}))).unwrap_err();
        assert_eq!(e.exc, ExcType::OrjsonJSONDecodeError);
        // A parameter named `args`: even a dict is positional.
        assert_eq!(
            kw(&["args"], json!({"args": "{\"a\": 1}"})),
            vec![("args".to_owned(), json!({"a": 1}))]
        );
    }

    #[test]
    fn v2_spec_binds_required_arguments() {
        let form = |v: Json| v.as_object().cloned().unwrap_or_default();
        let err = v2_spec().bind(&form(json!({}))).err().map(|e| e.message);
        assert_eq!(
            err.as_deref(),
            Some(
                "run_doc_method() missing 2 required positional arguments: 'method' and 'document'"
            )
        );
        let ok = v2_spec().bind(&form(json!({"method": 5, "document": [1], "x": 1})));
        assert!(ok.is_ok());
    }
}
