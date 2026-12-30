//! Submission Queue and document locks (M5 S20, FR-JOB-1 `queue_in_background`, `SPEC.md:367`; replaces S-DOC-18).
//!
//! Upstream v16.63.1:
//!
//! - `frappe/core/doctype/submission_queue/submission_queue.py`: the class `SubmissionQueue` (properties `created_at` =
//!   `creation`, `enqueued_by` = `owner`, `queued_doc`; override `insert(to_be_queued_doc, action)`; `after_insert`
//!   -> `queue_action("background_submission", ...)`; `background_submission`, `notify`, whitelisted `unlock_doc`),
//!   the module functions `queue_submission`, `get_latest_submissions` (whitelisted), `format_tb`.
//! - `frappe/model/document.py`: `Document.get_signature` (sha224 `"{doctype}:{name}"`), `is_locked`, `check_if_locked`
//!   (called by `_save` and `discard`, [`check_if_locked`]), `queue_action`, `lock`, `unlock`, the module functions
//!   `execute_action` (job) and `unlock_document` (whitelisted POST); `DOCUMENT_LOCK_EXPIRY` 3 hours,
//!   `DOCUMENT_LOCK_SOFT_EXPIRY` 30 minutes.
//! - `frappe/utils/file_lock.py`: a lock = the file `<site>/locks/<signature>.lock`, its age = `time() - st_mtime`.
//!
//! Path: `savedocs` action `Submit` and `frappe.desk.form.save.cancel` (`desk/form/save.py`), and the bulk action
//! `submit` (`desk/doctype/bulk_update/bulk_update.py:_bulk_action`) call [`queue_submission`] when the DocType has
//! `queue_in_background` and the scheduler is active (`utils/scheduler.py:is_scheduler_inactive`, in karat-desk).
//! Inserting the Submission Queue locks the reference document and then enqueues `frappe.model.document.execute_action`
//! after commit; the worker releases the lock, runs `submit`/`cancel` on the copy of the document made when it was
//! queued, then writes the status `Finished`/`Failed` and notifies the user who enqueued it (realtime `msgprint` when
//! <= 60 seconds, otherwise a Notification Log).
//!
//! Recorded differences:
//!
//! - The queued document (`to_be_queued_doc`, upstream a `Document` object pickled by RQ) is carried as a JSON dict of
//!   fields and child rows (DEV-5: the Redis job payload is not RQ compatible); the worker rebuilds it through
//!   [`DocState::from_values`]. Attributes outside the `__dict__` fields (`flags`) are not carried, the same as
//!   `remove_unpicklable_values`, which only drops `meta`, except for `flags` (no upstream caller
//!   sets a flag before `queue_submission`).
//! - The `exception` column of a `Failed` row holds Karat-style error text (`FrappeError::to_string`, one line), not
//!   `frappe.get_traceback(with_context=True)` (the extension of DEV-37 requested from ORCH, handoff-s20), so
//!   `get_latest_submissions().exc` (`format_tb` = the last line) is the same as on the oracle.
//! - A D-4 inside a queued `submit`/`cancel` is not swallowed into status `Failed` (fail-closed like bulk actions,
//!   `docs/stubs.md` introduction): the job fails with an Error Log and the row stays `Queued`.
//! - `frappe.local.locked_documents` + the `after_job` hook `file_lock.release_document_locks`: locks created inside a
//!   job (bulk action on 20..500 documents) are recorded in `ctx.ext` and released when the job's `Ctx` is dropped at
//!   the end of the job ([`LockedDocuments`]), not through the app hook (Karat does not run the apps' `after_job`,
//!   jobs.md 5.2). In an HTTP request locks are not released at the end of the request, as upstream.
//! - The method `unlock_doc` through `run_doc_method` stays D-4 in `karat-desk/src/rest/mod.rs:controller_attr`
//!   (S-HTTP-21 a; Submission Queue is not in `CONTROLLER_ATTRS` yet, which belongs to S16/ORCH); the method body is in
//!   [`METHODS`].

use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::{DocState, lifecycle, load, pyval};
use indexmap::IndexMap;
use karat_core::after_commit::{AfterRollback, FsUndo};
use karat_core::jobs::EnqueueRequest;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_http::registry::JobSpec;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::check::{HasPerm, Target};
use serde_json::{Map, Value as Json, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// DocType name.
pub const DOCTYPE: &str = "Submission Queue";
/// Job `frappe.model.document.execute_action(__doctype, __name, __action, **kwargs)`.
pub const EXECUTE_ACTION: &str = "frappe.model.document.execute_action";
/// Method `get_latest_submissions(doctype, docname)`.
pub const GET_LATEST_SUBMISSIONS: &str =
    "frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions";
/// Method `unlock_document(doctype, name)` (also the `server_action` of the "Force Unlock" button).
pub const UNLOCK_DOCUMENT: &str = "frappe.model.document.unlock_document";
/// `DOCUMENT_LOCK_EXPIRY = 3 * 60 * 60`.
pub const DOCUMENT_LOCK_EXPIRY: f64 = 10_800.0;
/// `DOCUMENT_LOCK_SOFT_EXPIRY = 30 * 60`.
pub const DOCUMENT_LOCK_SOFT_EXPIRY: f64 = 1_800.0;
/// `frappe.get_system_settings("submission_queue_timeout") or 600`.
pub const DEFAULT_TIMEOUT: u64 = 600;
/// The queued action of Submission Queue (`queue_action("background_submission", ...)`).
pub const BACKGROUND_SUBMISSION: &str = "background_submission";
/// Instance attributes set by `SubmissionQueue.insert` (`self.to_be_queued_doc`, `self.action_for_queuing`);
/// not columns, so they are not part of `db_insert` or `as_dict`.
const TO_BE_QUEUED_DOC: &str = "to_be_queued_doc";
const ACTION_FOR_QUEUING: &str = "action_for_queuing";
const STATUS_QUEUED: &str = "Queued";
const STATUS_FINISHED: &str = "Finished";
const STATUS_FAILED: &str = "Failed";
/// Message of `check_if_locked`.
pub const LOCKED_MESSAGE: &str =
    "This document is currently locked and queued for execution. Please try again after some time.";

/// Events claimed (manifest: `hooks` = `after_insert`; `overrides` = `insert`, through [`bind_insert`]).
pub const EVENTS: &[Event] = &[Event::AfterInsert];

/// The `@frappe.whitelist()` method of the class: `unlock_doc`.
pub const METHODS: &[(&str, DocMethod)] = &[("unlock_doc", unlock_doc_method)];

/// Controller Submission Queue.
pub struct SubmissionQueueController;

/// Register Submission Queue as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(SubmissionQueueController));
}

