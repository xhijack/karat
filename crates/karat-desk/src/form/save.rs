//! `frappe/desk/form/save.py` (FR-DESK-3, FR-DOC-9, document.md §2.5, lifecycle.md 2.19): `savedocs` (action
//! `Save`/`Submit`/`Update`/`Cancel`), `cancel`, `discard`, `send_updated_docs`, `set_local_name`.

use crate::client_write;
use crate::form::docinfo::{self, CommentHtml};
use crate::form::load;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_doc::shadow::{self, Path};
use karat_doc::{AsDict, DocState, child, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// `str | int`.
const STR_INT: ParamType = ParamType::Union(&[Atom::Str, Atom::Int]);

/// Document from a client dict for the `Cancel` action: `frappe.get_doc(dict)` is only constructed (a client key that
/// shadows a construction method is still a `TypeError`, [`shadow::CANCEL`]), then replaced by
/// `frappe.get_doc(doc.doctype, doc.name)`.
async fn cancel_target(ctx: &mut Ctx, data: Map<String, Json>) -> FrappeResult<DocState> {
    let doctype = match data.get("doctype") {
        None => {
            return Err(FrappeError::new(
                ExcType::ValueError,
                "\"doctype\" is a required key",
            ));
        }
        Some(Json::String(s)) if !s.is_empty() => s.clone(),
        Some(other) => return Err(karat_doc::non_str_doctype(ctx, other).await),
    };
    client_write::check_controller(ctx, &doctype).await?;
    let values = data
        .iter()
        .map(|(k, v)| (k.clone(), pyval::from_json(v)))
        .collect();
    let mut built = DocState::from_values(ctx, &doctype, values).await?;
    built.from_client = true;
    built.shadow_path = Some(Path::Cancel);
    shadow::reach(&built, "get_valid_columns")?;
    let name = built.doc.get("name").map_or(Json::Null, Value::to_json);
    let doctype = Json::String(built.doc.doctype.clone());
    client_write::get_doc2(ctx, &doctype, &name).await
}

/// `set_local_name(doc)`: the parent and every child row (if the parent or that row is `__islocal`) get `localname =
/// name` and `name = None`, then `__newname` becomes `name`.
fn set_local_name(st: &mut DocState) {
    let parent_local = st.is_new();
    if parent_local {
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        st.doc.set("localname", name);
        st.doc.set("name", Value::Null);
    }
    for row in st.doc.children.values_mut().flatten() {
        if parent_local || child::is_new(row) {
            let name = row.get("name").cloned().unwrap_or(Value::Null);
            row.set("localname", name);
            row.set("name", Value::Null);
        }
    }
    if let Some(newname) = st
        .doc
        .get("__newname")
        .filter(|v| pyval::truthy(v))
        .cloned()
    {
        st.doc.set("name", newname);
    }
}

/// `doc.meta.queue_in_background and not is_scheduler_inactive()`: submit/cancel is enqueued through Submission Queue
/// ([`karat_doc::submission_queue::queue_submission`], M5 S20).
fn queued_in_background(ctx: &Ctx, st: &DocState) -> bool {
    st.meta().truthy("queue_in_background") && !crate::misc::scheduler::is_scheduler_inactive(ctx)
}

/// Saves that can commit in the middle of the request before `send_updated_docs`: an existing User (commit points
/// `logout_user`/`_update_password`/`clear_sessions`, `karat_doc::user::side_writes`); a DocType, except one that is
/// sent as a Single and is new or already stored as a Single; a Custom Field; and a Workflow (new state field). The
/// last three commit through `frappe.db.updatedb` (M6-D12). Other documents are rolled back completely if docinfo falls
/// to D-4, so their error order stays as upstream.
async fn commits_mid_save(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    Ok(match st.doc.doctype.as_str() {
        "User" => !st.is_new(),
        "DocType" if !st.doc.get("issingle").is_some_and(pyval::truthy) => true,
        "DocType" => !st.is_new() && stored_with_table(ctx, st).await?,
        "Custom Field" | "Workflow" => true,
        _ => false,
    })
}

/// DocType `st` is stored not as a Single: `validate_autoincrement_autoname` reads `issingle` of the old meta, so a
/// save that changes it into a Single can still run the sequence and `MODIFY name`.
async fn stored_with_table(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `issingle` FROM `tabDocType` WHERE `name` = ?",
        &[Value::Str(name)],
    )
    .await?;
    Ok(rows
        .first()
        .is_some_and(|r| !r.get("issingle").is_some_and(pyval::truthy)))
}

