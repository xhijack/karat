//! `frappe/desk/search.py:validate_ignore_user_permissions` and `can_fill_form`, plus
//! `frappe/desk/form/linked_with.py:get_parent_doctypes` (FR-DESK-5, S8 W1).

use karat_core::{Ctx, ExcType, FrappeResult, MetaRow, MsgPrint};
use karat_db::query::{ExecuteArgs, run_list};
use karat_doc::validate::bold;
use karat_doc::validators::escape_html;
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::json;

/// `frappe.model.table_fields`.
const TABLE_FIELDS: [&str; 2] = ["Table", "Table MultiSelect"];

/// `frappe.throw(message, title=_('Error validating "Ignore User Permissions"'))`.
fn throw(ctx: &mut Ctx, message: String) -> karat_core::FrappeError {
    ctx.throw_with(
        MsgPrint::new(message)
            .title("Error validating \"Ignore User Permissions\"")
            .raise(ExcType::ValidationError),
    )
}

/// `can_search(*fields)`: a read-only or hidden field has no search box.
fn can_search(fields: &[&MetaRow]) -> bool {
    !fields
        .iter()
        .any(|f| f.truthy("read_only") || f.truthy("hidden"))
}

/// `frappe.db.exists("DocType", name)`.
pub(super) async fn doctype_exists(ctx: &mut Ctx, name: &str) -> FrappeResult<bool> {
    let rows = run_list(
        &mut CtxEnv::new(ctx),
        "DocType",
        ExecuteArgs::new()
            .set("filters", json!({ "name": name }))
            .set("fields", json!(["name"]))
            .set("limit_page_length", json!(1))
            .set("order_by", serde_json::Value::Null),
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `get_parent_doctypes([child])[child]`: the DocTypes that embed `child` in a Table/Table MultiSelect field
/// (DocField, then Custom Field).
pub async fn get_parent_doctypes(ctx: &mut Ctx, child: &str) -> FrappeResult<Vec<String>> {
    let filters = json!([
        ["fieldtype", "in", TABLE_FIELDS],
        ["options", "in", [child]]
    ]);
    let mut parents = Vec::new();
    for (doctype, parent_col) in [("DocField", "parent"), ("Custom Field", "dt as parent")] {
        let rows = run_list(
            &mut CtxEnv::new(ctx),
            doctype,
            ExecuteArgs::new()
                .set("filters", filters.clone())
                .set("fields", json!([parent_col, "options"])),
        )
        .await?;
        for r in rows {
            if let Some(p) = r.get("parent").and_then(|v| v.as_str()) {
                parents.push(p.to_owned());
            }
        }
    }
    Ok(parents)
}

/// `can_fill_form(doctype)`: the user may `create`/`write` the DocType itself, or (child table) one of its parents.
pub async fn can_fill_form(ctx: &mut Ctx, doctype: &str) -> FrappeResult<bool> {
    let forms = if karat_meta::is_table(ctx, doctype).await? {
        get_parent_doctypes(ctx, doctype).await?
    } else {
        vec![doctype.to_owned()]
    };
    for form in &forms {
        for ptype in ["create", "write"] {
            if karat_perm::has_permission(ctx, HasPerm::new(form, ptype).quiet()).await? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// `validate_ignore_user_permissions(form_doctype, link_fieldname, link_doctype)`: whether the search may
/// ignore User Permissions; raises if the field does not allow it.
pub async fn validate_ignore_user_permissions(
    ctx: &mut Ctx,
    form_doctype: &str,
    link_fieldname: &str,
    link_doctype: &str,
) -> FrappeResult<bool> {
    if !can_fill_form(ctx, form_doctype).await? {
        return Ok(false);
    }
    let meta = karat_meta::get_meta(ctx, form_doctype).await?;
    let mut matched_child_field: Option<MetaRow> = None;
    let mut locked_child_field = false;
    for table_field in meta.table_fields(false) {
        let Some(options) = table_field.options() else {
            continue;
        };
        if !doctype_exists(ctx, options).await? {
            continue;
        }
        let child_meta = karat_meta::get_meta(ctx, options).await?;
        let Some(child_field) = child_meta.get_field(link_fieldname) else {
            continue;
        };
        let ft = child_field.fieldtype();
        if ft != "Link" && ft != "Dynamic Link" {
            continue;
        }
        if ft == "Link" && child_field.options() != Some(link_doctype) {
            continue;
        }
        if child_field.truthy("ignore_user_permissions") {
            if can_search(&[table_field, child_field]) {
                return Ok(true);
            }
            // Keep looking: a parent field with the same name may still allow it.
            locked_child_field = true;
            continue;
        }
        matched_child_field = Some(child_field.clone());
    }

    let mut link_field: Option<MetaRow> = meta
        .get_field(link_fieldname)
        .filter(|f| matches!(f.fieldtype(), "Link" | "Dynamic Link" | "Table MultiSelect"))
        .cloned();
    let mut field_doctype = form_doctype.to_owned();

    if locked_child_field
        && !link_field
            .as_ref()
            .is_some_and(|f| f.truthy("ignore_user_permissions"))
    {
        return Ok(false);
    }
    if link_field.is_none()
        && let Some(child) = matched_child_field
    {
        field_doctype = child.get_str("parent").unwrap_or_default().to_owned();
        link_field = Some(child);
    }

    let Some(link_field) = link_field else {
        // Bulk edit names its value field "value", not the name of the field being filled.
        if meta.fields.iter().any(|f| {
            f.fieldtype() == "Link"
                && f.options() == Some(link_doctype)
                && f.truthy("ignore_user_permissions")
                && can_search(&[f])
        }) {
            return Ok(true);
        }
        let msg = format!(
            "Field <code>{}</code> not found in {}",
            escape_html(link_fieldname),
            bold(form_doctype)
        );
        return Err(throw(ctx, msg));
    };

    if !can_search(&[&link_field]) {
        return Ok(false);
    }

    let label = link_field
        .get_str("label")
        .filter(|l| !l.is_empty())
        .unwrap_or(link_fieldname)
        .to_owned();
    let mut ignore_user_permissions = link_field.truthy("ignore_user_permissions");
    let mut found_doctype: Option<String> = None;

    if link_field.fieldtype() == "Table MultiSelect" {
        let child_doctype = link_field.options().unwrap_or_default().to_owned();
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        let Some(child_link_field) = child_meta.fields.iter().find(|f| f.fieldtype() == "Link")
        else {
            let msg = format!(
                "Table MultiSelect requires a table with at least one Link field, but none was found in {}",
                bold(&child_doctype)
            );
            return Err(throw(ctx, msg));
        };
        found_doctype = child_link_field.options().map(str::to_owned);
        if !ignore_user_permissions {
            ignore_user_permissions = child_link_field.truthy("ignore_user_permissions");
        }
    }

    if !ignore_user_permissions {
        let msg = format!(
            "The field {} in {} does not allow ignoring user permissions",
            bold(&label),
            bold(&field_doctype)
        );
        return Err(throw(ctx, msg));
    }

    match link_field.fieldtype() {
        // Dynamic Link: the DocType check is skipped.
        "Dynamic Link" => return Ok(true),
        "Link" => found_doctype = link_field.options().map(str::to_owned),
        _ => {}
    }

    if found_doctype.as_deref() != Some(link_doctype) {
        let msg = format!(
            "The field {} in {} links to {} and not {}",
            bold(&label),
            bold(&field_doctype),
            // `bold(_(None))` -> `<strong>None</strong>`.
            bold(found_doctype.as_deref().unwrap_or("None")),
            bold(&escape_html(link_doctype))
        );
        return Err(throw(ctx, msg));
    }
    Ok(true)
}