impl DocController for SubmissionQueueController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::AfterInsert => after_insert(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "SubmissionQueueController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Register the whitelisted methods and the job of this module in the composition registry (`karat_cli::registry`).
pub fn register_http(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(GET_LATEST_SUBMISSIONS, get_latest_submissions).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("docname", ParamType::Union(&[Atom::Str, Atom::Int])),
        ]),
    );
    reg.method(
        MethodSpec::new(UNLOCK_DOCUMENT, unlock_document)
            .methods(&["POST"])
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", ParamType::Str),
            ]),
    );
    reg.job(JobSpec::new(EXECUTE_ACTION, execute_action_job));
}

// --- Signature and file lock ---

/// Python `str(x)` for a document name (`None` -> `"None"`).
fn py_str(v: &Value) -> String {
    match v {
        Value::Null | Value::Json(Json::Null) => "None".to_owned(),
        other => pyval::cstr(other),
    }
}

/// `Document.get_signature()`: `hashlib.sha224(f"{self.doctype}:{self.name}".encode()).hexdigest()`.
pub fn get_signature(doctype: &str, name: &Value) -> String {
    sha224_hex(format!("{doctype}:{}", py_str(name)).as_bytes())
}

/// `file_lock.get_lock_path(signature)` = `get_site_path("locks", f"{name.lower()}.lock")`. `None` when the `Ctx` is
/// outside the pipeline (a test without a sites directory): no lock can exist.
pub fn lock_path(ctx: &Ctx, signature: &str) -> Option<PathBuf> {
    let paths = karat_http::ServerPaths::of(ctx)?;
    Some(
        paths
            .sites
            .join(&ctx.site.name)
            .join("locks")
            .join(format!("{}.lock", signature.to_lowercase())),
    )
}

fn io_error(path: &Path, e: &std::io::Error) -> FrappeError {
    FrappeError::internal(format!("document lock {}: {e}", path.display()))
}

/// `file_lock.lock_exists` + `lock_age`: the age in seconds (`time() - st_mtime`) when the file exists.
fn lock_age(path: &Path) -> FrappeResult<Option<f64>> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(path, &e)),
    };
    let mtime = meta.modified().map_err(|e| io_error(path, &e))?;
    let age = match SystemTime::now().duration_since(mtime) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    };
    Ok(Some(age))
}

