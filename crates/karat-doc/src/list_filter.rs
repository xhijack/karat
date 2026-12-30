//! `Ported` List Filter controller (M6 s33, K-M6-115): `frappe/desk/doctype/list_filter/list_filter.py` (class
//! `ListFilter` and the functions `_sanitize_*`, `compute_route_signature`, v16.63.1). The whitelisted methods of that
//! module are in `karat-desk` (`list_layout.rs`).
//!
//! A standard layout (`is_standard`) in `developer_mode` writes or deletes a file in the app source (`export_layout`,
//! `on_trash`). Karat answers with D-4 in `validate` and `on_trash`, before the document is written (STUB S-DESK-13).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, pyval};
use karat_core::html::strip_html;
use karat_core::json::{parse_json, py_json_dumps};
use karat_core::model::STD_FIELDS;
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value, pystr,
};
use karat_db::query::py;
use karat_meta::modules::scrub;
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "List Filter";

/// Events claimed (List Filter manifest).
pub const EVENTS: &[Event] = &[
    Event::Autoname,
    Event::BeforeInsert,
    Event::Validate,
    Event::BeforeSave,
    Event::OnUpdate,
    Event::OnTrash,
];

/// The `ListFilter` class.
#[derive(Debug, Default)]
pub struct ListFilterController;

/// Register List Filter as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ListFilterController));
}

impl DocController for ListFilterController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Autoname => autoname(st),
                Event::BeforeInsert => before_insert(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::BeforeSave => before_save(ctx, st).await?,
                // `on_update` only exports a standard layout; its D-4 is in `validate`.
                Event::OnUpdate => {}
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ListFilterController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn truthy(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

/// Field value as f-string text (`None` becomes `None`).
fn py_text(doc: &Document, field: &str) -> String {
    match doc.get(field) {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => pyval::cstr(v),
    }
}

/// `_clean_filter_name(filter_name)`: `strip_html(cstr(filter_name)).strip()`.
pub fn clean_filter_name(v: Option<&Value>) -> String {
    let text = v.map(pyval::cstr).unwrap_or_default();
    pystr::py_strip(&strip_html(&text)).to_owned()
}

/// `autoname`: a standard layout has the same name on every site; other layouts get a hash.
fn autoname(st: &mut DocState) {
    if !truthy(&st.doc, "is_standard") {
        return;
    }
    let name = format!(
        "{}-{}",
        py_text(&st.doc, "reference_doctype"),
        clean_filter_name(st.doc.get("filter_name"))
    );
    st.doc.set("name", Value::Str(name));
}

/// `before_insert`: a new standard layout is put last in the menu.
async fn before_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !truthy(&st.doc, "is_standard") || truthy(&st.doc, "layout_order") {
        return Ok(());
    }
    let dt = st
        .doc
        .get("reference_doctype")
        .cloned()
        .unwrap_or(Value::Null);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `layout_order` FROM `tabList Filter` WHERE `reference_doctype` = ? AND `is_standard` = 1 \
         ORDER BY `layout_order` DESC LIMIT 1",
        &[dt],
    )
    .await?;
    let last = karat_core::meta::value_cint(rows.first().and_then(|r| r.get("layout_order")));
    st.doc.set("layout_order", Value::Int(last + 1));
    Ok(())
}

/// `_can_edit_global_filter()`: Administrator or System Manager.
pub async fn can_edit_global_filter(ctx: &mut Ctx) -> FrappeResult<bool> {
    if ctx.user == "Administrator" {
        return Ok(true);
    }
    let roles = karat_perm::roles::session_roles(ctx).await?;
    Ok(roles.iter().any(|r| r == "System Manager"))
}

/// `_can_update_list_filter(doc)`: a global layout belongs to global editors, a private layout only to its user.
pub async fn can_update_list_filter(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    if !truthy(doc, "for_user") {
        return can_edit_global_filter(ctx).await;
    }
    Ok(is_for_session_user(ctx, doc))
}

fn is_for_session_user(ctx: &Ctx, doc: &Document) -> bool {
    doc.get("for_user").and_then(pyval::as_str) == Some(ctx.user.as_str())
}