/// Docinfo precheck on the final name of the document: old Comments with the same name still exist after their DocType
/// is deleted. The name of a new Custom Field is set by its controller; without a name that can be known there is no
/// Comment that could match yet. The result is for [`send_updated_docs`].
async fn precheck_docinfo(ctx: &mut Ctx, st: &DocState) -> FrappeResult<CommentHtml> {
    if !st.is_new() {
        return docinfo::get_docinfo_d4_precheck(ctx, &st.doc).await;
    }
    let mut doc = st.doc.clone();
    let name = if doc.doctype == "Custom Field" {
        karat_doc::custom::custom_field::planned_name(&doc)
    } else {
        // `naming.validate_name`: `name.strip()`.
        doc.get("name").map(|n| pyval::cstr(n).trim().to_owned())
    };
    doc.set("name", name.map_or(Value::Null, Value::Str));
    docinfo::get_docinfo_d4_precheck(ctx, &doc).await
}

/// `send_updated_docs(doc)`: docinfo (goes into the response first), `apply_fieldlevel_read_permissions`, `as_dict()`
/// with nulls, and `localname` if that attribute exists. `comments`: the result of [`precheck_docinfo`], or empty.
async fn send_updated_docs(
    ctx: &mut Ctx,
    st: &mut DocState,
    comments: CommentHtml,
) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    let info = docinfo::get_docinfo(ctx, &st.doc, &meta, comments).await?;
    ctx.set_response("docinfo", info);
    let masked = karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut st.doc).await?;
    shadow::reach(st, "as_dict")?;
    let mut d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default())?;
    load::restore_masked(&mut d, &st.doc, &masked);
    if let Some(localname) = st.doc.get("localname") {
        d.insert("localname".into(), localname.to_json());
    }
    load::push_doc(ctx, Json::Object(d));
    Ok(())
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def savedocs(doc: str, action: str)`.
fn savedocs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doc_text = args.str("doc").unwrap_or_default().to_owned();
        let action = args.str("action").unwrap_or_default().to_owned();
        let parsed = karat_meta::user_settings::json_loads_stdlib(&doc_text)?;
        // `frappe.get_doc(json.loads(doc))`; the `Cancel` action loads it again from the DB.
        let mut st = match parsed {
            Json::Object(m) if action == "Cancel" => cancel_target(ctx, m).await?,
            Json::Object(m) => client_write::doc_from_dict(ctx, m).await?,
            Json::String(_) => client_write::get_doc2(ctx, &parsed, &Json::Null).await?,
            _ => return Err(client_write::first_arg_error()),
        };
        // capture_doc(doc, action): telemetry, no effect.
        if st.is_new() {
            let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
            let Some(text) = pyval::as_str(&name).map(str::to_owned) else {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'startswith'",
                        pyval::py_type_name(&name)
                    ),
                ));
            };
            let prefix = format!("new-{}", st.doc.doctype.to_lowercase().replace(' ', "-"));
            if text.starts_with(&prefix) {
                st.doc.set("__temporary_name", Value::Str(text));
            }
        }
        // `child.__temporary_name = child.name`: an attribute outside `as_dict`, without a visible effect.
        set_local_name(&mut st);
        let docstatus = match action.as_str() {
            "Save" => 0,
            "Submit" | "Update" => 1,
            "Cancel" => 2,
            other => {
                return Err(FrappeError::new(ExcType::KeyError, format!("'{other}'")));
            }
        };
        if st.from_client {
            st.shadow_path = Some(shadow::path_for_action(&st, &action));
        }
        // `doc.save()`, or `doc.submit()`/`doc.cancel()` (+3 frames) for the limit of the email parser (L1b-31).
        st.email_frames = st.email_frames_for(docstatus != 0);
        st.doc.set("docstatus", Value::Int(docstatus));
        let mut comments = CommentHtml::default();
        if commits_mid_save(ctx, &st).await? {
            // The rule of ADR 0003 K-M5-52/K-M5-70 (sweep of the general User save path, K-M5-84; DDL M6-D12): such a
            // save can commit in the middle, while the `send_updated_docs` -> `get_docinfo` after it can fall to D-4
            // S-DESK-09/S-DOC-10. The same pure condition as in `getdoc` for Error Log is checked before the save.
            comments = precheck_docinfo(ctx, &st).await?;
        }
        if docstatus == 1 {
            if action == "Submit" && queued_in_background(ctx, &st) {
                // `queue_submission(doc, action); return`: without `run_onload`, `send_updated_docs`, or the alert
                // "Submitted".
                karat_doc::submission_queue::queue_submission(ctx, &st.doc, &action, true).await?;
                return Ok(None);
            }
            lifecycle::submit(ctx, &mut st).await?;
        } else {
            lifecycle::save(ctx, &mut st).await?;
        }

        shadow::reach(&st, "onload")?;
        // `run_onload(doc)` (`desk/form/load.py` 413-415): `__onload = _dict()`, then `doc.run_method("onload")` (e.g.
        // `User.onload` -> `__onload.all_modules`, read by `module_editor.js` after a save; K-M5-8, K-M5-43). A DocType
        // that gets here has already passed the save guard (`guard::check_save`), so the D-4 S-DOC-12 of `onload` is
        // only for `Ported`/`Internal` controllers that do not claim `onload` although the core manifest records it
        // (none in the built-in registry at the time of K-M5-43).
        load::run_onload_dispatch(ctx, &mut st).await?;
        send_updated_docs(ctx, &mut st, comments).await?;
        // add_data_to_monitor: the monitor is not active (S-HTTP-13).
        let submitted = st.doc.get("docstatus").and_then(Value::as_i64) == Some(1);
        let message = if submitted { "Submitted" } else { "Saved" };
        ctx.msgprint(MsgPrint::new(message).indicator("green").alert())?;
        Ok(None)
    })
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def cancel(doctype: str | None = None, name: str | int | None = None,
/// workflow_state_fieldname: str | None = None, workflow_state: str | None = None)`. `workflow_state` is only used if
/// `workflow_state_fieldname` is the state field of the active Workflow; its permission is checked by
/// `lifecycle::cancel` (DEV-95).
fn cancel<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.get("doctype").cloned().unwrap_or(Json::Null);
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let mut st = client_write::get_doc2(ctx, &doctype, &name).await?;
        let text = |k: &str| args.str(k).filter(|s| !s.is_empty());
        if let (Some(field), Some(state)) =
            (text("workflow_state_fieldname"), text("workflow_state"))
            && let Some(wf) = karat_doc::workflow::active(ctx, &st.doc.doctype).await?
            && wf.state_field == field
        {
            st.doc.set(field, state);
        }
        if queued_in_background(ctx, &st) {
            karat_doc::submission_queue::queue_submission(ctx, &st.doc, "Cancel", true).await?;
            return Ok(None);
        }
        lifecycle::cancel(ctx, &mut st).await?;
        send_updated_docs(ctx, &mut st, CommentHtml::default()).await?;
        ctx.msgprint(MsgPrint::new("Cancelled").indicator("red").alert())?;
        Ok(None)
    })
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def discard(doctype: str, name: str | int)`.
fn discard<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.get("doctype").cloned().unwrap_or(Json::Null);
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let mut st = client_write::get_doc2(ctx, &doctype, &name).await?;
        lifecycle::discard(ctx, &mut st).await?;
        send_updated_docs(ctx, &mut st, CommentHtml::default()).await?;
        ctx.msgprint(MsgPrint::new("Discarded").indicator("red").alert())?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.form.save.savedocs", savedocs)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::required("doc", ParamType::Str),
                Param::required("action", ParamType::Str),
            ]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.form.save.cancel", cancel)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::optional("doctype", ParamType::Str),
                Param::optional("name", STR_INT),
                Param::optional("workflow_state_fieldname", ParamType::Str),
                Param::optional("workflow_state", ParamType::Str),
            ]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.form.save.discard", discard)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", STR_INT),
            ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::{DocMeta, Document};
    use karat_doc::Metas;

    fn row(name: &str, local: bool) -> Document {
        let mut r = Document::new("KT Ref Doc Item");
        r.set("name", Value::Str(name.into()));
        if local {
            r.set("__islocal", Value::Int(1));
        }
        r
    }

    fn state(local: bool, rows: Vec<Document>) -> DocState {
        let mut doc = Document::new("KT Ref Doc");
        doc.set("name", Value::Str("new-kt-ref-doc-1".into()));
        if local {
            doc.set("__islocal", Value::Int(1));
        }
        doc.children.insert("items".into(), rows);
        DocState::from_loaded(doc, Metas::single(DocMeta::new("KT Ref Doc")))
    }

    fn names(doc: &Document) -> (Option<Value>, Option<Value>) {
        (doc.get("name").cloned(), doc.get("localname").cloned())
    }

    /// `set_local_name`: an `__islocal` parent -> the parent and all rows get `localname`, `name` None.
    #[test]
    fn set_local_name_new_parent() {
        let mut st = state(
            true,
            vec![row("new-kt-ref-doc-item-1", true), row("abc", false)],
        );
        set_local_name(&mut st);
        assert_eq!(
            names(&st.doc),
            (
                Some(Value::Null),
                Some(Value::Str("new-kt-ref-doc-1".into()))
            )
        );
        let rows = &st.doc.children["items"];
        assert_eq!(
            names(&rows[0]),
            (
                Some(Value::Null),
                Some(Value::Str("new-kt-ref-doc-item-1".into()))
            )
        );
        // A row without `__islocal` is still included because its parent is new (`doc.get("__islocal") or d.get(...)`).
        assert_eq!(
            names(&rows[1]),
            (Some(Value::Null), Some(Value::Str("abc".into())))
        );
    }

    /// Stored parent: only the names of `__islocal` rows are cleared (hash name at update,
    /// `write/child/savedocs_rows` step 2); the parent has no `localname`.
    #[test]
    fn set_local_name_only_new_rows() {
        let mut st = state(
            false,
            vec![row("new-kt-ref-doc-item-2", true), row("abc", false)],
        );
        set_local_name(&mut st);
        assert_eq!(
            names(&st.doc),
            (Some(Value::Str("new-kt-ref-doc-1".into())), None)
        );
        let rows = &st.doc.children["items"];
        assert_eq!(
            names(&rows[0]),
            (
                Some(Value::Null),
                Some(Value::Str("new-kt-ref-doc-item-2".into()))
            )
        );
        assert_eq!(names(&rows[1]), (Some(Value::Str("abc".into())), None));
    }

    /// A truthy `__newname` becomes `name` after `localname` is set; a falsy one is ignored.
    #[test]
    fn set_local_name_newname() {
        let mut st = state(true, vec![]);
        st.doc.set("__newname", Value::Str("nama-pilihan".into()));
        set_local_name(&mut st);
        assert_eq!(
            names(&st.doc),
            (
                Some(Value::Str("nama-pilihan".into())),
                Some(Value::Str("new-kt-ref-doc-1".into()))
            )
        );
        let mut st = state(true, vec![]);
        st.doc.set("__newname", Value::Str(String::new()));
        set_local_name(&mut st);
        assert_eq!(st.doc.get("name"), Some(&Value::Null));
    }

    #[test]
    fn python_type_names() {
        assert_eq!(pyval::py_type_name(&Value::Null), "NoneType");
        assert_eq!(pyval::py_type_name(&Value::Int(1)), "int");
        assert_eq!(
            pyval::py_type_name(&Value::Json(serde_json::json!(true))),
            "bool"
        );
    }
}
