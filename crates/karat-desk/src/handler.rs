//! `run_doc_method` (FR-API-1, FR-API-2 jalur method dokumen; M3 S13): menjalankan method `Document` yang
//! di-whitelist atas dokumen di memori, lalu mengirim dokumen itu di `docs` dan hasilnya di `message` (v1) atau
//! `data` (v2). Respons dibangun dari dokumen di memori (M3-D10).
//!
//! - v1 `frappe/handler.py:run_doc_method(method, docs, dt, dn, arg, args)`: dipanggil lewat
//!   `/api/method/run_doc_method` atau `/api/method/frappe.handler.run_doc_method`. Fungsi ini tidak di-whitelist,
//!   tetapi `handler.py:execute_cmd` melewati `is_whitelisted`/`is_valid_http_method` bila `method ==
//!   run_doc_method` ([`MethodSpec::unchecked`]); jalur v2 `/api/v2/method/frappe.handler.run_doc_method`
//!   menolaknya (403).
//! - v2 `frappe/api/v2.py:run_doc_method(method, document, kwargs)`: rute `GET|POST /method/run_doc_method`
//!   (`frappe.call(run_doc_method, **frappe.form_dict)`, tanpa validasi tipe pydantic).
//!
//! Method yang benar-benar dijalankan hanya `submit`, `cancel`, dan `discard` ([`ops::run_method_on`]); sisanya
//! (`rename`, `add_comment`, method controller, key dict klien yang menutupi method `Document`) D-4 S-HTTP-21.
//! `as_csv` v1 (`build_csv_response`) di-port lewat [`crate::export::to_csv`] (S9 M4); ketiga method yang dijalankan
//! mengembalikan `None`, jadi cabang itu baru terjangkau bila method lain di-port.

use crate::client_write::{doc_from_dict, first_arg_error, get_doc2};
use crate::form::load::{push_doc, restore_masked};
use crate::rest::{DocTarget, document_methods, get_doc, getattr_whitelisted};
use karat_core::json::parse_json;
use karat_core::pystr::{cint, truthy};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{dbutil, py};
use karat_doc::ops::{self, RunResult};
use karat_doc::{AsDict, DocState, lifecycle, pyval};
use karat_http::{
    ApiArgs, Args, Endpoint, MethodResult, MethodSet, MethodSpec, Param, ParamType, Registry,
};
use karat_perm::check::HasPerm;
use serde_json::{Map, Value as Json};

/// Path v1 fungsi ini (`frappe.handler.run_doc_method`); `globals()` `handler.py` juga memuat `run_doc_method`.
const V1_PATH: &str = "frappe.handler.run_doc_method";

/// Signature v1 `run_doc_method(method, docs=None, dt=None, dn=None, arg=None, args=None)` (tanpa anotasi).
const V1_PARAMS: [Param; 6] = [
    Param::required("method", ParamType::Any),
    Param::optional("docs", ParamType::Any),
    Param::optional("dt", ParamType::Any),
    Param::optional("dn", ParamType::Any),
    Param::optional("arg", ParamType::Any),
    Param::optional("args", ParamType::Any),
];

/// Signature v2 `run_doc_method(method: str, document: dict | str, kwargs=None)`; dipanggil lewat `frappe.call`
/// (bukan wrapper `@whitelist`), jadi anotasi tidak divalidasi.
const V2_PARAMS: [Param; 3] = [
    Param::required("method", ParamType::Any),
    Param::required("document", ParamType::Any),
    Param::optional("kwargs", ParamType::Any),
];

fn arg(args: &Args, name: &str) -> Json {
    args.get(name).cloned().unwrap_or(Json::Null)
}

/// `frappe.get_doc(x)` dengan satu argumen posisional (`simple_singledispatch` atas tipe `x`): dict ->
/// `get_doc_from_dict`, str -> `get_doc_str(x)` (nama None: Single dimuat, DocType biasa `"<dt> None not found"`),
/// selain itu `ValueError`.
async fn get_doc1(ctx: &mut Ctx, x: Json) -> FrappeResult<DocState> {
    match x {
        Json::Object(map) => doc_from_dict(ctx, map).await,
        Json::String(doctype) => {
            let loaded = get_doc(ctx, &doctype, DocTarget::Single).await?;
            Ok(DocState::from_loaded(loaded.doc, loaded.metas))
        }
        _ => Err(first_arg_error()),
    }
}

/// Key dict klien yang menutupi method `Document` di `__dict__`. `is_new` adalah method pertama yang dipanggil
/// kedua fungsi setelah `frappe.get_doc(dict)` (key konstruksi sudah ditolak [`DocState::from_dict`]), jadi
/// `TypeError: '<tipe>' object is not callable`. Key method lain bergantung pada urutan panggilan yang belum direkam
/// untuk jalur ini.
fn check_shadowed_methods(st: &DocState) -> FrappeResult<()> {
    if let Some(v) = st.doc.fields.get("is_new") {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not callable", pyval::py_type_name(v)),
        ));
    }
    let shadowed = st.doc.fields.keys().find(|k| {
        document_methods::WHITELISTED.contains(&k.as_str())
            || document_methods::NOT_WHITELISTED
                .iter()
                .any(|(n, _)| *n == k.as_str())
    });
    if let Some(key) = shadowed {
        // STUB S-HTTP-21: key dict klien `run_doc_method` yang menutupi method `Document` selain `is_new`
        // (urutan panggilan jalur ini belum direkam, lihat `karat_doc::shadow`).
        return Err(FrappeError::not_implemented(format!(
            "run_doc_method key dokumen {key:?} menutupi method Document"
        )));
    }
    Ok(())
}