/// `validate`.
async fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let standard = truthy(&st.doc, "is_standard");
    let was = st
        .get_doc_before_save()
        .is_some_and(|before| truthy(before, "is_standard"));
    if standard || was {
        validate_standard(ctx, st, standard, was).await?;
    }
    if !truthy(&st.doc, "for_user") {
        if !can_edit_global_filter(ctx).await? {
            return Err(ctx.throw(
                ExcType::PermissionError,
                "You are not allowed to create or edit global layouts",
            ));
        }
    } else if !is_for_session_user(ctx, &st.doc) && !can_edit_global_filter(ctx).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You are not allowed to assign layouts to other users",
        ));
    }
    // Shared layouts and other users' layouts are changed by a global editor.
    let owned = st
        .get_doc_before_save()
        .is_none_or(|before| is_for_session_user(ctx, before));
    if !owned && !can_edit_global_filter(ctx).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You are not allowed to update this layout",
        ));
    }
    if standard && ctx.site.config.truthy("developer_mode") && !ctx.flags.in_import {
        // STUB S-DESK-13: `export_layout` of the file `doctype/<doctype>/list_filter/<name>.json`.
        return Err(FrappeError::not_implemented(
            "saving a standard List Filter (developer_mode)",
        ));
    }
    Ok(())
}

