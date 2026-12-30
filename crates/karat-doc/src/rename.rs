//! Renaming a document (`frappe/model/rename_doc.py`, v16.63.1), narrow, for Workspace pages (M6 s35, K-M6-115).
//!
//! [`rename_doc`] holds the general steps of `rename_doc(..., force=True, ignore_permissions=True)` without `merge` and
//! without the branches for DocTypes with numeric names, Single, or DocType itself. `frappe.client.rename_doc` and
//! `update_document_title` stay D-4 (S-HTTP-02, M7): the general rename will replace this function.

use crate::controller::Event;
use crate::validate::bold;
use crate::{DocState, backlinks, comment, dispatch, lifecycle, load, naming, workspace};
use karat_core::jobs::EnqueueRequest;
use karat_core::messages::MsgPrint;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::json;

/// `rename_doc(doctype, old, new, force=True, ignore_permissions=True)`.
pub async fn rename_doc(ctx: &mut Ctx, doctype: &str, old: &str, new: &str) -> FrappeResult<()> {
    if doctype != workspace::DOCTYPE {
        // STUB S-HTTP-02: general rename.
        return Err(FrappeError::not_implemented(format!("renaming {doctype}")));
    }
    let Some(found) = load::get_doc(ctx, doctype, old, false).await? else {
        return Err(load::not_found(ctx, doctype, old));
    };
    // `before_rename` may change the new name; no Workspace hook does that.
    let mut st = DocState::from_loaded(found.doc, found.metas);
    dispatch::run_method(ctx, &mut st, Event::BeforeRename).await?;
    let meta = st.metas.parent.clone();
    let new = validate_rename(ctx, doctype, old, new).await?;
    let (from, to) = (Value::from(old), Value::from(new.as_str()));

    // `rename_parent_and_child`.
    let table = table_of(doctype);
    set(
        ctx,
        &format!("UPDATE {table} SET `name` = ? WHERE `name` = ?"),
        &[&to, &from],
    )
    .await?;
    if let Some(field) = meta
        .get_str("autoname")
        .and_then(|a| a.strip_prefix("field:"))
        .and_then(|f| f.split(':').next())
    {
        let column = karat_db::schema::validate_column_name(field)?;
        let sql = format!("UPDATE {table} SET `{column}` = ? WHERE `name` = ?");
        set(ctx, &sql, &[&to, &to]).await?;
    }
    for child in meta.table_fields(true).iter().filter_map(|df| df.options()) {
        let table = table_of(child);
        let sql =
            format!("UPDATE {table} SET `parent` = ? WHERE `parent` = ? AND `parenttype` = ?");
        set(ctx, &sql, &[&to, &from, &Value::from(doctype)]).await?;
    }
    update_link_field_values(ctx, doctype, old, &new).await?;
    rename_dynamic_links(ctx, doctype, old, &new).await?;
    // `update_user_settings`: the search `data LIKE <old name>` without wildcards never matches the stored JSON, so
    // only its sync is left.
    karat_meta::user_settings::sync_user_settings(ctx).await?;
    for sql in [
        "UPDATE `tabFile` SET `attached_to_name` = ? WHERE `attached_to_name` = ? AND `attached_to_doctype` = ?",
        "UPDATE `tabVersion` SET `docname` = ? WHERE `docname` = ? AND `ref_doctype` = ?",
    ] {
        set(ctx, sql, &[&to, &from, &Value::from(doctype)]).await?;
    }

    let Some(found) = load::get_doc(ctx, doctype, &new, false).await? else {
        return Err(load::not_found(ctx, doctype, &new));
    };
    let mut st = DocState::from_loaded(found.doc, found.metas);
    dispatch::run_method(ctx, &mut st, Event::AfterRename).await?;
    // `rename_password`.
    set(
        ctx,
        "UPDATE `__Auth` SET `name` = ? WHERE `name` = ? AND `doctype` = ?",
        &[&to, &from, &Value::from(doctype)],
    )
    .await?;
    let edit = format!("renamed from {} to {}", bold(old), bold(&new));
    comment::add_comment(ctx, doctype, &to, "Edit", Some(&edit), None, None).await?;
    // `new_doc.clear_cache()`, then `frappe.clear_cache()`.
    crate::custom::clear_cache_for(ctx, None).await?;
    let mut job = EnqueueRequest::new(crate::custom::customize_form::REBUILD_FOR_DOCTYPE);
    job.kwargs.insert("doctype".into(), json!(doctype));
    ctx.enqueue(job).await?;
    let done = format!("Document renamed from {} to {}", bold(old), bold(&new));
    ctx.msgprint(MsgPrint::new(done).alert().indicator("green"))?;
    let msg = RealtimeMsg::new(
        "doc_rename",
        json!({"doctype": doctype, "old": old, "new": new}),
    )
    .doc(doctype, old);
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    Ok(())
}