/// `stored = not doc.is_new() or doc.meta.issingle or frappe.db.exists(doc.doctype, doc.name)`.
async fn is_stored(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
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

/// `frappe.has_permission(doc.doctype, ptype, doc.name, throw=True)` untuk dokumen yang tersimpan, selain itu
/// `doc.check_permission(ptype)`.
async fn check_doc_permission(
    ctx: &mut Ctx,
    st: &DocState,
    stored: bool,
    ptype: &str,
) -> FrappeResult<()> {
    if !stored {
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

/// `getattr(doc, method)` (nama atribut harus teks), `is_whitelisted(fn)`, lalu `is_valid_http_method(fn)` (method
/// `Document` yang di-whitelist memakai metode HTTP default).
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

/// `isinstance(dn, str | int)` (bool termasuk int).
fn dn_is_str_or_int(dn: &Json) -> bool {
    match dn {
        Json::String(_) | Json::Bool(_) => true,
        Json::Number(n) => n.is_i64() || n.is_u64(),
        _ => false,
    }
}

/// `get_newargs(fn, kwargs)` untuk method `Document` yang di-whitelist (tanpa `**kwargs`, parameter pertama
/// `self`) lalu `doc.run_method(method, **new_kwargs)`: dict -> key di luar parameter dibuang (method yang benar-benar
/// dijalankan hanya punya `self`; `flags`/`ignore_permissions` juga dibuang), `self` bentrok dengan parameter
/// posisional `run_method`; nilai lain gagal di `kwargs.items()`.
fn v2_newargs(kwargs: &Json) -> FrappeResult<Map<String, Json>> {
    match kwargs {
        Json::Object(map) if map.contains_key("self") => Err(FrappeError::new(
            ExcType::TypeError,
            "Document.run_method() got multiple values for argument 'self'",
        )),
        Json::Object(_) => Ok(Map::new()),
        other => Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{}' object has no attribute 'items'", py::type_name(other)),
        )),
    }
}

/// `doc.apply_fieldlevel_read_permissions()`, `frappe.response.docs.append(doc)` (diserialisasi
/// `as_dict(no_nulls=True)`), lalu hasil method dalam bentuk JSON (dokumen yang sama untuk `submit`/`cancel`).
async fn finish(ctx: &mut Ctx, st: &mut DocState, result: RunResult) -> FrappeResult<Option<Json>> {
    let masked = karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut st.doc).await?;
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

/// `handler.py:run_doc_method`. `args`/`arg` hanya dipakai method yang punya parameter (`rename`, `add_comment`,
/// D-4 di [`ops::run_method_on`]); `frappe.parse_json(args)` tidak pernah gagal karena `ValueError` ditelan.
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
            check_shadowed_methods(&st)?;
            let stored = is_stored(ctx, &st).await?;
            check_doc_permission(ctx, &st, stored, "read").await?;
            check_if_latest(ctx, &mut st).await?;
            // K32 L1b-1 (S15 R1): kedalaman `doc.run_method` -> `Document.hook` -> `submit` (oracle 483/483).
            st.email_frames = karat_doc::validators::EmailFrames::RunDocMethod;
            st
        };
        let method = whitelisted_method(ctx, &st, &arg(&args, "method"))?;
        let result = ops::run_method_on(ctx, &mut st, &method, Map::new()).await?;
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

/// Spec pengikatan `frappe.call(run_doc_method, **frappe.form_dict)` v2 (`get_newargs` lalu argumen wajib).
fn v2_spec() -> MethodSpec {
    MethodSpec::new("frappe.api.v2.run_doc_method", run_doc_method_v2_bound).params(&V2_PARAMS)
}

/// Rute `/api/v2/method/run_doc_method`.
fn run_doc_method_v2<'a>(ctx: &'a mut Ctx, _args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let args = v2_spec().bind(&ctx.form_dict)?;
        run_doc_method_v2_bound(ctx, args).await
    })
}

/// `api/v2.py:run_doc_method` setelah argumen diikat.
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
        check_shadowed_methods(&st)?;
        // `PERMISSION_MAP`: POST `write`, GET/QUERY `read`; dokumen yang belum tersimpan butuh `create`.
        let mut ptype = if ctx.request.method == "POST" {
            "write"
        } else {
            "read"
        };
        let stored = is_stored(ctx, &st).await?;
        if ptype == "write" && !stored {
            ptype = "create";
        }
        check_doc_permission(ctx, &st, stored, ptype).await?;
        check_if_latest(ctx, &mut st).await?;
        // K32 L1b-1 (S15 R1): `api/v2.py:run_doc_method` (oracle 484/484).
        st.email_frames = karat_doc::validators::EmailFrames::RunDocMethodV2;
        let method = whitelisted_method(ctx, &st, &arg(&args, "method"))?;
        let new_kwargs = v2_newargs(&kwargs)?;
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
    fn dn_hanya_str_atau_int() {
        assert!(dn_is_str_or_int(&json!("x")));
        assert!(dn_is_str_or_int(&json!(5)));
        assert!(dn_is_str_or_int(&json!(true)));
        assert!(!dn_is_str_or_int(&json!(5.5)));
        assert!(!dn_is_str_or_int(&json!({"a": 1})));
        assert!(!dn_is_str_or_int(&json!([1])));
    }

    /// Diamati di oracle 9 Des 2026 (POST `/api/v2/method/run_doc_method`, `cancel` atas dokumen baru).
    #[test]
    fn get_newargs_v2() {
        let msg = |v: Json| v2_newargs(&v).map_err(|e| (e.exc, e.message));
        assert_eq!(msg(json!({})), Ok(Map::new()));
        assert_eq!(
            msg(json!({"flags": 1, "ignore_permissions": 1, "x": 2})),
            Ok(Map::new())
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

    #[test]
    fn spec_v2_mengikat_argumen_wajib() {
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