/// `validate_standard`.
async fn validate_standard(
    ctx: &mut Ctx,
    st: &DocState,
    standard: bool,
    was: bool,
) -> FrappeResult<()> {
    if !ctx.site.config.truthy("developer_mode") && !ctx.flags.in_migrate {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "Standard list layouts can only be changed in developer mode",
        ));
    }
    if !standard {
        return Ok(());
    }
    if !st.is_new() && !was {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Only a new list layout can be made standard",
        ));
    }
    if truthy(&st.doc, "for_user") {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "A standard list layout cannot belong to a user",
        ));
    }
    if !["filter_name", "reference_doctype", "module"]
        .iter()
        .all(|f| truthy(&st.doc, f))
    {
        return Err(ctx.throw(
            ExcType::MandatoryError,
            "Filter Name, Reference Document Type and Module are required for a standard list layout",
        ));
    }
    // Names that differ only in spaces, hyphens, or underscores are exported to the same file.
    let name = py_text(&st.doc, "name");
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabList Filter` WHERE `reference_doctype` = ? AND `is_standard` = 1 \
         AND `name` <> ? ORDER BY `creation` DESC",
        &[
            st.doc
                .get("reference_doctype")
                .cloned()
                .unwrap_or(Value::Null),
            Value::from(name.as_str()),
        ],
    )
    .await?;
    for other in rows.iter().filter_map(|r| r.get("name").map(pyval::cstr)) {
        if scrub(&other) == scrub(&name) {
            return Err(ctx.throw(
                ExcType::DuplicateEntryError,
                format!(
                    "Standard list layout <strong>{other}</strong> already exists with a similar name"
                ),
            ));
        }
    }
    Ok(())
}

/// `on_trash`: a Desk User may delete a List Filter, so its owner is checked here for every delete path.
async fn on_trash(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if ctx.flags.in_migrate {
        return Ok(());
    }
    if !can_update_list_filter(ctx, &st.doc).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You are not allowed to delete this layout",
        ));
    }
    if !truthy(&st.doc, "is_standard") {
        return Ok(());
    }
    if !ctx.site.config.truthy("developer_mode") {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "Standard list layouts can only be deleted in developer mode",
        ));
    }
    // STUB S-DESK-13: delete the export file of a standard layout.
    Err(FrappeError::not_implemented(
        "deleting a standard List Filter (developer_mode)",
    ))
}

/// `frappe.parse_json(self.<field>)`: text is parsed, any other value is unchanged.
fn parsed(v: &Value) -> FrappeResult<Json> {
    parse_json(&v.to_json())
}

/// `before_save`: tidy up the name, drop filters/columns/sorting on fields that do not exist, compute
/// `route_signature`.
async fn before_save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if truthy(&st.doc, "filter_name") {
        let name = clean_filter_name(st.doc.get("filter_name"));
        st.doc.set("filter_name", Value::Str(name));
    }
    if truthy(&st.doc, "reference_doctype") {
        let dt = py_text(&st.doc, "reference_doctype");
        let meta = karat_meta::get_meta(ctx, &dt).await?;
        let valid = valid_filter_fields(&meta);
        if let Some(filters) = st.doc.get("filters").filter(|v| pyval::truthy(v)) {
            let filters = parsed(filters)?;
            let filters = sanitize_filters(ctx, &filters, &valid, &meta).await?;
            st.doc
                .set("filters", Value::Str(py_json_dumps(&Json::Array(filters))));
        }
        if let Some(columns) = st.doc.get("columns").filter(|v| pyval::truthy(v)) {
            let columns = sanitize_columns(&parsed(columns)?, &valid)?;
            st.doc
                .set("columns", Value::Str(py_json_dumps(&Json::Array(columns))));
        }
        let (field, order) =
            sanitize_sorting(st.doc.get("sort_field"), st.doc.get("sort_order"), &valid);
        st.doc.set("sort_field", field);
        st.doc.set("sort_order", order);
    }
    let signature = compute_route_signature(
        st.doc.get("reference_doctype").unwrap_or(&Value::Null),
        &st.doc.get("filters").map_or(Json::Null, Value::to_json),
    )?;
    st.doc.set("route_signature", Value::Str(signature));
    Ok(())
}

/// `_get_valid_filter_fields(reference_doctype)`.
pub fn valid_filter_fields(meta: &DocMeta) -> HashSet<String> {
    STD_FIELDS
        .iter()
        .map(|f| f.fieldname.to_owned())
        .chain(["status_field".to_owned()])
        .chain(
            meta.fields
                .iter()
                .filter_map(|df| df.fieldname().map(ToOwned::to_owned)),
        )
        .collect()
}

/// `x in <set str>`: list and dict are not hashable.
fn in_set(v: &Json, set: &HashSet<String>) -> FrappeResult<bool> {
    match v {
        Json::String(s) => Ok(set.contains(s)),
        Json::Array(_) | Json::Object(_) => {
            let t = py::type_name(v);
            Err(FrappeError::new(
                ExcType::TypeError,
                format!("cannot use '{t}' as a set element (unhashable type: '{t}')"),
            ))
        }
        _ => Ok(false),
    }
}

/// `_sanitize_filters(filters, valid_fields, reference_doctype)`: the filter rows whose field exists in the DocType or
/// in one of its child tables.
async fn sanitize_filters(
    ctx: &mut Ctx,
    filters: &Json,
    valid: &HashSet<String>,
    meta: &DocMeta,
) -> FrappeResult<Vec<Json>> {
    let Json::Array(rows) = filters else {
        return Ok(Vec::new());
    };
    let tables: HashSet<String> = meta
        .table_fields(false)
        .iter()
        .filter_map(|df| df.options().map(ToOwned::to_owned))
        .collect();
    let mut out = Vec::new();
    for row in rows {
        let Json::Array(cells) = row else { continue };
        let (Some(dt), Some(field)) = (cells.first(), cells.get(1)) else {
            continue;
        };
        let keep = in_set(field, valid)? || {
            in_set(dt, &tables)?
                && karat_meta::get_meta(ctx, dt.as_str().unwrap_or_default())
                    .await?
                    .has_field(field.as_str().unwrap_or_default())
        };
        if keep {
            out.push(row.clone());
        }
    }
    Ok(out)
}

/// `_sanitize_columns(columns, valid_fields)`.
fn sanitize_columns(columns: &Json, valid: &HashSet<String>) -> FrappeResult<Vec<Json>> {
    let Json::Array(cols) = columns else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for col in cols {
        if let Json::Object(m) = col
            && in_set(m.get("fieldname").unwrap_or(&Json::Null), valid)?
        {
            out.push(col.clone());
        }
    }
    Ok(out)
}

/// `_sanitize_sorting(sort_field, sort_order, valid_fields)`.
fn sanitize_sorting(
    field: Option<&Value>,
    order: Option<&Value>,
    valid: &HashSet<String>,
) -> (Value, Value) {
    let Some(field) = field.and_then(pyval::as_str).filter(|f| valid.contains(*f)) else {
        return (Value::Null, Value::Null);
    };
    let asc = order.map(pyval::cstr).unwrap_or_default().to_lowercase() == "asc";
    (
        Value::from(field),
        Value::from(if asc { "asc" } else { "desc" }),
    )
}

/// `cstr(x)` for JSON values (list and dict through Python `str()`).
fn cstr(v: &Json) -> String {
    if v.is_null() {
        String::new()
    } else {
        py::str_of(v)
    }
}

/// `compute_route_signature(reference_doctype, filters)`: the stored filters as the query string of the list view URL.
pub fn compute_route_signature(reference_doctype: &Value, filters: &Json) -> FrappeResult<String> {
    let filters = match filters {
        Json::String(_) => parse_json(filters)?,
        other => other.clone(),
    };
    let (Json::Array(rows), true) = (&filters, pyval::truthy(reference_doctype)) else {
        return Ok(String::new());
    };
    let reference = reference_doctype.to_json();
    let mut params: Vec<(String, String)> = Vec::new();
    for row in rows {
        let Json::Array(cells) = row else { continue };
        let [dt, field, operator, value, ..] = cells.as_slice() else {
            continue;
        };
        let key = if *dt == reference {
            cstr(field)
        } else {
            format!("{}.{}", py::str_of(dt), py::str_of(field))
        };
        let value = if operator.as_str() == Some("=") {
            cstr(value)
        } else {
            crate::serialize::json_dumps_compact(&json!([operator, value]))?
        };
        params.push((key, value));
    }
    params.sort();
    Ok(params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    fn sig(filters: &Json) -> String {
        compute_route_signature(&Value::from("ToDo"), filters).expect("signature")
    }

    #[test]
    fn route_signature_sorted_and_compact() {
        assert_eq!(
            sig(&json!([
                ["ToDo", "status", "=", "Open"],
                ["ToDo", "date", "Between", ["2026-01-01", "2026-01-31"]],
                ["KT Child", "qty", ">", 5],
                ["ToDo", "pendek", "="],
                "bukan baris",
            ])),
            "KT Child.qty=[\">\",5]&date=[\"Between\",[\"2026-01-01\",\"2026-01-31\"]]&status=Open"
        );
        assert_eq!(sig(&json!("[[\"ToDo\",\"idx\",\"=\",null]]")), "idx=");
        assert_eq!(sig(&json!({"status": "Open"})), "");
        assert_eq!(
            compute_route_signature(&Value::Null, &json!([["ToDo", "status", "=", "Open"]]))
                .expect("kosong"),
            ""
        );
    }

    #[test]
    fn columns_and_order_filtered() {
        let valid: HashSet<String> = ["status", "status_field"].map(str::to_owned).into();
        let cols = json!([{"fieldname": "status"}, {"fieldname": "hilang"}, "x", {"fieldname": "status_field"}]);
        assert_eq!(
            sanitize_columns(&cols, &valid).expect("columns"),
            vec![
                json!({"fieldname": "status"}),
                json!({"fieldname": "status_field"})
            ]
        );
        assert!(
            sanitize_columns(&json!({"a": 1}), &valid)
                .expect("dict")
                .is_empty()
        );
        let sort = |f: &str, o: &str| {
            sanitize_sorting(Some(&Value::from(f)), Some(&Value::from(o)), &valid)
        };
        assert_eq!(
            sort("status", "ASC"),
            (Value::from("status"), Value::from("asc"))
        );
        assert_eq!(
            sort("status", "x"),
            (Value::from("status"), Value::from("desc"))
        );
        assert_eq!(sort("hilang", "asc"), (Value::Null, Value::Null));
    }

    #[test]
    fn name_without_html() {
        let v = Value::from(" <b>Tugas</b> saya ");
        assert_eq!(clean_filter_name(Some(&v)), "Tugas saya");
        assert_eq!(clean_filter_name(None), "");
    }

    /// Fingerprint of the ported body (ADR 0004 variant D+ item 2).
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("List Filter in the manifest");
        let mut claimed: Vec<&str> = EVENTS.iter().map(|e| e.as_str()).collect();
        claimed.sort_unstable();
        assert_eq!(c.hooks, claimed);
        for (key, want) in [
            ("hook:autoname", "eb7ba6e96ab02c20"),
            ("hook:before_insert", "77f981b796dc3d75"),
            ("hook:before_save", "7096471b11710046"),
            ("hook:on_trash", "c2febcdf27b5fe2c"),
            ("hook:on_update", "1055469f3e89e98c"),
            ("hook:validate", "f522be75ef4e7926"),
            ("method:validate_standard", "067ff8806f898015"),
            ("module:_can_edit_global_filter", "46c729eb7677cd6e"),
            ("module:_can_update_list_filter", "908c1357ae6a0cc0"),
            ("module:_get_valid_filter_fields", "f70ad034ff6be844"),
            ("module:_sanitize_columns", "c65570ff0713d436"),
            ("module:_sanitize_filters", "e42df3ee40a7a0ff"),
            ("module:_sanitize_sorting", "e904184106f64a44"),
            ("module:compute_route_signature", "4c246c2508481ce7"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }
}