fn table_of(doctype: &str) -> String {
    karat_db::quote_ident(&karat_db::table_name(doctype))
}

async fn set(ctx: &mut Ctx, sql: &str, params: &[&Value]) -> FrappeResult<()> {
    let params: Vec<Value> = params.iter().map(|v| (*v).clone()).collect();
    karat_db::execute(&mut ctx.db, sql, &params).await?;
    Ok(())
}

/// `validate_rename`: the row with the new name is locked until the transaction ends.
async fn validate_rename(
    ctx: &mut Ctx,
    doctype: &str,
    old: &str,
    new: &str,
) -> FrappeResult<String> {
    let table = table_of(doctype);
    let sql = format!("SELECT `name` FROM {table} WHERE `name` = ? FOR UPDATE");
    let taken = karat_db::sql(&mut ctx.db, &sql, &[Value::from(new)]).await?;
    let taken = taken
        .first()
        .and_then(|r| r.get("name").map(crate::pyval::cstr));
    if old == new {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "No changes made because old and new name are the same.",
        ));
    }
    // Names that differ only in letter case or accents are the same row.
    if taken.as_deref() == Some(new) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("Another {doctype} with name {new} exists, select another name"),
        ));
    }
    naming::validate_name(doctype, false, &Value::from(new))
}

/// `update_link_field_values(link_fields, old, new, doctype)`.
async fn update_link_field_values(
    ctx: &mut Ctx,
    doctype: &str,
    old: &str,
    new: &str,
) -> FrappeResult<()> {
    let (from, to) = (Value::from(old), Value::from(new));
    for link in backlinks::get_link_fields(ctx, doctype).await?.iter() {
        if link.issingle {
            let Some(found) = load::get_doc(ctx, &link.parent, &link.parent, false).await? else {
                continue;
            };
            let mut st = DocState::from_loaded(found.doc, found.metas);
            if st.doc.get(&link.fieldname) != Some(&from) {
                continue;
            }
            st.doc.set(&link.fieldname, to.clone());
            st.flags.ignore_mandatory = true;
            st.flags.ignore_links = true;
            st.flags.ignore_permissions = true;
            Box::pin(lifecycle::save(ctx, &mut st)).await?;
            continue;
        }
        let table = table_of(&link.parent);
        let column = karat_db::schema::validate_column_name(&link.fieldname)?;
        let sql = format!("UPDATE {table} SET `{column}` = ? WHERE `{column}` = ?");
        set(ctx, &sql, &[&to, &from]).await?;
    }
    Ok(())
}

/// `rename_dynamic_links(doctype, old, new)`.
async fn rename_dynamic_links(
    ctx: &mut Ctx,
    doctype: &str,
    old: &str,
    new: &str,
) -> FrappeResult<()> {
    let map = backlinks::get_dynamic_link_map(ctx).await?;
    let (from, to) = (Value::from(old), Value::from(new));
    for link in map.0.get(doctype).into_iter().flatten() {
        let meta = karat_meta::get_meta(ctx, &link.parent).await?;
        if meta.is_virtual() {
            continue;
        }
        if meta.issingle() {
            let single = load::singles_dict(ctx, &link.parent, false).await?;
            let text = |f: &str| single.get(f).map(crate::pyval::cstr);
            if text(&link.options).as_deref() == Some(doctype)
                && text(&link.fieldname).as_deref() == Some(old)
            {
                set(
                    ctx,
                    "UPDATE `tabSingles` SET `value` = ? WHERE `field` = ? AND `doctype` = ? AND `value` = ?",
                    &[
                        &to,
                        &Value::from(link.fieldname.as_str()),
                        &Value::from(link.parent.as_str()),
                        &from,
                    ],
                )
                .await?;
            }
            continue;
        }
        let table = table_of(&link.parent);
        let field = karat_db::schema::validate_column_name(&link.fieldname)?;
        let options = karat_db::schema::validate_column_name(&link.options)?;
        let sql =
            format!("UPDATE {table} SET `{field}` = ? WHERE `{options}` = ? AND `{field}` = ?");
        set(ctx, &sql, &[&to, &Value::from(doctype), &from]).await?;
    }
    Ok(())
}