/// `file_lock.delete_lock`: `os.remove`, `OSError` is swallowed.
fn delete_lock(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// `file_lock.create_lock` -> `touch_file` (`open(path, "a")`, then `os.utime`). The `locks` directory is not created
/// (`bench new-site` creates it, `installer.py:make_site_dirs`); a file that appears between the check and the creation
/// is left alone (`check_lock` True -> `False` without an error).
fn create_lock(path: &Path) -> FrappeResult<()> {
    let file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(|e| io_error(path, &e))?;
    file.set_modified(SystemTime::now())
        .map_err(|e| io_error(path, &e))
}

/// Property `Document.is_locked`: the lock exists and its age is <= `DOCUMENT_LOCK_EXPIRY`.
pub fn is_locked(ctx: &Ctx, doctype: &str, name: &Value) -> FrappeResult<bool> {
    let Some(path) = lock_path(ctx, &get_signature(doctype, name)) else {
        return Ok(false);
    };
    Ok(lock_age(&path)?.is_some_and(|age| age <= DOCUMENT_LOCK_EXPIRY))
}

/// `Document.check_if_locked()` (`_save`, `discard`): falsy `creation` or not locked -> passes; otherwise
/// `frappe.throw(..., title="Document Queued", primary_action=..., exc=DocumentLockedError)` with a "Force
/// Unlock" button (`unlock_document`) when the age of the lock is > `DOCUMENT_LOCK_SOFT_EXPIRY`.
pub fn check_if_locked(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !st.doc.get("creation").is_some_and(pyval::truthy) {
        return Ok(());
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let Some(path) = lock_path(ctx, &get_signature(&st.doc.doctype, &name)) else {
        return Ok(());
    };
    let age = match lock_age(&path)? {
        Some(age) if age <= DOCUMENT_LOCK_EXPIRY => age,
        _ => return Ok(()),
    };
    let mut m = MsgPrint::new(LOCKED_MESSAGE)
        .title("Document Queued")
        .indicator("red")
        .raise(ExcType::DocumentLockedError);
    if age > DOCUMENT_LOCK_SOFT_EXPIRY {
        m = m.primary_action(json!({
            "label": "Force Unlock",
            "server_action": UNLOCK_DOCUMENT,
            "hide_on_success": true,
            "args": { "doctype": st.doc.doctype, "name": name.to_json() },
        }));
    }
    Err(ctx.throw_with(m))
}

/// `frappe.local.locked_documents` in a job `Ctx`: the lock paths that [`lock`] created during the job and that
/// [`unlock`] has not released yet. The `after_job` hook `file_lock.release_document_locks` (`hooks.py:after_job`, run
/// by `execute_job` in `finally` after the job's commit/rollback) releases all of them; Karat releases them when this
/// value is dropped with the job's `Ctx` (end of the job, also before a deadlock retry, which builds a new `Ctx` like
/// `frappe.destroy`). Only set in a job `Ctx`: an HTTP request does not release locks at the end of the request.
///
/// Each path is recorded with the `mtime` of the file when the lock was created and is only deleted when its `mtime` is
/// still the same: upstream's `frappe.db.after_rollback.add(self.unlock)` also removes the document from
/// `locked_documents`, while Karat's `after_rollback` item ([`FsUndo::Remove`]) only deletes the file, so without this
/// comparison a lock created by another process after the rollback would be deleted too.
#[derive(Debug, Default)]
pub struct LockedDocuments(Vec<(PathBuf, Option<SystemTime>)>);

impl Drop for LockedDocuments {
    fn drop(&mut self) {
        for (path, created) in &self.0 {
            if created.is_some() && lock_mtime(path) == *created {
                delete_lock(path);
            }
        }
    }
}

fn lock_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// `Document.lock()` without `timeout`: a lock that is still valid -> `DocumentLockedError` (without a message); an
/// expired lock is deleted; then the lock file is created and recorded in `locked_documents` (only a job `Ctx`,
/// [`LockedDocuments`]). Returns the file path.
pub fn lock(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<PathBuf> {
    let path = lock_path(ctx, &get_signature(doctype, name))
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed (document lock)"))?;
    if let Some(age) = lock_age(&path)? {
        if age > DOCUMENT_LOCK_EXPIRY {
            delete_lock(&path);
        } else {
            return Err(FrappeError::new(ExcType::DocumentLockedError, ""));
        }
    }
    if lock_age(&path)?.is_none() {
        create_lock(&path)?;
    }
    if ctx.job().is_some() {
        let entry = (path.clone(), lock_mtime(&path));
        match ctx.ext.get_mut::<LockedDocuments>() {
            Some(locked) => locked.0.push(entry),
            None => {
                ctx.ext.insert(LockedDocuments(vec![entry]));
            }
        }
    }
    Ok(path)
}

/// `Document.unlock()`: delete the lock file (missing = no-op) and remove it from `locked_documents`.
pub fn unlock(ctx: &mut Ctx, doctype: &str, name: &Value) {
    let Some(path) = lock_path(ctx, &get_signature(doctype, name)) else {
        return;
    };
    delete_lock(&path);
    if let Some(locked) = ctx.ext.get_mut::<LockedDocuments>() {
        locked.0.retain(|(p, _)| p != &path);
    }
}

// --- Insert and queue ---

/// The arguments of `SubmissionQueue.insert(to_be_queued_doc, action)` that [`queue_submission`] passes to the insert
/// through `ctx.ext` (not document fields, so a client dict cannot forge them).
#[derive(Debug, Clone)]
struct InsertArgs {
    to_be_queued_doc: Json,
    action: String,
}

/// Override `SubmissionQueue.insert(self, to_be_queued_doc, action)`, called by `lifecycle::insert_with` after
/// `shadow::reach(st, "insert")`: without the arguments from [`queue_submission`] (e.g. `frappe.client.insert`, REST
/// POST) -> `TypeError` for two missing positional arguments; with the arguments: `self.status = "Queued"`, the
/// instance attributes, then `super().insert(ignore_permissions=True)`.
pub fn bind_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.doc.doctype != DOCTYPE {
        return Ok(());
    }
    let Some(args) = ctx.ext.remove::<InsertArgs>() else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            "SubmissionQueue.insert() missing 2 required positional arguments: 'to_be_queued_doc' and 'action'",
        ));
    };
    st.doc.set("status", Value::from(STATUS_QUEUED));
    st.doc
        .set(TO_BE_QUEUED_DOC, Value::Json(args.to_be_queued_doc));
    st.doc.set(ACTION_FOR_QUEUING, Value::Str(args.action));
    st.flags.ignore_permissions = true;
    Ok(())
}

/// JSON dict of the queued document: `doctype`, all `__dict__` fields (including `__islocal`, `localname`), and the
/// child rows per Table field (recursive).
pub fn doc_payload(doc: &Document) -> Json {
    let mut m = Map::new();
    m.insert("doctype".to_owned(), Json::String(doc.doctype.clone()));
    for (k, v) in &doc.fields {
        if k != "doctype" {
            m.insert(k.clone(), v.to_json());
        }
    }
    for (field, rows) in &doc.children {
        m.insert(
            field.clone(),
            Json::Array(rows.iter().map(doc_payload).collect()),
        );
    }
    Json::Object(m)
}

/// Rebuild the document from [`doc_payload`] (the unpickle of `to_be_queued_doc` in the worker).
async fn doc_from_payload(ctx: &mut Ctx, payload: &Json) -> FrappeResult<DocState> {
    let (Json::Object(m), Some(doctype)) = (
        payload,
        payload
            .get("doctype")
            .and_then(Json::as_str)
            .map(str::to_owned),
    ) else {
        return Err(FrappeError::internal(
            "to_be_queued_doc is not a document dict (execute_action payload)",
        ));
    };
    let values: IndexMap<String, Value> = m
        .iter()
        .filter(|(k, _)| k.as_str() != "doctype")
        .map(|(k, v)| (k.clone(), pyval::from_json(v)))
        .collect();
    DocState::from_values(ctx, &doctype, values).await
}

