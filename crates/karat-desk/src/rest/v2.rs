//! `frappe/api/v2.py` read path: `document_list` (qb mode, `has_next_page`), `read_doc`, `copy_doc`, `get_meta`,
//! `count`, `/method/<doctype>/<method>` (`handle_rpc_call` with `load_doctype_module`), `logout`,
//! `execute_doc_method`, discovery (S-HTTP-18).

use super::{DocTarget, get_doc, is_whitelisted_doc_method};
use crate::form::load::{push_doc, restore_masked};
use karat_core::pystr::PyInt;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::exec::{self, RunOpts};
use karat_db::query::{Access, GetQuery, QueryMode, py};
use karat_doc::ops::{self, RunResult};
use karat_doc::{AsDict, DocState, lifecycle};
use karat_http::pipeline::Attr;
use karat_http::pymodule::Lookup;
use karat_http::{ApiArgs, Endpoint, MethodResult, Registry};
use serde_json::Value as Json;

fn path_arg(args: &ApiArgs, name: &str) -> String {
    args.get(name).unwrap_or_default().to_owned()
}

/// `document_list(doctype)`: `frappe.qb.get_query(..., limit=limit + 1, ignore_permissions=False)` without
/// `db_query_compat` (order without a direction = DESC, no `IFNULL`), then `query.run(as_dict, debug)`,
/// `response["has_next_page"] = len(data) > limit`, `data[:limit]`.
fn document_list<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let form = ctx.form_dict.clone();
        let null = Json::Null;
        let fields = karat_core::json::parse_json(form.get("fields").unwrap_or(&null))?;
        let filters = karat_core::json::parse_json(form.get("filters").unwrap_or(&null))?;
        let order_by = form.get("order_by").cloned().unwrap_or(Json::Null);
        // Unbounded Python `cint` and `limit + 1` without saturation (RULE2-4): pypika writes a value above 2^64-1 into
        // LIMIT/OFFSET as it is, and MariaDB then rejects it (1064 `MySQLdb.ProgrammingError`), like the v1 path
        // (QRY-3).
        let start_big = form
            .get("start")
            .map_or(PyInt::Small(0), karat_core::pystr::cint_big);
        let limit_big = form
            .get("limit")
            .map_or(PyInt::Small(20), karat_core::pystr::cint_big);
        let limit_plus_one = limit_big.plus_one();
        let start = start_big.saturating_i64();
        let limit = limit_big.saturating_i64();
        let group_by = form.get("group_by").cloned().unwrap_or(Json::Null);
        let debug = form.get("debug").is_some_and(py::truthy);
        let as_dict = form.get("as_dict").is_none_or(py::truthy);

        let meta = karat_meta::get_meta(ctx, &doctype).await;
        let q = GetQuery {
            doctype: &doctype,
            fields: &fields,
            filters: Some(&filters).filter(|f| !f.is_null()),
            or_filters: None,
            order_by: Some(&order_by),
            group_by: Some(&group_by).filter(|g| !g.is_null()),
            limit: limit_plus_one.saturating_i64(),
            offset: start,
            distinct: false,
            access: Access::Perm,
            mode: QueryMode::Qb,
            parent_doctype: None,
            reference_doctype: None,
            ignore_user_permissions: false,
        };
        if let Ok(m) = &meta
            && m.is_virtual()
        {
            // STUB S-QUERY-04: `controller.get_list(query)` (virtual DocType) after `frappe.qb.get_query`.
            return Err(FrappeError::not_implemented(format!(
                "v2 document_list virtual DocType {doctype}"
            )));
        }
        let mut log = Vec::new();
        let built = {
            let mut env = karat_perm::PermEnv::new(ctx, None);
            karat_db::query::get_query(&q, &mut env).await
        };
        let res = {
            match built {
                Ok(mut query) => {
                    // `controller = get_controller(doctype)` after get_query, before run: a name whose letter case
                    // differs from the canonical name -> ImportError (review finding M2 QRY2-7), not a query on
                    // `tab<name>`, which does not exist.
                    if let Ok(m) = &meta {
                        karat_doc::controller::check_requested_name(ctx, &doctype, m).await?;
                    }
                    let mut env = karat_perm::PermEnv::new(ctx, None);
                    if limit_plus_one.exceeds_u64() || start_big.exceeds_u64() {
                        // `if offset:` without a limit -> `MAX_LIMIT` (2^64-1), `database/query.py:Engine.get_query`.
                        let limit_text = if q.limit != 0 {
                            limit_plus_one.text()
                        } else {
                            u64::MAX.to_string()
                        };
                        query.set_literal_limit(limit_text, (start != 0).then(|| start_big.text()));
                    }
                    let opts = RunOpts {
                        as_dict,
                        pluck: false,
                        update: None,
                        debug,
                    };
                    exec::run(&query, &mut env, &opts, &mut log)
                        .await
                        .map_err(FrappeError::from)
                }
                Err(e) => Err(e.into()),
            }
        };
        ctx.debug_log.extend(log);
        let data = res?.to_json();
        let Json::Array(rows) = data else {
            return Ok(Some(data));
        };
        let len = i64::try_from(rows.len()).unwrap_or(i64::MAX);
        ctx.set_response("has_next_page", Json::Bool(len > limit));
        Ok(Some(Json::Array(py_slice_to(rows, limit))))
    })
}

