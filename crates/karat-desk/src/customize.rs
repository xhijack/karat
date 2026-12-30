//! Helper endpoints of Customize Form and the Custom Field form (M5 S16, FR-DESK-8, docs/m5/customize.md 2.10, 2.11,
//! 3.3).
//!
//! | Method | Upstream |
//! | --- | --- |
//! | `frappe.core.doctype.doctype.doctype.get_row_size_utilization` | `core/doctype/doctype/doctype.py:get_row_size_utilization` 2196-2204 |
//! | `frappe.custom.doctype.custom_field.custom_field.get_fields_label` | `custom/doctype/custom_field/custom_field.py:get_fields_label` 281-294 |
//! | `frappe.custom.doctype.custom_field.custom_field.rename_fieldname` | `custom_field.py:rename_fieldname` 405-437, `_update_fieldname_references` 440-454 |
//! | `frappe.custom.doctype.customize_form.customize_form.get_orphaned_columns` | `custom/doctype/customize_form/customize_form.py:get_orphaned_columns` 703-707 |
//! | `frappe.custom.doctype.customize_form.customize_form.get_link_filters_from_doc_without_customisations` | `customize_form.py` 739-747 |
//!
//! `get_fields_label` and `get_link_filters_from_doc_without_customisations` do not check permissions (U5 K9,
//! replicated: DocType metadata is open to every logged-in user). `rename_fieldname` runs `validate_column_name` on the
//! new fieldname before the DDL (DEV-49, U5 K4).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, MsgPrint, Value};
use karat_doc::num::{RoundingMethod, flt_prec};
use karat_http::{MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use karat_perm::roles::only_for;
use serde_json::{Value as Json, json};

/// Module `custom_field.py`.
pub const CUSTOM_FIELD: &str = "frappe.custom.doctype.custom_field.custom_field";
/// Module `customize_form.py`.
pub const CUSTOMIZE_FORM: &str = "frappe.custom.doctype.customize_form.customize_form";
/// Module `doctype.py`.
pub const DOCTYPE: &str = "frappe.core.doctype.doctype.doctype";

/// `get_row_size_utilization(doctype: str) -> float`: `frappe.has_permission("DocType", throw=True)`, then
/// `flt(frappe.db.get_row_size(doctype) / frappe.db.MAX_ROW_SIZE_LIMIT * 100, 2)`; any exception (the site DB user
/// cannot see the table -> `int(None)` TypeError, unknown rounding method) -> `0.0`.
fn get_row_size_utilization<'a>(
    ctx: &'a mut Ctx,
    args: karat_http::Args,
) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::has_permission_or_throw(ctx, HasPerm::new("DocType", "read")).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let size = karat_db::schema::describe::row_size(&mut ctx.db, &doctype).await;
        let pct = match size {
            Ok(Some(n)) => {
                let raw = n as f64 / karat_db::schema::type_map::MAX_ROW_SIZE_LIMIT as f64 * 100.0;
                match RoundingMethod::from_setting(ctx.system_settings.get_str("rounding_method")) {
                    Ok(m) => flt_prec(&Value::Float(raw), 2, m),
                    Err(_) => 0.0,
                }
            }
            _ => 0.0,
        };
        Ok(Some(json!(pct)))
    })
}

/// `get_fields_label(doctype: str | None = None)`: `frappe.get_meta(doctype)` (a DocType that does not exist, including
/// `None` -> "DocType None not found"), core / custom DocType -> `msgprint` without `message`, otherwise
/// `[{"value": fieldname or "", "label": _(label) or ""}]` in meta order (Property Setters and Custom Fields already
/// applied). No permission check (U5 K9).
fn get_fields_label<'a>(ctx: &'a mut Ctx, args: karat_http::Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or("None").to_owned();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if karat_core::model::CORE_DOCTYPES.contains(&doctype.as_str()) {
            ctx.msgprint(MsgPrint::new(
                "Custom Fields cannot be added to core DocTypes.",
            ))?;
            return Ok(None);
        }
        if meta.custom() {
            ctx.msgprint(MsgPrint::new(
                "Custom Fields can only be added to a standard DocType.",
            ))?;
            return Ok(None);
        }
        // `_(df.label, context=df.parent)`: Karat has no translations (the label as it is).
        let out: Vec<Json> = meta
            .fields
            .iter()
            .map(|df| {
                json!({
                    "value": df.fieldname().unwrap_or_default(),
                    "label": df.get_str("label").filter(|l| !l.is_empty()).unwrap_or_default(),
                })
            })
            .collect();
        Ok(Some(Json::Array(out)))
    })
}