fn doc_name_value(doc: &Document) -> Value {
    doc.get("name").cloned().unwrap_or(Value::Null)
}

/// `frappe.db.get_value("Submission Queue", {"ref_doctype", "ref_docname", "status": "Queued"})` (default order
/// `creation desc`, `limit 1`).
async fn existing_queue(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabSubmission Queue` WHERE `ref_doctype` = ? AND `ref_docname` <=> ? \
         AND `status` = 'Queued' ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype), name.clone()],
    )
    .await?;
    Ok(rows.first().and_then(|r| r.get("name")).map(pyval::cstr))
}

/// `queue_submission(doc, action, alert=True)`: an existing `Queued` Submission Queue for this document -> an orange
/// alert without an insert; otherwise `frappe.new_doc("Submission Queue")`, `ref_doctype`/`ref_docname`,
/// `queue.insert(doc, action)`, then a green alert when `alert`.
pub async fn queue_submission(
    ctx: &mut Ctx,
    doc: &Document,
    action: &str,
    alert: bool,
) -> FrappeResult<()> {
    let ref_name = doc_name_value(doc);
    if let Some(existing) = existing_queue(ctx, &doc.doctype, &ref_name).await? {
        ctx.msgprint(
            MsgPrint::new(format!(
                "This document has already been queued for {action}. You can track the progress over \
                 <a href='/desk/submission-queue/{existing}'><b>here</b></a>."
            ))
            .indicator("orange")
            .alert(),
        )?;
        return Ok(());
    }
    let mut queue = DocState::new_doc(ctx, DOCTYPE).await?;
    queue
        .doc
        .set("ref_doctype", Value::from(doc.doctype.as_str()));
    queue.doc.set("ref_docname", ref_name);
    ctx.ext.insert(InsertArgs {
        to_be_queued_doc: doc_payload(doc),
        action: action.to_owned(),
    });
    let res = lifecycle::insert(ctx, &mut queue).await;
    // Unused arguments (the insert failed before `bind_insert`) must not leak into the next insert.
    ctx.ext.remove::<InsertArgs>();
    res?;
    if alert {
        let name = queue.doc.get("name").map(pyval::cstr).unwrap_or_default();
        ctx.msgprint(
            MsgPrint::new(format!(
                "Queued for {action}. You can track the progress over \
                 <a href='/desk/submission-queue/{name}'><b>here</b></a>."
            ))
            .indicator("green")
            .alert(),
        )?;
    }
    Ok(())
}

/// Property `queued_doc`: `getattr(self, "to_be_queued_doc", frappe.get_doc(self.ref_doctype, self.ref_docname))`. The
/// default argument of `getattr` is evaluated first, so the reference document is always loaded (`DoesNotExistError`
/// when it does not exist) even when the attribute exists.
async fn load_ref(ctx: &mut Ctx, sq: &Document) -> FrappeResult<Document> {
    let doctype = sq.get("ref_doctype").map(pyval::cstr).unwrap_or_default();
    let name = sq.get("ref_docname").cloned().unwrap_or(Value::Null);
    match load::get_doc_by(ctx, &doctype, &name, false).await? {
        Some(loaded) => Ok(loaded.doc),
        None => Err(load::not_found(ctx, &doctype, &py_str(&name))),
    }
}

/// `after_insert` -> `queue_action("background_submission", to_be_queued_doc=self.queued_doc,
/// action_for_queuing=..., timeout=..., enqueue_after_commit=True)`: `check_if_locked` (the Submission Queue itself),
/// `self.lock()` = `queued_doc.lock()` (the queued document), `frappe.db.after_rollback.add(self.unlock)`, then
/// `enqueue(execute_action, __doctype, __name, __action, ...)` after commit.
async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let payload = match st.doc.get(TO_BE_QUEUED_DOC) {
        Some(Value::Json(j)) => j.clone(),
        _ => {
            return Err(FrappeError::internal(
                "Submission Queue without to_be_queued_doc (insert outside queue_submission)",
            ));
        }
    };
    let action = st
        .doc
        .get(ACTION_FOR_QUEUING)
        .map(pyval::cstr)
        .unwrap_or_default();
    load_ref(ctx, &st.doc).await?;
    let timeout = match ctx.system_settings.get_int("submission_queue_timeout") {
        t if t > 0 => u64::try_from(t).unwrap_or(DEFAULT_TIMEOUT),
        _ => DEFAULT_TIMEOUT,
    };
    check_if_locked(ctx, st)?;
    let queued_doctype = payload
        .get("doctype")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let queued_name = payload.get("name").map_or(Value::Null, pyval::from_json);
    let path = lock(ctx, &queued_doctype, &queued_name)?;
    ctx.db
        .after_rollback(AfterRollback::Fs(FsUndo::Remove(path)));
    let mut req = EnqueueRequest::new(EXECUTE_ACTION);
    req.timeout = Some(timeout);
    req.enqueue_after_commit = true;
    req.kwargs
        .insert("__doctype".into(), Json::String(DOCTYPE.to_owned()));
    req.kwargs
        .insert("__name".into(), doc_name_value(&st.doc).to_json());
    req.kwargs.insert(
        "__action".into(),
        Json::String(BACKGROUND_SUBMISSION.to_owned()),
    );
    req.kwargs.insert(TO_BE_QUEUED_DOC.into(), payload);
    req.kwargs
        .insert(ACTION_FOR_QUEUING.into(), Json::String(action));
    ctx.enqueue(req).await?;
    Ok(())
}

// --- Worker ---

/// `frappe.db.set_value("Submission Queue", name, values, update_modified=False)`: `UPDATE` without hooks and without
/// `modified`.
async fn set_values(ctx: &mut Ctx, name: &Value, values: &[(&str, Value)]) -> FrappeResult<()> {
    if values.is_empty() {
        return Ok(());
    }
    let sets: Vec<String> = values
        .iter()
        .map(|(k, _)| format!("{} = ?", karat_db::quote_ident(k)))
        .collect();
    let sql = format!(
        "UPDATE `tabSubmission Queue` SET {} WHERE `name` = ?",
        sets.join(", ")
    );
    let mut params: Vec<Value> = values.iter().map(|(_, v)| v.clone()).collect();
    params.push(name.clone());
    karat_db::execute(&mut ctx.db, &sql, &params).await?;
    Ok(())
}

/// The row `name` is still `Queued` in the latest committed data; the row is locked until this transaction ends.
async fn still_queued(ctx: &mut Ctx, name: &Value) -> FrappeResult<bool> {
    let sql = "SELECT `status` FROM `tabSubmission Queue` WHERE `name` = ? FOR UPDATE";
    let rows = karat_db::sql(&mut ctx.db, sql, std::slice::from_ref(name)).await?;
    let status = rows.first().and_then(|r| r.get("status")).map(pyval::cstr);
    Ok(status.as_deref() == Some(STATUS_QUEUED))
}

/// `frappe.db.commit()` in the middle of a job (after-commit items that are ready run too).
pub(crate) async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `frappe.db.rollback()` in the middle of a job (`after_rollback` at once, G2A-2).
async fn rollback(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.rollback_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

fn kwarg_missing(name: &str) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("execute_action() missing 1 required positional argument: '{name}'"),
    )
}

