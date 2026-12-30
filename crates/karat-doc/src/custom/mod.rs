//! DocType customisation (M5 S16, FR-DESK-8, M5-D10 e, M5-D11 d, K-M5-24; docs/m5/customize.md): the Custom Field,
//! Property Setter, and Customize Form controllers `Ported` (ADR 0004 variant D+), and the upstream module
//! functions that other paths use (`frappe.make_property_setter`, `delete_property_setter`, `create_custom_field`,
//! `rename_fieldname`).
//!
//! | Module | Upstream |
//! | --- | --- |
//! | [`custom_field`] | `frappe/custom/doctype/custom_field/custom_field.py` |
//! | [`property_setter`] | `frappe/custom/doctype/property_setter/property_setter.py`, `frappe/__init__.py:make_property_setter` |
//! | [`customize_form`] | `frappe/custom/doctype/customize_form/customize_form.py` |
//!
//! `on_update`/`on_trash` of Custom Field and Property Setter and `save_customization` are the first callers of
//! [`karat_meta::cache::clear_doctype_cache`] on a write path (C14, M5-D11 d): other processes see the new meta
//! without a restart through the L1 invalidation message (test
//! `crates/karat-http/tests/customize_two_appstate.rs`).

pub mod custom_field;
pub mod customize_form;
pub mod property_setter;

use crate::controller::ControllerRegistry;
use karat_core::{Ctx, FrappeResult, Value};

/// Register the three controllers in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    custom_field::register(reg);
    property_setter::register(reg);
    customize_form::register(reg);
}

/// `frappe.bold(text)` (`frappe/__init__.py:bold`): `<strong>{text}</strong>` with `str(text)` (None -> "None").
pub(crate) fn bold(v: Option<&Value>) -> String {
    format!("<strong>{}</strong>", py_str(v))
}

/// Python's `str(x)` for a field value (None -> "None").
pub(crate) fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => crate::pyval::cstr(v),
    }
}

/// Text value of a field (None when not a str).
pub(crate) fn text(v: Option<&Value>) -> Option<&str> {
    v.and_then(crate::pyval::as_str)
}

/// `frappe.clear_cache(doctype=dt)` (`frappe/__init__.py:clear_cache`): `cache_manager.clear_doctype_cache(dt)` and
/// `reset_metadata_version()` when `dt` is truthy, otherwise the full `frappe.clear_cache()`. A boot that another
/// user builds before the commit holds the old state, so `bootinfo` is dropped again afterwards (M5-D11 a).
pub async fn clear_cache_for(ctx: &mut Ctx, doctype: Option<&str>) -> FrappeResult<()> {
    match doctype {
        Some(dt) if !dt.is_empty() => karat_meta::cache::clear_doctype_cache(ctx, dt).await?,
        _ => {
            karat_meta::cache::clear_site_cache(ctx).await?;
            crate::cache_keys::repeat(ctx, &["bootinfo"]);
        }
    }
    Ok(())
}

/// `frappe.db.get_value("DocField", {"parent": parent, "fieldname": fieldname}, column)`: the first `tabDocField`
/// row with a matching `parent` and `fieldname` (no `parenttype` filter, like upstream), in the default order of
/// `frappe.db.get_value` (`order_by=DefaultOrderBy` = `creation desc`).
pub(crate) async fn docfield_value(
    ctx: &mut Ctx,
    parent: &str,
    fieldname: &str,
    column: &str,
) -> FrappeResult<Option<Value>> {
    let column = karat_db::schema::validate_column_name(column)?;
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT `{column}` AS v FROM `tabDocField` WHERE `parent` = ? AND `fieldname` = ? \
             ORDER BY `creation` DESC LIMIT 1"
        ),
        &[Value::from(parent), Value::from(fieldname)],
    )
    .await?;
    Ok(rows.first().and_then(|r| r.get("v").cloned()))
}

/// `frappe.db.commit()` in the middle of a request (after-commit items that are ready run too).
pub(crate) async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}