/// Python `data[:limit]` (a negative limit counts from the end).
fn py_slice_to(mut rows: Vec<Json>, limit: i64) -> Vec<Json> {
    let len = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    let end = if limit < 0 {
        (len + limit).max(0)
    } else {
        limit.min(len)
    };
    rows.truncate(usize::try_from(end).unwrap_or(0));
    rows
}

/// `read_doc(doctype, name)`: `as_dict()` (nulls included), Link field values of type `int` become text.
fn read_doc<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        let mut loaded = get_doc(ctx, &doctype, DocTarget::Name(Json::String(name))).await?;
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        let mut d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict::default())?;
        let meta = loaded.meta().clone();
        for (key, v) in d.iter_mut() {
            if let Some(df) = meta.get_field(key)
                && df.fieldtype() == "Link"
                && let Json::Number(n) = v
                && (n.is_i64() || n.is_u64())
            {
                *v = Json::String(n.to_string());
            }
        }
        Ok(Some(Json::Object(d)))
    })
}

/// `copy_doc(doctype, name, ignore_no_copy=True)`: `frappe.copy_doc`, then `as_dict(no_private_properties=True,
/// no_nulls=True)`.
fn copy_doc<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        let mut loaded = get_doc(ctx, &doctype, DocTarget::Name(Json::String(name))).await?;
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        let copy = karat_doc::copy::copy_doc(&loaded.doc);
        let d = karat_doc::as_dict(&copy, &loaded.metas, AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(d)))
    })
}

/// `get_meta(doctype)`: `frappe.only_for("All")`, then `frappe.get_meta(doctype)` (`Meta.as_dict(no_nulls=True)`
/// through `json_handler`).
fn get_meta<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        karat_perm::roles::only_for(ctx, &["All"], false).await?;
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        Ok(Some(Json::Object(meta.to_json(true))))
    })
}

/// `count(doctype)`: `form_dict.doctype = doctype; return reportview.get_count()`.
fn count<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        ctx.form_dict
            .insert("doctype".into(), Json::String(doctype));
        crate::reportview::get_count_from_form(ctx).await
    })
}

/// `handle_rpc_call(method, doctype)`: `load_doctype_module(doctype)` -> `module.__name__ + "." + method`, then
/// the v2 RPC path of `karat-http`.
fn doctype_rpc<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let method = path_arg(&args, "method");
        let module = load_doctype_module(ctx, &doctype, &method).await?;
        karat_http::api::rpc_v2(ctx, &format!("{module}.{method}")).await
    })
}

/// `modules/utils.py:load_doctype_module(doctype)`: `get_doctype_module` (the map `name -> module` from
/// `tabDocType`, exact key; not there -> `frappe.throw("DocType {} not found", DoesNotExistError)` without the
/// attribute `doctype`), `get_module_app`, `get_module_name`, then the module import (`ImportError` if there is no
/// Python file). `attr` is only for checking that the module exists.
async fn load_doctype_module(ctx: &mut Ctx, doctype: &str, attr: &str) -> FrappeResult<String> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `module` FROM `tabDocType` WHERE `name` = ?",
        &[Value::from(doctype)],
    )
    .await?;
    let module = rows
        .iter()
        .find(|r| matches!(r.get("name"), Some(Value::Str(n)) if n == doctype))
        .and_then(|r| match r.get("module") {
            Some(Value::Str(m)) if !m.is_empty() => Some(m.clone()),
            _ => None,
        });
    let Some(module) = module else {
        return Err(FrappeError::throw(
            ExcType::DoesNotExistError,
            format!("DocType {doctype} not found"),
        ));
    };
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(FrappeError::not_implemented(
            "load_doctype_module outside the request pipeline",
        ));
    };
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let app = karat_meta::modules::module_app(&paths.apps, &installed, &module)?;
    let scrub = karat_meta::modules::scrub;
    let name = format!(
        "{}.{}.doctype.{}.{}",
        scrub(&app),
        scrub(&module),
        scrub(doctype),
        scrub(doctype)
    );
    if let Attr::Source(found @ Lookup::NoModule { .. }) =
        karat_http::api::find_attr(ctx, &name, attr)?
    {
        let err = found.error_text().unwrap_or_default();
        return Err(FrappeError::new(
            ExcType::ImportError,
            format!(
                "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: {err}"
            ),
        ));
    }
    Ok(name)
}