/// Handler job `frappe.model.document.execute_action(__doctype, __name, __action, **kwargs)`.
pub fn execute_action_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let doctype = kwargs
            .get("__doctype")
            .map(pyval::from_json)
            .ok_or_else(|| kwarg_missing("__doctype"))?;
        let name = kwargs
            .get("__name")
            .map(pyval::from_json)
            .ok_or_else(|| kwarg_missing("__name"))?;
        let action = kwargs
            .get("__action")
            .map(pyval::from_json)
            .ok_or_else(|| kwarg_missing("__action"))?;
        if pyval::cstr(&action) == crate::masters::profiles::UPDATE_ALL_USERS {
            crate::masters::profiles::execute_update(ctx, &pyval::cstr(&doctype), &name).await?;
            return Ok(None);
        }
        if pyval::cstr(&doctype) != DOCTYPE || pyval::cstr(&action) != BACKGROUND_SUBMISSION {
            // Karat only enqueues `execute_action` from `SubmissionQueue.after_insert` and `masters::profiles`.
            return Err(FrappeError::internal(format!(
                "execute_action {}.{} is not enqueued by Karat",
                pyval::cstr(&doctype),
                pyval::cstr(&action)
            )));
        }
        execute_action(ctx, &name, &kwargs).await?;
        Ok(None)
    })
}

/// `execute_action` for `Submission Queue`/`background_submission`: `doc = frappe.get_doc(...)`, `doc.unlock()` (=
/// `queued_doc.unlock()`, the reference document is loaded again from the DB), `background_submission(**kwargs)`; an
/// exception outside the `try` of `background_submission` -> rollback, then the Comment "Action Failed"; finally
/// `doc.notify_update()`.
async fn execute_action(
    ctx: &mut Ctx,
    name: &Value,
    kwargs: &Map<String, Json>,
) -> FrappeResult<()> {
    let Some(loaded) = load::get_doc_by(ctx, DOCTYPE, name, false).await? else {
        return Err(load::not_found(ctx, DOCTYPE, &py_str(name)));
    };
    let mut sq = DocState::from_loaded(loaded.doc, loaded.metas);
    // The job is retried (DEV-47) after the worker died between the last commit and its completion record. Its result
    // is already stored; running it again fails because the document has changed, and the status `Finished` would be
    // overwritten by `Failed`.
    if sq.doc.get("status").map(pyval::cstr).as_deref() != Some(STATUS_QUEUED) {
        return Ok(());
    }
    let ref_doc = load_ref(ctx, &sq.doc).await?;
    unlock(ctx, &ref_doc.doctype, &doc_name_value(&ref_doc));
    if let Err(err) = background_submission(ctx, &mut sq, kwargs).await {
        if err.exc == ExcType::NotImplementedError {
            return Err(err);
        }
        let sq_name = doc_name_value(&sq.doc);
        add_action_failed(ctx, DOCTYPE, &sq_name, &err).await?;
    }
    lifecycle::notify_update(ctx, &sq);
    Ok(())
}

/// The `except` branch of `execute_action`: rollback, then the Comment "Action Failed" on the document.
pub(crate) async fn add_action_failed(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    err: &FrappeError,
) -> FrappeResult<()> {
    rollback(ctx).await?;
    let msg = match ctx.message_log.last() {
        Some(m) => match &m.message {
            Json::String(s) => s.clone(),
            other => other.to_string(),
        },
        None => format!("<pre><code>{err}</pre></code>"),
    };
    let text = format!("Action Failed<br><br>{msg}");
    crate::comment::add_comment(ctx, doctype, name, "Comment", Some(&text), None, None).await?;
    Ok(())
}