/// `get_orphaned_columns(doctype: str)`: `frappe.only_for("System Manager")`, `frappe.db.begin(read_only=True)`,
/// then `model/meta.py:trim_table(doctype, dry_run=True)` ([`karat_meta::schema::trim_table`]). The read-only
/// transaction is not replicated: this path writes nothing.
fn get_orphaned_columns<'a>(
    ctx: &'a mut Ctx,
    args: karat_http::Args,
) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_for(ctx, &["System Manager"], false).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let cols = karat_meta::schema::trim_table(ctx, &doctype, true).await?;
        Ok(Some(Json::Array(
            cols.into_iter().map(Json::String).collect(),
        )))
    })
}

/// `get_link_filters_from_doc_without_customisations(doctype: str, fieldname: str)`:
/// `frappe.get_doc("DocType", doctype)` (no permission check; missing -> `DoesNotExistError` "DocType <dt> not found"),
/// the first `fields` row whose fieldname is exactly equal (Python comparison, case sensitive), then `link_filters`;
/// none -> `IndexError`. DocField rows are read directly from `tabDocField` (the DocType document without Custom Fields
/// and Property Setters).
fn get_link_filters<'a>(ctx: &'a mut Ctx, args: karat_http::Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let fieldname = args.str("fieldname").unwrap_or_default().to_owned();
        let found = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabDocType` WHERE `name` = ?",
            &[Value::from(doctype.as_str())],
        )
        .await?;
        let Some(name) = found
            .first()
            .and_then(|r| r.get("name"))
            .and_then(karat_doc::pyval::as_str)
            .map(str::to_owned)
        else {
            return Err(karat_doc::load::not_found(ctx, "DocType", &doctype));
        };
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `fieldname`, `link_filters` FROM `tabDocField` WHERE `parent` = ? AND `parenttype` = 'DocType' \
             AND `parentfield` = 'fields' ORDER BY `idx` ASC",
            &[Value::from(name.as_str())],
        )
        .await?;
        let Some(row) = rows.iter().find(|r| {
            r.get("fieldname")
                .and_then(karat_doc::pyval::as_str)
                .is_some_and(|f| f == fieldname)
        }) else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        };
        Ok(match row.get("link_filters") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.to_json()),
        })
    })
}

/// `rename_fieldname(custom_field: str, fieldname: str)` (POST): see
/// [`karat_doc::custom::custom_field::rename_fieldname`].
fn rename_fieldname<'a>(ctx: &'a mut Ctx, args: karat_http::Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let custom_field = args.str("custom_field").unwrap_or_default().to_owned();
        let fieldname = args.str("fieldname").unwrap_or_default().to_owned();
        karat_doc::custom::custom_field::rename_fieldname(ctx, &custom_field, &fieldname).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(
            &format!("{DOCTYPE}.get_row_size_utilization"),
            get_row_size_utilization,
        )
        .params(&[Param::required("doctype", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{CUSTOM_FIELD}.get_fields_label"),
            get_fields_label,
        )
        .params(&[Param::optional("doctype", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{CUSTOM_FIELD}.rename_fieldname"),
            rename_fieldname,
        )
        .methods(&["POST"])
        .params(&[
            Param::required("custom_field", ParamType::Str),
            Param::required("fieldname", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{CUSTOMIZE_FORM}.get_orphaned_columns"),
            get_orphaned_columns,
        )
        .params(&[Param::required("doctype", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{CUSTOMIZE_FORM}.get_link_filters_from_doc_without_customisations"),
            get_link_filters,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("fieldname", ParamType::Str),
        ]),
    );
}
