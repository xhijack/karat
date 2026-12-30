//! D-4 pre-check of a DocType save through Desk (M6 S9, FR-DESK-10, M6-D12; ADR 0003 "D-4 sebelum commit tengah").
//!
//! Saving a non-Single DocType commits midway: `validate_child_table` (`add_column`, doctype.md J7), sequence and
//! `MODIFY name`, then `updatedb`. Every branch that Karat does not run must be answered before that point, so
//! [`before_first_write`] runs at the start of `validate` (after permissions, before any write):
//!
//! - a standard DocType with `developer_mode` (S-DOC-23): upstream exports JSON, controller, and types to the app
//!   source. The standard status is also read from the DB row, because a client can send `custom: 1` for a DocType
//!   that is standard.
//! - `has_web_view` (S-DOC-23): website cache and routes.
//! - DocType Layout rows (S-DOC-12): `sync_doctype_layouts` saves documents whose controller is not ported yet.
//! - an app module whose name a custom module uses (S-DOC-12): `rename_conflicting_custom_module`.
//! - S-DOC-08 and Server Scripts on other documents written after the DDL: Version, Custom Field `auto_repeat`,
//!   Document Follow, Permission Log.
//!
//! An import of app files (`in_import`) does not get here: `flags.ignore_validate` skips `validate`.

use crate::doctype_validate::{FieldRow, FieldsHost};
use crate::{DocState, guard, pyval};
use karat_core::{Ctx, Document, FrappeError, FrappeResult, Value};

fn on(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

/// D-4 S-DOC-23: a DocType whose save writes the app source.
fn export_not_implemented(name: &str) -> FrappeError {
    // STUB S-DOC-23: `export_doc`, `make_controller_template`, `set_base_class_for_controller`,
    // `export_types_to_controller`.
    FrappeError::not_implemented(format!("saving standard DocType {name} (developer_mode)"))
}

/// D-4 S-DOC-23: a DocType with `has_web_view`.
pub(super) fn web_view_not_implemented(name: &str) -> FrappeError {
    // STUB S-DOC-23: `website.utils.clear_cache` and `WebsiteGenerator` pages.
    FrappeError::not_implemented(format!("saving DocType {name} with has_web_view"))
}

/// There is a row that is (or will be) named `route`. Compared loosely, because `scrub_field_names` runs only after
/// this; without such a row `validate_website` answers with its own upstream error.
fn mentions_route(doc: &Document) -> bool {
    FieldsHost::rows(doc).iter().any(|r| {
        let values = FieldRow::values(r);
        ["fieldname", "label"].iter().any(|k| {
            values
                .get(*k)
                .map(pyval::cstr)
                .is_some_and(|v| v.to_lowercase().contains("route"))
        })
    })
}

/// The Custom Field row or field `auto_repeat` already exists (`make_repeatable`).
pub(super) async fn has_auto_repeat(
    ctx: &mut Ctx,
    st: &DocState,
    name: &str,
) -> FrappeResult<bool> {
    let in_doc = FieldsHost::rows(&st.doc).iter().any(|r| {
        FieldRow::values(r).get("fieldname").and_then(pyval::as_str) == Some("auto_repeat")
    });
    if in_doc {
        return Ok(true);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom Field` WHERE `fieldname` = 'auto_repeat' AND `dt` = ? LIMIT 1",
        &[Value::from(name)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// See the module documentation.
pub(super) async fn before_first_write(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let developer_mode = ctx.site.config.truthy("developer_mode");
    let standard = !on(&st.doc, "custom");
    let was_standard = st
        .doc_before_save
        .as_ref()
        .is_some_and(|d| !on(d, "custom"));
    if developer_mode && (standard || was_standard) {
        return Err(export_not_implemented(&name));
    }
    if standard && !ctx.flags.in_patch {
        // `check_developer_mode` rejects with 417 before the other steps.
        return Ok(());
    }
    if on(&st.doc, "has_web_view") && mentions_route(&st.doc) {
        return Err(web_view_not_implemented(&name));
    }
    super::check_doctype_layouts(ctx, &name).await?;
    let was_single = st
        .doc_before_save
        .as_ref()
        .is_none_or(|d| on(d, "issingle"));
    if on(&st.doc, "issingle") && was_single {
        // No DDL, so no commit midway (doctype.md J15): a D-4 afterwards undoes the whole transaction. A DocType
        // with a table that is changed to Single can still run the sequence and `MODIFY name`, because
        // `validate_autoincrement_autoname` reads `issingle` of the old meta.
        return Ok(());
    }
    if let Some(module) = st
        .doc
        .get("module")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
    {
        crate::module_def::reclaim_module_name_for_its_app(ctx, &module).await?;
    }
    writes_after_ddl(ctx, st, &name).await
}

/// Documents of other DocTypes written after the DDL commit. Role, Module Def, and Domain are not included: their
/// links are already validated, so `make_module_and_roles` creates nothing on the Desk path.
async fn writes_after_ddl(ctx: &mut Ctx, st: &DocState, name: &str) -> FrappeResult<()> {
    let mut doctypes = Vec::new();
    // `save_version`: its diff is known only after the save, so the condition is coarser (ADR 0003).
    if st.doc_before_save.is_some() && st.meta().truthy("track_changes") {
        doctypes.push("Version");
    }
    let auto_repeat = on(&st.doc, "allow_auto_repeat") && !has_auto_repeat(ctx, st, name).await?;
    if auto_repeat {
        doctypes.push(crate::custom::custom_field::DOCTYPE);
    }
    // A new DocType, and the Custom Field `auto_repeat` on an old DocType.
    if (st.is_new() || auto_repeat) && guard::follows_created_documents(ctx).await? {
        doctypes.push("Document Follow");
    }
    let mut logs = Vec::new();
    if on(&st.doc, "custom") || auto_repeat {
        logs.push(guard::PERMISSION_LOG);
    }
    guard::precheck_after_ddl(ctx, &doctypes, &logs).await
}
