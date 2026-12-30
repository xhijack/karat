//! `frappe/api/v1.py` read path: `document_list` (`GET|QUERY /api/resource/<doctype>`), `read_doc` (`GET
//! /api/resource/<doctype>/<name>`, `expand_links`), `execute_doc_method` (`run_method`).

use super::{DocTarget, expand, get_doc, is_whitelisted_doc_method, sbool};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::py;
use karat_doc::ops::{self, RunResult};
use karat_doc::{AsDict, DocState, lifecycle};
use karat_http::{ApiArgs, Endpoint, MethodResult, Registry};
use serde_json::{Map, Value as Json};

fn path_arg(args: &ApiArgs, name: &str) -> String {
    args.get(name).unwrap_or_default().to_owned()
}

/// `document_list(doctype)`: `parse_json` of `fields`/`expand` (orjson), `setdefault("limit_page_length", limit or
/// limit_page_length or 20)`, `sbool` of `as_dict`/`debug`, then `frappe.call(frappe.client.get_list, doctype,
/// **form_dict)`.
fn document_list<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        for key in ["fields", "expand"] {
            if let Some(v) = ctx.form_dict.get(key).filter(|v| py::truthy(v)).cloned() {
                let parsed = karat_core::json::parse_json(&v)?;
                ctx.form_dict.insert(key.into(), parsed);
            }
        }
        if !ctx.form_dict.contains_key("limit_page_length") {
            let v = ctx
                .form_dict
                .get("limit")
                .filter(|v| py::truthy(v))
                .cloned()
                .unwrap_or_else(|| Json::from(20));
            ctx.form_dict.insert("limit_page_length".into(), v);
        }
        for param in ["as_dict", "debug"] {
            if let Some(v) = ctx.form_dict.get(param).filter(|v| !v.is_null()).cloned() {
                ctx.form_dict.insert(param.into(), sbool(&v));
            }
        }
        let kwargs = ctx.form_dict.clone();
        karat_http::call_method(
            ctx,
            "frappe.client.get_list",
            vec![Json::String(doctype)],
            kwargs.clone(),
        )
        .await
        .map_err(|e| crate::client::frappe_dict_type_error(e, &["fields", "expand"], &kwargs))
    })
}

/// `read_doc(doctype, name)`.
fn read_doc<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        // "Backward compatiblity".
        if ctx.form_dict.contains_key("run_method") {
            return execute_doc_method(ctx, &doctype, &name, None).await;
        }
        let mut loaded = get_doc(ctx, &doctype, DocTarget::Name(Json::String(name))).await?;
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        let expand_links = ctx.form_dict.get("expand_links").map_or(Json::Null, sbool);
        if py::truthy(&expand_links) {
            let mut d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict::default())?;
            link_and_dynamic_link_values(ctx, &mut d).await?;
            table_and_multiselect_values(ctx, &mut d).await?;
            return Ok(Some(Json::Object(d)));
        }
        // `return doc` -> `__json__` -> `as_dict(no_nulls=True)`.
        let d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(d)))
    })
}

/// `get_values_for_link_and_dynamic_link_fields(doc_dict)`: Link, then Dynamic Link fields (meta order) that
/// have a value are replaced by the linked document (`frappe.get_doc(..., check_permission="read")` +
/// `apply_fieldlevel_read_permissions`, serialized with `__json__`).
async fn link_and_dynamic_link_values(
    ctx: &mut Ctx,
    d: &mut Map<String, Json>,
) -> FrappeResult<()> {
    let doctype = d
        .get("doctype")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let fields: Vec<(String, bool, String)> = meta
        .link_fields()
        .into_iter()
        .map(|f| (f, true))
        .chain(meta.dynamic_link_fields().into_iter().map(|f| (f, false)))
        .filter_map(|(f, is_link)| {
            Some((
                f.fieldname()?.to_owned(),
                is_link,
                f.options().unwrap_or_default().to_owned(),
            ))
        })
        .collect();
    for (fieldname, is_link, options) in fields {
        let value = d.get(&fieldname).cloned().unwrap_or(Json::Null);
        if !py::truthy(&value) {
            continue;
        }
        let link_doctype = if is_link {
            options
        } else {
            match d.get(&options) {
                Some(Json::String(s)) => s.clone(),
                other => {
                    // STUB S-HTTP-02: `frappe.get_doc(<not str>, name)` (a Dynamic Link whose DocType field is empty
                    // or has already been replaced by a linked document).
                    return Err(FrappeError::not_implemented(format!(
                        "expand_links Dynamic Link {fieldname} with a DocType of type {}",
                        other.map_or("NoneType", py::type_name)
                    )));
                }
            }
        };
        let mut link = get_doc(ctx, &link_doctype, DocTarget::from_json(value)).await?;
        karat_perm::check_permission(ctx, &link.doc, "read").await?;
        karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut link.doc).await?;
        let ld = karat_doc::as_dict(&link.doc, &link.metas, AsDict { no_nulls: true })?;
        d.insert(fieldname, Json::Object(ld));
    }
    Ok(())
}