/// `logout()`: `frappe.local.login_manager.logout()`, then `frappe.db.commit()`; no `data`.
fn logout<'a>(ctx: &'a mut Ctx, _args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_auth::login::logout(ctx).await?;
        ctx.db.commit_and_chain().await?;
        Ok(None)
    })
}

/// `execute_doc_method(doctype, name, method)` v2 (`api/v2.py`): `get_doc`, `doc.is_whitelisted(method)`,
/// `is_valid_http_method`, `check_permission(PERMISSION_MAP[request.method])` (GET/QUERY `read`, POST `write`),
/// `run_method(method, **form_dict)`, `apply_fieldlevel_read_permissions()`, `response.docs.append(doc.as_dict())`
/// (with nulls), then `data` = the result (`Document` -> `as_dict(no_nulls=True)` of the same document).
fn doc_method<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        let method = path_arg(&args, "method");
        let loaded = get_doc(ctx, &doctype, DocTarget::Name(Json::String(name))).await?;
        is_whitelisted_doc_method(ctx, &loaded.doc, loaded.meta(), &method)?;
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        let ptype = permission_map(&ctx.request.method);
        lifecycle::check_permission(ctx, &st, ptype).await?;
        // `doc.run_method(method, **frappe.form_dict)`: a `None` multipart key fails here (S10, FR-API-7).
        karat_http::form::splat_form_dict(ctx)?;
        let kwargs = ctx.form_dict.clone();
        let result = ops::run_method_on(ctx, &mut st, &method, kwargs).await?;
        let masked =
            karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut st.doc).await?;
        let dict = |no_nulls: bool| -> FrappeResult<Json> {
            let mut d = karat_doc::as_dict(&st.doc, &st.metas, AsDict { no_nulls })?;
            restore_masked(&mut d, &st.doc, &masked);
            Ok(Json::Object(d))
        };
        push_doc(ctx, dict(false)?);
        Ok(match result {
            RunResult::None => None,
            RunResult::Value(v) => Some(v),
            RunResult::SelfDoc => Some(dict(true)?),
        })
    })
}

/// `PERMISSION_MAP[frappe.request.method]`: the document method route only accepts GET, POST, and QUERY.
fn permission_map(http_method: &str) -> &'static str {
    if http_method == "POST" {
        "write"
    } else {
        "read"
    }
}

/// Endpoints of `api/discovery.py`: `frappe.only_for(SYSTEM_USER_ROLE)` ("Desk User") is real, the introspection
/// content is D-4.
fn discovery<'a>(ctx: &'a mut Ctx, _args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["Desk User"], false).await?;
        // STUB S-HTTP-18: discovery content (introspection of signatures/docstrings of whitelisted methods, RQ cache)
        // in M6.
        Err(FrappeError::not_implemented("/api/v2/discovery"))
    })
}

pub fn register(reg: &mut Registry) {
    reg.api_endpoint(Endpoint::V2List, document_list);
    reg.api_endpoint(Endpoint::V2Read, read_doc);
    reg.api_endpoint(Endpoint::V2Copy, copy_doc);
    reg.api_endpoint(Endpoint::V2Meta, get_meta);
    reg.api_endpoint(Endpoint::V2Count, count);
    reg.api_endpoint(Endpoint::V2DoctypeRpc, doctype_rpc);
    reg.api_endpoint(Endpoint::V2Logout, logout);
    reg.api_endpoint(Endpoint::V2DocMethod, doc_method);
    for ep in [
        Endpoint::V2DiscoveryRoot,
        Endpoint::V2DiscoverySearch,
        Endpoint::V2DiscoveryMethods,
        Endpoint::V2DiscoveryMethod,
        Endpoint::V2DiscoveryDoctypeMethods,
        Endpoint::V2DiscoveryDoctypeMethod,
    ] {
        reg.api_endpoint(ep, discovery);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slice_python() {
        let rows = vec![json!(1), json!(2), json!(3)];
        assert_eq!(py_slice_to(rows.clone(), 2), vec![json!(1), json!(2)]);
        assert_eq!(py_slice_to(rows.clone(), 0), Vec::<Json>::new());
        assert_eq!(py_slice_to(rows.clone(), -1), vec![json!(1), json!(2)]);
        assert_eq!(py_slice_to(rows.clone(), -5), Vec::<Json>::new());
        assert_eq!(py_slice_to(rows, 10).len(), 3);
    }
}
