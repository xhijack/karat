//! `frappe/desk/form/save.py` (FR-DESK-3, FR-DOC-9, document.md §2.5, lifecycle.md 2.19): `savedocs` (action
//! `Save`/`Submit`/`Update`/`Cancel`), `cancel`, `discard`, `send_updated_docs`, `set_local_name`.

use crate::client_write;
use crate::form::{docinfo, load};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_doc::shadow::{self, Path};
use karat_doc::{AsDict, DocState, child, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// `str | int`.
const STR_INT: ParamType = ParamType::Union(&[Atom::Str, Atom::Int]);

/// Dokumen dari dict klien untuk action `Cancel`: `frappe.get_doc(dict)` hanya dibangun (key klien yang menutupi
/// method konstruksi tetap `TypeError`, [`shadow::CANCEL`]), lalu diganti `frappe.get_doc(doc.doctype, doc.name)`.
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

/// `set_local_name(doc)`: induk dan setiap baris child (bila induk atau baris itu `__islocal`) mendapat `localname =
/// name` dan `name = None`, lalu `__newname` menjadi `name`.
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

/// `doc.meta.queue_in_background and not is_scheduler_inactive()`: submit/cancel diantre lewat Submission Queue
/// ([`karat_doc::submission_queue::queue_submission`], M5 S20).
fn queued_in_background(ctx: &Ctx, st: &DocState) -> bool {
    st.meta().truthy("queue_in_background") && !crate::misc::scheduler::is_scheduler_inactive(ctx)
}

/// Simpan yang bisa meng-commit di tengah request sebelum `send_updated_docs`: User yang sudah ada (titik commit
/// `logout_user`/`_update_password`/`clear_sessions`, `karat_doc::user::side_writes`). DocType tanpa commit tengah
/// di-rollback utuh bila docinfo jatuh ke D-4, jadi urutan galatnya tetap seperti upstream; jalur DDL (DocType dan
/// kustomisasi) di luar sapuan K-M5-84 dicatat di `docs/m5/handoff-g4fixu.md` bagian gelombang 5b.
fn commits_mid_save(st: &DocState) -> bool {
    st.doc.doctype == "User" && !st.is_new()
}

/// `send_updated_docs(doc)`: docinfo (masuk respons lebih dulu), `apply_fieldlevel_read_permissions`, `as_dict()`
/// dengan null, dan `localname` bila atribut itu ada.
async fn send_updated_docs(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    let info = docinfo::get_docinfo(ctx, &st.doc, &meta).await?;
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
        // `frappe.get_doc(json.loads(doc))`; action `Cancel` memuat ulang dari DB.
        let mut st = match parsed {
            Json::Object(m) if action == "Cancel" => cancel_target(ctx, m).await?,
            Json::Object(m) => client_write::doc_from_dict(ctx, m).await?,
            Json::String(_) => client_write::get_doc2(ctx, &parsed, &Json::Null).await?,
            _ => return Err(client_write::first_arg_error()),
        };
        // capture_doc(doc, action): telemetri, tanpa efek.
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
        // `child.__temporary_name = child.name`: atribut di luar `as_dict`, tanpa efek yang terlihat.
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
        // `doc.save()`, atau `doc.submit()`/`doc.cancel()` (+3 frame) untuk batas parser email (L1b-31).
        st.email_frames = st.email_frames_for(docstatus != 0);
        st.doc.set("docstatus", Value::Int(docstatus));
        if commits_mid_save(&st) {
            // Aturan ADR 0003 K-M5-52/K-M5-70 (sapuan jalur simpan User umum, K-M5-84): simpan User yang sudah ada bisa
            // meng-commit di tengah (`check_enable_disable` -> `logout_user`, `_update_password`, `clear_sessions`),
            // sedangkan `send_updated_docs` -> `get_docinfo` sesudahnya bisa jatuh ke D-4 S-DESK-09/S-DOC-10. Syarat
            // murni yang sama dengan `getdoc` Error Log diperiksa sebelum simpan.
            docinfo::get_docinfo_d4_precheck(ctx, &st.doc).await?;
        }
        if docstatus == 1 {
            if action == "Submit" && queued_in_background(ctx, &st) {
                // `queue_submission(doc, action); return`: tanpa `run_onload`, `send_updated_docs`, maupun alert
                // "Submitted".
                karat_doc::submission_queue::queue_submission(ctx, &st.doc, &action, true).await?;
                return Ok(None);
            }
            lifecycle::submit(ctx, &mut st).await?;
        } else {
            lifecycle::save(ctx, &mut st).await?;
        }

        shadow::reach(&st, "onload")?;
        // `run_onload(doc)` (`desk/form/load.py` 413-415): `__onload = _dict()` lalu `doc.run_method("onload")`
        // (mis. `User.onload` -> `__onload.all_modules`, dibaca `module_editor.js` sesudah simpan; K-M5-8,
        // K-M5-43). DocType yang tiba di sini sudah lolos pagar simpan (`guard::check_save`), jadi D-4 S-DOC-12
        // `onload` hanya untuk controller `Ported`/`Internal` yang tidak mengklaim `onload` padahal manifest inti
        // mencatatnya (tidak ada di registri bawaan saat K-M5-43).
        load::run_onload_dispatch(ctx, &mut st).await?;
        send_updated_docs(ctx, &mut st).await?;
        // add_data_to_monitor: monitor tidak aktif (S-HTTP-13).
        let submitted = st.doc.get("docstatus").and_then(Value::as_i64) == Some(1);
        let message = if submitted { "Submitted" } else { "Saved" };
        ctx.msgprint(MsgPrint::new(message).indicator("green").alert())?;
        Ok(None)
    })
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def cancel(doctype: str | None = None, name: str | int | None =
/// None, workflow_state_fieldname: str | None = None, workflow_state: str | None = None)`. Cabang workflow
/// (`doc.set(workflow_state_fieldname, workflow_state)`) hanya berlaku untuk DocType ber-Workflow aktif, yang
/// simpannya dijawab D-4 S-DOC-08 (`guard::check_save`), jadi tidak di-port.
fn cancel<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.get("doctype").cloned().unwrap_or(Json::Null);
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let mut st = client_write::get_doc2(ctx, &doctype, &name).await?;
        if queued_in_background(ctx, &st) {
            karat_doc::submission_queue::queue_submission(ctx, &st.doc, "Cancel", true).await?;
            return Ok(None);
        }
        lifecycle::cancel(ctx, &mut st).await?;
        send_updated_docs(ctx, &mut st).await?;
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
        send_updated_docs(ctx, &mut st).await?;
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

    /// `set_local_name`: induk `__islocal` -> induk dan semua baris mendapat `localname`, `name` None.
    #[test]
    fn set_local_name_induk_baru() {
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
        // Baris tanpa `__islocal` tetap ikut karena induknya baru (`doc.get("__islocal") or d.get(...)`).
        assert_eq!(
            names(&rows[1]),
            (Some(Value::Null), Some(Value::Str("abc".into())))
        );
    }

    /// Induk tersimpan: hanya baris `__islocal` yang namanya dikosongkan (nama hash saat update,
    /// `write/child/savedocs_rows` langkah 2); induk tanpa `localname`.
    #[test]
    fn set_local_name_hanya_baris_baru() {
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

    /// `__newname` truthy menjadi `name` setelah `localname` diisi; yang falsy diabaikan.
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
    fn nama_tipe_python() {
        assert_eq!(pyval::py_type_name(&Value::Null), "NoneType");
        assert_eq!(pyval::py_type_name(&Value::Int(1)), "int");
        assert_eq!(
            pyval::py_type_name(&Value::Json(serde_json::json!(true))),
            "bool"
        );
    }
}