/// `get_values_for_table_and_multiselect_fields(doc_dict)`: the Link fields of every child table are expanded
/// through `attach_expanded_links`.
async fn table_and_multiselect_values(
    ctx: &mut Ctx,
    d: &mut Map<String, Json>,
) -> FrappeResult<()> {
    let doctype = d
        .get("doctype")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let tables: Vec<(String, String)> = meta
        .table_fields(false)
        .into_iter()
        .filter_map(|f| Some((f.fieldname()?.to_owned(), f.options()?.to_owned())))
        .collect();
    for (fieldname, child) in tables {
        let child_meta = karat_meta::get_meta(ctx, &child).await?;
        let links: Vec<Json> = child_meta
            .link_fields()
            .into_iter()
            .filter_map(|f| f.fieldname().map(|n| Json::String(n.to_owned())))
            .collect();
        let mut rows = d.get(&fieldname).cloned().unwrap_or(Json::Null);
        expand::attach_expanded_links(ctx, &child, &mut rows, &links).await?;
        d.insert(fieldname, rows);
    }
    Ok(())
}

/// `execute_doc_method(doctype, name, method=None)` v1 (`api/v1.py`): `method or form_dict.pop("run_method")`,
/// `get_doc`, `doc.is_whitelisted(method)`, `is_valid_http_method` (whitelisted `Document` methods accept
/// all default HTTP methods), `check_permission` (GET `read`, POST `write`, otherwise `read`), then
/// `doc.run_method(method, **form_dict)`. A `Document` result is serialized with `as_dict(no_nulls=True)` without
/// `apply_fieldlevel_read_permissions`; GET and QUERY are rolled back by `app.py:sync_database`.
pub async fn execute_doc_method(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    method: Option<String>,
) -> MethodResult {
    let method = match method {
        Some(m) => m,
        None => match ctx.form_dict.shift_remove("run_method") {
            Some(Json::String(s)) => s,
            Some(other) => py::str_of(&other),
            None => return Err(FrappeError::new(ExcType::KeyError, "'run_method'")),
        },
    };
    let loaded = get_doc(ctx, doctype, DocTarget::Name(Json::String(name.to_owned()))).await?;
    is_whitelisted_doc_method(ctx, &loaded.doc, loaded.meta(), &method)?;
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let ptype = if ctx.request.method == "POST" {
        "write"
    } else {
        "read"
    };
    lifecycle::check_permission(ctx, &st, ptype).await?;
    // `doc.run_method(method, **frappe.form_dict)`: a `None` multipart key fails here (S10, FR-API-7).
    karat_http::form::splat_form_dict(ctx)?;
    let kwargs = ctx.form_dict.clone();
    Ok(
        match ops::run_method_on(ctx, &mut st, &method, kwargs).await? {
            RunResult::None => None,
            RunResult::Value(v) => Some(v),
            RunResult::SelfDoc => Some(Json::Object(karat_doc::as_dict(
                &st.doc,
                &st.metas,
                AsDict { no_nulls: true },
            )?)),
        },
    )
}

/// `POST|QUERY /api/resource/<doctype>/<name>`.
fn doc_method<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        execute_doc_method(ctx, &doctype, &name, None).await
    })
}

pub fn register(reg: &mut Registry) {
    reg.api_endpoint(Endpoint::V1List, document_list);
    reg.api_endpoint(Endpoint::V1Read, read_doc);
    reg.api_endpoint(Endpoint::V1DocMethod, doc_method);
}