/// `SubmissionQueue.background_submission(to_be_queued_doc, action_for_queuing)`.
async fn background_submission(
    ctx: &mut Ctx,
    sq: &mut DocState,
    kwargs: &Map<String, Json>,
) -> FrappeResult<()> {
    let missing = |k: &str| {
        FrappeError::new(
            ExcType::TypeError,
            format!(
                "SubmissionQueue.background_submission() missing 1 required positional argument: '{k}'"
            ),
        )
    };
    let payload = kwargs
        .get(TO_BE_QUEUED_DOC)
        .ok_or_else(|| missing(TO_BE_QUEUED_DOC))?;
    let action = kwargs
        .get(ACTION_FOR_QUEUING)
        .map(pyval::from_json)
        .ok_or_else(|| missing(ACTION_FOR_QUEUING))?;
    let action = pyval::cstr(&action);
    let sq_name = doc_name_value(&sq.doc);
    // `self.update_job_id(get_current_job().id)`: set_value without `modified`, then commit.
    let Some(job_id) = ctx.job().map(|j| j.id.to_string()) else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'id'",
        ));
    };
    set_values(ctx, &sq_name, &[("job_id", Value::Str(job_id))]).await?;
    commit(ctx).await?;

    let mut act = action.to_lowercase();
    if act == "update" {
        act = "submit".to_owned();
    }
    let mut values: Vec<(&str, Value)> = match run_queued_action(ctx, payload, &act).await {
        Ok(()) => vec![("status", Value::from(STATUS_FINISHED))],
        Err(err) if err.exc == ExcType::NotImplementedError => return Err(err),
        Err(err) => {
            let out = vec![
                ("status", Value::from(STATUS_FAILED)),
                ("exception", Value::Str(err.to_string())),
            ];
            rollback(ctx).await?;
            // Two workers can hold the same job when its lease expires while the job is running (DEV-47). The one that
            // is slower fails because the document has changed; the result of the winner is not overwritten.
            if !still_queued(ctx, &sq_name).await? {
                return Ok(());
            }
            out
        }
    };
    let status = match values.first() {
        Some((_, Value::Str(s))) => s.clone(),
        _ => STATUS_FINISHED.to_owned(),
    };
    values.push(("ended_at", Value::Str(crate::defaults::now_str(ctx)?)));
    set_values(ctx, &sq_name, &values).await?;
    notify(ctx, &sq.doc, &status, &action).await
}

/// `getattr(to_be_queued_doc, _action)()`.
async fn run_queued_action(ctx: &mut Ctx, payload: &Json, action: &str) -> FrappeResult<()> {
    let mut st = doc_from_payload(ctx, payload).await?;
    match action {
        "submit" => {
            st.email_frames = st.email_frames_for(true);
            lifecycle::submit(ctx, &mut st).await
        }
        "cancel" => {
            st.email_frames = st.email_frames_for(true);
            lifecycle::cancel(ctx, &mut st).await
        }
        other => Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute '{other}'",
                st.doc.doctype.replace([' ', '-'], "")
            ),
        )),
    }
}

/// `frappe.bold(text)`.
fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `time_diff_in_seconds(now(), self.created_at)` rounded by `cint` (truncated towards zero).
fn seconds_since(ctx: &Ctx, creation: Option<&Value>) -> FrappeResult<i64> {
    let now = ctx.now()?;
    let created = match creation
        .map(crate::validate::get_datetime)
        .transpose()?
        .flatten()
    {
        Some(crate::validate::PyDatetime::Naive(dt)) => dt,
        _ => {
            return Err(FrappeError::internal(format!(
                "creation of Submission Queue is not a naive datetime: {creation:?}"
            )));
        }
    };
    let diff = (now - created).as_seconds_f64();
    // `cint(float)` = `int(float)`: truncated towards zero.
    #[allow(clippy::cast_possible_truncation)]
    Ok(diff.trunc() as i64)
}

/// `SubmissionQueue.notify(submission_status, action)`.
async fn notify(ctx: &mut Ctx, sq: &Document, status: &str, action: &str) -> FrappeResult<()> {
    let ref_doctype = sq.get("ref_doctype").cloned().unwrap_or(Value::Null);
    let ref_docname = sq.get("ref_docname").cloned().unwrap_or(Value::Null);
    let failed = status == STATUS_FAILED;
    let (doctype, docname, template) = if failed {
        (
            DOCTYPE.to_owned(),
            sq.get("name").map(pyval::cstr).unwrap_or_default(),
            "Action {0} failed on {1} {2}. View it {3}",
        )
    } else {
        (
            pyval::cstr(&ref_doctype),
            pyval::cstr(&ref_docname),
            "Action {0} completed successfully on {1} {2}. View it {3}",
        )
    };
    let format = |link: &str| {
        template
            .replace("{0}", &bold(action))
            .replace("{1}", &bold(&py_str(&ref_doctype)))
            .replace("{2}", &bold(&py_str(&ref_docname)))
            .replace("{3}", link)
    };
    let owner = sq.get("owner").map(pyval::cstr).unwrap_or_default();
    if seconds_since(ctx, sq.get("creation"))? <= 60 {
        let link = format!(
            "<a href='/desk/{}/{}'><b>here</b></a>",
            karat_core::urls::quote(&doctype.to_lowercase().replace(' ', "-"), "/"),
            karat_core::urls::quote(&docname, "/")
        );
        let message = json!({
            "message": format(&link),
            "alert": true,
            "indicator": if failed { "red" } else { "green" },
        });
        let msg = RealtimeMsg::new("msgprint", message).user(owner);
        karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
        return Ok(());
    }
    let notification_doc = json!({
        "type": "Alert",
        "document_type": doctype,
        "document_name": docname,
        "subject": format("here"),
    });
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `email` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(owner.as_str())],
    )
    .await?;
    // `frappe.db.get_value("User", owner, "email")` None -> `make_notification_logs` without recipients (there is no
    // User with email None), so a job without effect is not enqueued.
    if let Some(email) = rows
        .first()
        .and_then(|r| r.get("email"))
        .filter(|v| !v.is_null())
        .map(pyval::cstr)
    {
        crate::collab::notification::enqueue_create_notification(ctx, &[email], &notification_doc)
            .await?;
    }
    Ok(())
}

