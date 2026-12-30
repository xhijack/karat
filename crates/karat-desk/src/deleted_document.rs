//! Restore of deleted documents (M6 s33, K-M6-115): `frappe/core/doctype/deleted_document/deleted_document.py:restore`
//! and `bulk_restore`. The copy is written by `karat_doc::delete::add_to_deleted_document`.

use crate::bulk::publish_progress;
use crate::client_write::{doc_from_dict, get_doc2};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::dbutil::{self, SetOpts};
use karat_db::query::py;
use karat_doc::{DocState, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use karat_perm::roles::only_for;
use serde_json::{Value as Json, json};

const MODULE: &str = "frappe.core.doctype.deleted_document.deleted_document";
const DOCTYPE: &str = "Deleted Document";

/// `str | list[str]`.
const STR_LIST_STR: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]);

fn text(doc: &Document, field: &str) -> String {
    doc.get(field).map(pyval::cstr).unwrap_or_default()
}

/// `frappe.db.set_value(doctype, name, values, update_modified=False)`.
async fn set_columns(
    ctx: &mut Ctx,
    st: &DocState,
    values: Vec<(String, Value)>,
) -> FrappeResult<()> {
    let name = st.doc.get("name").map_or(Json::Null, Value::to_json);
    let site = ctx.site.clone();
    let mut log = Vec::new();
    let res = dbutil::set_value(
        &mut CtxEnv::new(ctx),
        &site,
        &st.doc.doctype,
        Some(&name),
        &values,
        &SetOpts {
            update_modified: false,
            ..SetOpts::default()
        },
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    res.map_err(FrappeError::from)
}

/// `restore(name, alert)`: the document is inserted again as a new document, then its original owner and time are
/// restored.
async fn restore_one(ctx: &mut Ctx, name: &Json, alert: bool) -> FrappeResult<()> {
    only_for(ctx, &["System Manager"], false).await?;
    let mut deleted = get_doc2(ctx, &json!(DOCTYPE), name).await?;
    if deleted.doc.get("restored").is_some_and(pyval::truthy) {
        let msg = format!("Document {} Already Restored", py::str_of(name));
        return Err(ctx.throw(ExcType::DocumentAlreadyRestored, msg));
    }
    let data = karat_meta::user_settings::json_loads_stdlib(&text(&deleted.doc, "data"))?;
    let Json::Object(data) = data else {
        return Err(FrappeError::new(
            ExcType::ValueError,
            "First non keyword argument must be a string or dict",
        ));
    };
    let mut st = doc_from_dict(ctx, data).await?;
    let doctype = st.doc.doctype.clone();
    if !karat_perm::has_permission(ctx, HasPerm::new(&doctype, "create").quiet()).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            format!("You do not have permission to create or restore documents of type {doctype}."),
        ));
    }
    let read = HasPerm::new(&doctype, "read").doc(&st.doc).quiet();
    if !karat_perm::has_permission(ctx, read).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You do not have permission to restore this document.",
        ));
    }
    let original = ["owner", "creation", "modified", "modified_by"]
        .map(|f| (f.to_owned(), st.doc.get(f).cloned().unwrap_or(Value::Null)));
    match lifecycle::insert(ctx, &mut st).await {
        Ok(()) => {}
        // A cancelled document comes back as a draft. `check_if_latest` rejects the status, before anything is written.
        Err(mut e) if e.exc == ExcType::DocstatusTransitionError => {
            ctx.absorb_pending_message(&mut e);
            ctx.msgprint(MsgPrint::new("Cancelled Document restored as Draft"))?;
            st.doc.set("docstatus", Value::Int(0));
            clear_workflow_state(ctx, &mut st).await?;
            lifecycle::insert(ctx, &mut st).await?;
        }
        Err(e) => return Err(e),
    }
    set_columns(ctx, &st, original.into()).await?;
    let new_name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let note = format!(
        "restored {} as {}",
        text(&deleted.doc, "deleted_name"),
        pyval::cstr(&new_name)
    );
    karat_doc::comment::add_comment(ctx, &doctype, &new_name, "Edit", Some(&note), None, None)
        .await?;
    // `deleted.db_update()`: only these two columns change.
    let done = vec![
        ("new_name".to_owned(), new_name),
        ("restored".to_owned(), Value::Int(1)),
    ];
    for (field, value) in &done {
        deleted.doc.set(field.as_str(), value.clone());
    }
    set_columns(ctx, &deleted, done).await?;
    if alert {
        ctx.msgprint(MsgPrint::new("Document Restored"))?;
    }
    Ok(())
}

/// An active Workflow sets its own initial state: the old state is cleared.
async fn clear_workflow_state(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let doctype = Value::from(st.doc.doctype.as_str());
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `workflow_state_field` FROM `tabWorkflow` WHERE `document_type` = ? AND `is_active` = 1 LIMIT 1",
        &[doctype],
    )
    .await?;
    let field = rows
        .first()
        .and_then(|r| r.get("workflow_state_field"))
        .map(pyval::cstr)
        .unwrap_or_default();
    if st.doc.get(&field).is_some_and(pyval::truthy) {
        st.doc.set(field, Value::Null);
    }
    Ok(())
}

/// `@frappe.whitelist() def restore(name: str | int, alert: bool = True)`.
fn restore<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let alert = args.get("alert").is_none() || args.truthy("alert");
        restore_one(ctx, &name, alert).await?;
        Ok(None)
    })
}

/// `@frappe.whitelist() def bulk_restore(docnames: str | list[str])`: a commit per document.
fn bulk_restore<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_for(ctx, &["System Manager"], false).await?;
        let names = karat_core::json::parse_json(args.get("docnames").unwrap_or(&Json::Null))?;
        let names =
            py::iterate(&names).map_err(|e| FrappeError::new(ExcType::TypeError, e.message))?;
        let (mut restored, mut invalid, mut failed) = (Vec::new(), Vec::new(), Vec::new());
        for (i, name) in names.iter().enumerate() {
            let percent = (i + 1) as f64 * 100.0 / names.len() as f64;
            publish_progress(ctx, percent, "Restoring Deleted Document", name, None).await;
            let mut res = restore_one(ctx, name, false).await;
            if res.is_ok() {
                res = ctx.db.commit_and_chain().await.map_err(FrappeError::from);
            }
            let Err(mut e) = res else {
                ctx.flush_after_commit().await;
                restored.push(name.clone());
                continue;
            };
            ctx.absorb_pending_message(&mut e);
            if e.exc == ExcType::DocumentAlreadyRestored {
                ctx.clear_last_message();
                invalid.push(name.clone());
                continue;
            }
            ctx.db
                .rollback_and_chain()
                .await
                .map_err(FrappeError::from)?;
            if e.exc == ExcType::NotImplementedError {
                return Err(e);
            }
            ctx.clear_last_message();
            failed.push(name.clone());
        }
        Ok(Some(
            json!({"restored": restored, "invalid": invalid, "failed": failed}),
        ))
    })
}

/// Register the Deleted Document methods.
pub fn register(reg: &mut Registry) {
    let m = |f: &str, h| MethodSpec::new(&format!("{MODULE}.{f}"), h);
    reg.method(m("restore", restore).params(&[
        Param::required("name", ParamType::StrOrInt),
        Param::with_default("alert", ParamType::Bool),
    ]));
    reg.method(
        m("bulk_restore", bulk_restore).params(&[Param::required("docnames", STR_LIST_STR)]),
    );
}
