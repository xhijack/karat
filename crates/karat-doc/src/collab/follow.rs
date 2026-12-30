//! `frappe/desk/form/document_follow.py` (M5 S14, FR-DESK-7): `_follow_document`, `_unfollow_document`,
//! `is_document_followed`. Used by the methods `update_follow`/`follow_document`/`unfollow_document`
//! (`karat-desk/src/timeline/follow.rs`), document insert (`follow_created_documents`, `model/document.py:insert`),
//! share (`frappe/share.py:add_docshare`), and assign (`frappe/desk/form/assign_to.py:_add`).
//!
//! The follow summary email (`send_document_follow_mails`, scheduler) needs Email Queue (M6) and is not here.

use crate::DocState;
use karat_core::{Ctx, Document, FrappeResult, MsgPrint, Value};
use karat_perm::check::{HasPerm, has_permission};

/// `frappe.model.log_types` (`model/__init__.py` 127-142).
pub const LOG_TYPES: [&str; 14] = [
    "Version",
    "Error Log",
    "Scheduled Job Log",
    "Event Sync Log",
    "Event Update Log",
    "Access Log",
    "View Log",
    "Activity Log",
    "Energy Point Log",
    "Notification Log",
    "Email Queue",
    "DocShare",
    "Document Follow",
    "Console Log",
];

/// DocTypes that are never followed (`document_follow.py:_follow_document` 39-49).
pub const NOT_FOLLOWED: [&str; 7] = [
    "Communication",
    "ToDo",
    "Email Unsubscribe",
    "File",
    "Comment",
    "Email Account",
    "Email Domain",
];

const DOCTYPE: &str = "Document Follow";

/// `frappe.toast(msg)` = `msgprint(msg, alert=True)` (`utils/messages.py:toast`).
fn toast(ctx: &mut Ctx, msg: impl Into<String>) -> FrappeResult<()> {
    ctx.msgprint(MsgPrint::new(msg).alert())
}

/// `is_document_followed(doctype, doc_name, user)` (`document_follow.py` 269-272): `frappe.db.exists("Document
/// Follow", {ref_doctype, ref_docname: str(doc_name), user})` (the Document Follow name or None).
pub async fn is_document_followed(
    ctx: &mut Ctx,
    doctype: &str,
    doc_name: &str,
    user: &str,
) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocument Follow` WHERE `ref_doctype` = ? AND `ref_docname` = ? AND `user` = ? LIMIT 1",
        &[
            Value::from(doctype),
            Value::from(doc_name),
            Value::from(user),
        ],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("name"))
        .map(crate::pyval::cstr))
}

/// `frappe.db.get_value("User", user, "document_follow_notify", ignore=True, cache=True)`.
async fn document_follow_notify(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `document_follow_notify` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("document_follow_notify"))
        .is_some_and(crate::pyval::truthy))
}

/// `_follow_document(doctype, doc_name, user)` (`document_follow.py` 28-79): `None` corresponds to `return False`,
/// `Some(doc)` to the newly saved Document Follow document. A toast (`msgprint alert`) in `_server_messages`
/// for DocTypes without `track_changes`, Administrator, and users with `document_follow_notify` 0.
pub async fn follow_document(
    ctx: &mut Ctx,
    doctype: &str,
    doc_name: &str,
    user: &str,
) -> FrappeResult<Option<Document>> {
    if NOT_FOLLOWED.contains(&doctype) || LOG_TYPES.contains(&doctype) {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.truthy("track_changes") {
        toast(ctx, "Can't follow since changes are not tracked.")?;
        return Ok(None);
    }
    if user == "Administrator" {
        toast(ctx, "Administrator can't follow")?;
        return Ok(None);
    }
    // `frappe.has_permission(doctype, "read", doc=doc_name, user=user)` (throw=False -> print_logs=False).
    let readable = has_permission(
        ctx,
        HasPerm::new(doctype, "read")
            .name(doc_name)
            .user(user)
            .quiet(),
    )
    .await?;
    if !readable {
        return Ok(None);
    }
    if !document_follow_notify(ctx, user).await? {
        toast(ctx, "Document follow is not enabled for this user.")?;
        return Ok(None);
    }
    if is_document_followed(ctx, doctype, doc_name, user)
        .await?
        .is_some()
    {
        return Ok(None);
    }
    if !has_permission(ctx, HasPerm::new(DOCTYPE, "create").user(user).quiet()).await? {
        return Ok(None);
    }
    // `frappe.new_doc("Document Follow")`, `doc.update(...)`, `doc.save(ignore_permissions=True)`.
    let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
    st.doc.set("ref_doctype", Value::from(doctype));
    st.doc.set("ref_docname", Value::from(doc_name));
    st.doc.set("user", Value::from(user));
    st.flags.ignore_permissions = true;
    // Recursion `insert` -> `follow_created_documents` -> `_follow_document` -> `insert`: boxed.
    Box::pin(crate::lifecycle::insert(ctx, &mut st)).await?;
    toast(ctx, format!("Following document {doc_name}"))?;
    Ok(Some(st.doc))
}

/// `_unfollow_document(doctype, doc_name, user)` (`document_follow.py` 87-100): delete the user's first Document
/// Follow (`frappe.delete_doc(..., force=True)`), toast `Un-following document {name}`; none -> False.
pub async fn unfollow_document(
    ctx: &mut Ctx,
    doctype: &str,
    doc_name: &str,
    user: &str,
) -> FrappeResult<bool> {
    // `frappe.get_all("Document Follow", filters=..., fields=["name"], limit=1)` (default order `creation desc`).
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocument Follow` WHERE `ref_doctype` = ? AND `ref_docname` = ? AND `user` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        &[
            Value::from(doctype),
            Value::from(doc_name),
            Value::from(user),
        ],
    )
    .await?;
    let Some(name) = rows
        .first()
        .and_then(|r| r.get("name"))
        .map(crate::pyval::cstr)
    else {
        return Ok(false);
    };
    // `frappe.delete_doc("Document Follow", name, force=True)` (`ignore_missing` defaults to True).
    let opts = crate::delete::DeleteOpts {
        force: true,
        ..crate::delete::DeleteOpts::default()
    };
    crate::delete::delete_doc(ctx, DOCTYPE, &Value::from(name.as_str()), &opts).await?;
    toast(ctx, format!("Un-following document {doc_name}"))?;
    Ok(true)
}

/// Field values of a new Document Follow (tests).
#[cfg(test)]
fn values(doctype: &str, doc_name: &str, user: &str) -> indexmap::IndexMap<String, Value> {
    let mut v = indexmap::IndexMap::new();
    v.insert("ref_doctype".to_owned(), Value::from(doctype));
    v.insert("ref_docname".to_owned(), Value::from(doc_name));
    v.insert("user".to_owned(), Value::from(user));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_types_and_unfollowed_doctypes() {
        for dt in [
            "ToDo",
            "Comment",
            "File",
            "DocShare",
            "Document Follow",
            "Version",
        ] {
            assert!(
                NOT_FOLLOWED.contains(&dt) || LOG_TYPES.contains(&dt),
                "{dt}"
            );
        }
        assert!(!LOG_TYPES.contains(&"KT Simple"));
        assert_eq!(values("KT Simple", "x", "u").len(), 3);
    }
}