// --- Method ---

/// Document method `SubmissionQueue.unlock_doc()`: status is not `Queued` -> `None`; otherwise `queued_doc.unlock()`
/// (the reference document is loaded), then `frappe.msgprint("Document Unlocked")`.
fn unlock_doc_method<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        if st.doc.get("status").map(pyval::cstr).as_deref() != Some(STATUS_QUEUED) {
            return Ok(None);
        }
        unlock_queued_doc(ctx, &st.doc).await?;
        ctx.msgprint(MsgPrint::new("Document Unlocked"))?;
        Ok(None)
    })
}

/// `SubmissionQueue.unlock()` = `self.queued_doc.unlock()`: the attribute `to_be_queued_doc` (the document just queued
/// in the same request) when present, otherwise the loaded reference document.
async fn unlock_queued_doc(ctx: &mut Ctx, sq: &Document) -> FrappeResult<()> {
    let ref_doc = load_ref(ctx, sq).await?;
    match sq.get(TO_BE_QUEUED_DOC) {
        Some(Value::Json(payload)) => {
            let doctype = payload
                .get("doctype")
                .and_then(Json::as_str)
                .unwrap_or_default();
            let name = payload.get("name").map_or(Value::Null, pyval::from_json);
            unlock(ctx, doctype, &name);
        }
        _ => unlock(ctx, &ref_doc.doctype, &doc_name_value(&ref_doc)),
    }
    Ok(())
}

/// `@frappe.whitelist(methods=["POST"]) def unlock_document(doctype: str, name: str)`: `frappe.get_lazy_doc`,
/// `doc.check_permission("write")`, `doc.unlock()` (Submission Queue: `queued_doc.unlock()`), then the alert "Document
/// Unlocked".
fn unlock_document<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = Value::from(args.str("name").unwrap_or_default());
        let Some(loaded) = load::get_doc_by(ctx, &doctype, &name, false).await? else {
            return Err(load::not_found(ctx, &doctype, &py_str(&name)));
        };
        let st = DocState::from_loaded(loaded.doc, loaded.metas);
        karat_perm::check_permission(ctx, &st.doc, "write").await?;
        if st.doc.doctype == DOCTYPE {
            unlock_queued_doc(ctx, &st.doc).await?;
        } else {
            unlock(ctx, &st.doc.doctype, &doc_name_value(&st.doc));
        }
        ctx.msgprint(MsgPrint::new("Document Unlocked").alert())?;
        Ok(None)
    })
}

/// `format_tb(traceback)`: empty/`None` -> `None`; otherwise the last line of `traceback.strip().split("\n")`.
pub fn format_tb(traceback: Option<&str>) -> Option<String> {
    let tb = traceback.filter(|t| !t.is_empty())?;
    karat_core::pystr::py_strip(tb)
        .split('\n')
        .next_back()
        .map(str::to_owned)
}

/// `@frappe.whitelist() def get_latest_submissions(doctype: str, docname: str | int)`.
fn get_latest_submissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = match args.get("docname") {
            Some(Json::Number(n)) => n.as_i64().map_or(Value::Null, Value::Int),
            Some(Json::String(s)) => Value::Str(s.clone()),
            _ => Value::Null,
        };
        // `frappe.has_permission(doctype, "read", doc=docname, throw=True)`: an int name is loaded as is
        // (`frappe.get_doc(meta.name, 5)`, numeric comparison in MariaDB); int 0 is falsy = a DocType-level check.
        match &docname {
            Value::Int(0) => {
                karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "read")).await?;
            }
            Value::Int(n) => {
                let Some(loaded) = load::get_doc_by(ctx, &doctype, &docname, false).await? else {
                    return Err(load::not_found(ctx, &doctype, &n.to_string()));
                };
                let mut req = HasPerm::new(&doctype, "read");
                req.target = Target::Doc(&loaded.doc);
                karat_perm::has_permission_or_throw(ctx, req).await?;
            }
            other => {
                let name = pyval::cstr(other);
                karat_perm::has_permission_or_throw(
                    ctx,
                    HasPerm::new(&doctype, "read").name(&name),
                )
                .await?;
            }
        }
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `exception`, `status` FROM `tabSubmission Queue` WHERE `ref_doctype` = ? \
             AND `ref_docname` = ? ORDER BY `creation` DESC LIMIT 1",
            &[Value::from(doctype.as_str()), docname],
        )
        .await?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        let get = |k: &str| row.get(k).cloned().unwrap_or(Value::Null);
        let exception = get("exception");
        Ok(Some(json!({
            "latest_submission": get("name").to_json(),
            "exc": format_tb(pyval::as_str(&exception)),
            "status": get("status").to_json(),
        })))
    })
}

// --- Field virtual ---

/// Property `SubmissionQueue.created_at` = `self.creation` (provider [`crate::virtuals`]).
pub fn created_at_field<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
) -> BoxFuture<'a, FrappeResult<Value>> {
    Box::pin(async move { Ok(doc.get("creation").cloned().unwrap_or(Value::Null)) })
}

/// Property `SubmissionQueue.enqueued_by` = `self.owner` (provider [`crate::virtuals`]).
pub fn enqueued_by_field<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
) -> BoxFuture<'a, FrappeResult<Value>> {
    Box::pin(async move { Ok(doc.get("owner").cloned().unwrap_or(Value::Null)) })
}

// --- SHA-224 ---

