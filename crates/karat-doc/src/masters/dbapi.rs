//! `frappe.db.get_value`, `exists`, `set_value`, and `frappe.get_all` for controllers.

use crate::DocState;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::ExecuteArgs;
use karat_db::query::dbutil::{self, OneValue, SetOpts, ValuesOpts};
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};

/// `frappe.db.get_value(doctype, filters, fields)`.
async fn first(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    fields: &Json,
) -> FrappeResult<Option<OneValue>> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        let opts = ValuesOpts::default();
        dbutil::get_value(&mut env, doctype, Some(filters), fields, &opts, &mut log).await
    };
    ctx.debug_log.extend(log);
    Ok(res?)
}

/// `frappe.db.get_value(doctype, filters, field)`; `None` when the row does not exist or its value is NULL.
pub async fn get_value(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    field: &str,
) -> FrappeResult<Option<Value>> {
    Ok(match first(ctx, doctype, filters, &json!(field)).await? {
        Some(OneValue::Scalar(v)) if !v.is_null() => Some(v),
        _ => None,
    })
}

/// [`get_value`] as text; `None` for empty text as well.
pub async fn get_text(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    field: &str,
) -> FrappeResult<Option<String>> {
    let value = get_value(ctx, doctype, filters, field).await?;
    Ok(value
        .map(|v| crate::pyval::cstr(&v))
        .filter(|s| !s.is_empty()))
}

/// `frappe.db.get_value(doctype, filters, [a, b, ...])`.
pub async fn get_tuple(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    fields: &[&str],
) -> FrappeResult<Option<Vec<Value>>> {
    Ok(match first(ctx, doctype, filters, &json!(fields)).await? {
        Some(OneValue::Tuple(v)) => Some(v),
        Some(OneValue::Scalar(v)) => Some(vec![v]),
        _ => None,
    })
}

/// `frappe.db.exists(doctype, filters)`.
pub async fn exists(ctx: &mut Ctx, doctype: &str, filters: &Json) -> FrappeResult<bool> {
    Ok(get_value(ctx, doctype, filters, "name").await?.is_some())
}

/// `frappe.db.set_value(doctype, filters, field, value)` (`modified` changes too).
pub async fn set_value(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    values: &[(&str, Value)],
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let values: Vec<(String, Value)> = values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        let opts = SetOpts::default();
        dbutil::set_value(
            &mut env,
            &site,
            doctype,
            Some(filters),
            &values,
            &opts,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(res?)
}

/// `frappe.get_all(doctype, ...)`: no permissions, no row limit.
pub async fn get_all(ctx: &mut Ctx, doctype: &str, args: ExecuteArgs) -> FrappeResult<Vec<Row>> {
    Ok(karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, args).await?)
}

/// `frappe.get_all(doctype, filters=filters, pluck=field)`; NULL and empty text are skipped.
pub async fn pluck(
    ctx: &mut Ctx,
    doctype: &str,
    filters: Json,
    field: &str,
) -> FrappeResult<Vec<String>> {
    let args = ExecuteArgs::new()
        .set("filters", filters)
        .set("fields", json!([field]));
    let rows = get_all(ctx, doctype, args).await?;
    Ok(rows.iter().filter_map(|r| text(r, field)).collect())
}

/// Text column that is not empty.
pub fn text(row: &Row, field: &str) -> Option<String> {
    row.get(field)
        .filter(|v| !v.is_null())
        .map(crate::pyval::cstr)
        .filter(|s| !s.is_empty())
}

/// Document field value as text (`cstr`).
pub fn field(st: &DocState, name: &str) -> String {
    st.doc.get(name).map(crate::pyval::cstr).unwrap_or_default()
}

/// `frappe.get_doc(doctype, name)`.
pub async fn get_doc(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<DocState> {
    match crate::load::get_doc(ctx, doctype, name, false).await? {
        Some(loaded) => Ok(DocState::from_loaded(loaded.doc, loaded.metas)),
        None => Err(crate::load::not_found(ctx, doctype, name)),
    }
}

/// An event the controller does not claim.
pub fn unclaimed(doctype: &str, ev: crate::controller::Event) -> FrappeError {
    FrappeError::internal(format!("{doctype} does not claim {}", ev.as_str()))
}

/// `frappe.throw(message)`.
pub fn throw(ctx: &mut Ctx, message: impl Into<String>) -> FrappeError {
    ctx.throw(ExcType::ValidationError, message)
}