/// SHA-224 as lower case hex (`hashlib.sha224(data).hexdigest()`; the lock file name, upstream
/// `usedforsecurity=False`). Since K-M5-45 (e) `sha2::Sha224` replaces the handwritten FIPS 180-4 port (ORCH request in
/// handoff-s20); the NIST vectors and CPython values in the tests stay.
pub fn sha224_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha224::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// NIST FIPS 180-4 vectors (SHA-224 examples) and a two-block message.
    #[test]
    fn sha224_nist_vectors() {
        assert_eq!(
            sha224_hex(b""),
            "d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f"
        );
        assert_eq!(
            sha224_hex(b"abc"),
            "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7"
        );
        assert_eq!(
            sha224_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "75388b16512776cc5dba5da1fd890150b0c6455cb4f58b1952522525"
        );
        // Padding boundary between one and two blocks, and long messages: `hashlib.sha224(b"a" * n).hexdigest()` (host
        // CPython).
        for (n, hex) in [
            (
                55,
                "fb0bd626a70c28541dfa781bb5cc4d7d7f56622a58f01a0b1ddd646f",
            ),
            (
                56,
                "d40854fc9caf172067136f2e29e1380b14626bf6f0dd06779f820dcd",
            ),
            (
                63,
                "1d4e051f4d6fed2a63fd2421e65834cec00d64456553de3496ae8b1d",
            ),
            (
                64,
                "a88cd5cde6d6fe9136a4e58b49167461ea95d388ca2bdb7afdc3cbf4",
            ),
            (
                1_000,
                "4e8f0ce90b64661a2b5e84be6d93a7d9b76871062f1814433d04a03d",
            ),
        ] {
            assert_eq!(sha224_hex(&vec![b'a'; n]), hex, "length {n}");
        }
    }

    /// `get_signature` = `sha224(f"{doctype}:{name}")` (first value computed with the host CPython), `str(None)` =
    /// `"None"`, int as is.
    #[test]
    fn doc_signature_like_python() {
        assert_eq!(
            get_signature("KT Queued Submit", &Value::from("kt5-queued-1")),
            "ff047b886edf07b22d0a302e917b5a0ed612113358c4525b5ba12a9f"
        );
        assert_eq!(
            get_signature("KT AutoInc", &Value::Int(5)),
            sha224_hex(b"KT AutoInc:5")
        );
        assert_eq!(
            get_signature("KT Simple", &Value::Null),
            sha224_hex(b"KT Simple:None")
        );
    }

    #[test]
    fn format_tb_last_line() {
        assert_eq!(format_tb(None), None);
        assert_eq!(format_tb(Some("")), None);
        assert_eq!(
            format_tb(Some(
                "Traceback (most recent call last):\n  x\nfrappe.exceptions.ValidationError: a\n"
            )),
            Some("frappe.exceptions.ValidationError: a".to_owned())
        );
        assert_eq!(
            format_tb(Some(
                "frappe.exceptions.MandatoryError: [KT Queued Submit, x]: title"
            )),
            Some("frappe.exceptions.MandatoryError: [KT Queued Submit, x]: title".to_owned())
        );
        // `strip()` removes whitespace at the edges; an empty line in the middle still counts.
        assert_eq!(format_tb(Some("  a\n\n")), Some("a".to_owned()));
    }

    #[test]
    fn payload_round_trip_fields_and_children() {
        let mut doc = Document::new("KT Ref Doc");
        doc.set("name", Value::from("x1"));
        doc.set("docstatus", Value::Int(1));
        doc.set("__islocal", Value::Json(Json::Bool(true)));
        let mut row = Document::new("KT Ref Doc Item");
        row.set("name", Value::from("r1"));
        row.set("idx", Value::Int(1));
        doc.children.insert("items".into(), vec![row]);
        let p = doc_payload(&doc);
        assert_eq!(p["doctype"], "KT Ref Doc");
        assert_eq!(p["name"], "x1");
        assert_eq!(p["docstatus"], 1);
        assert_eq!(p["__islocal"], true);
        assert_eq!(p["items"][0]["doctype"], "KT Ref Doc Item");
        assert_eq!(p["items"][0]["name"], "r1");
    }

    /// Lock file: missing -> create; still valid -> `DocumentLockedError`; older than 3 hours -> treated as not
    /// locked and replaced; `unlock` deletes it.
    #[test]
    fn lock_age_and_expiry() {
        let dir = std::env::temp_dir().join(format!("karat-s20-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.lock");
        assert_eq!(lock_age(&path).unwrap(), None);
        create_lock(&path).unwrap();
        let age = lock_age(&path).unwrap().unwrap();
        assert!((0.0..5.0).contains(&age), "{age}");
        let old = SystemTime::now() - std::time::Duration::from_secs(10_801);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(lock_age(&path).unwrap().unwrap() > DOCUMENT_LOCK_EXPIRY);
        delete_lock(&path);
        assert_eq!(lock_age(&path).unwrap(), None);
        // Deleting a missing file does not fail (`OSError` is swallowed).
        delete_lock(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_documents_released_on_drop() {
        let dir = std::env::temp_dir().join(format!("karat-s20-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mine = dir.join("a.lock");
        let rolled_back = dir.join("b.lock");
        create_lock(&mine).unwrap();
        create_lock(&rolled_back).unwrap();
        let locked = LockedDocuments(vec![
            (mine.clone(), lock_mtime(&mine)),
            (rolled_back.clone(), lock_mtime(&rolled_back)),
        ]);
        // `after_rollback` deletes b.lock, then another process locks the same document (different mtime).
        delete_lock(&rolled_back);
        create_lock(&rolled_back).unwrap();
        let other = SystemTime::now() - std::time::Duration::from_secs(5);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&rolled_back)
            .unwrap()
            .set_modified(other)
            .unwrap();
        drop(locked);
        assert_eq!(lock_age(&mine).unwrap(), None);
        assert!(lock_age(&rolled_back).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
