//! Submission Queue dan lock dokumen (M5 S20, FR-JOB-1 `queue_in_background`, `SPEC.md:367`; menggantikan S-DOC-18).
//!
//! Upstream v16.63.1:
//!
//! - `frappe/core/doctype/submission_queue/submission_queue.py`: kelas `SubmissionQueue` (properti `created_at` =
//!   `creation`, `enqueued_by` = `owner`, `queued_doc`; override `insert(to_be_queued_doc, action)`; `after_insert`
//!   -> `queue_action("background_submission", ...)`; `background_submission`, `notify`, whitelisted `unlock_doc`),
//!   fungsi modul `queue_submission`, `get_latest_submissions` (whitelisted), `format_tb`.
//! - `frappe/model/document.py`: `Document.get_signature` (sha224 `"{doctype}:{name}"`), `is_locked`,
//!   `check_if_locked` (dipanggil `_save` dan `discard`, [`check_if_locked`]), `queue_action`, `lock`, `unlock`,
//!   fungsi modul `execute_action` (job) dan `unlock_document` (whitelisted POST); `DOCUMENT_LOCK_EXPIRY` 3 jam,
//!   `DOCUMENT_LOCK_SOFT_EXPIRY` 30 menit.
//! - `frappe/utils/file_lock.py`: lock = berkas `<site>/locks/<signature>.lock`, umur = `time() - st_mtime`.
//!
//! Jalur: `savedocs` action `Submit` dan `frappe.desk.form.save.cancel` (`desk/form/save.py`), serta aksi massal
//! `submit` (`desk/doctype/bulk_update/bulk_update.py:_bulk_action`) memanggil [`queue_submission`] bila DocType-nya
//! ber-`queue_in_background` dan scheduler aktif (`utils/scheduler.py:is_scheduler_inactive`, di karat-desk). Insert
//! Submission Queue me-lock dokumen referensi lalu meng-enqueue `frappe.model.document.execute_action` sesudah commit;
//! worker membuka lock, menjalankan `submit`/`cancel` atas salinan dokumen saat diantre, lalu menulis status
//! `Finished`/`Failed` dan memberi tahu peng-enqueue (realtime `msgprint` bila <= 60 detik, selain itu Notification
//! Log).
//!
//! Beda yang tercatat:
//!
//! - Dokumen yang diantre (`to_be_queued_doc`, upstream objek `Document` yang dipickle RQ) dibawa sebagai dict JSON
//!   field dan baris child (DEV-5: payload job Redis tidak kompatibel RQ); di worker dibangun ulang lewat
//!   [`DocState::from_values`]. Atribut di luar `__dict__` field (`flags`) tidak ikut, sama dengan
//!   `remove_unpicklable_values` yang hanya membuang `meta`, kecuali `flags` (tidak ada pemanggil upstream yang
//!   memasang flag sebelum `queue_submission`).
//! - Kolom `exception` baris `Failed` berisi teks galat gaya Karat (`FrappeError::to_string`, satu baris), bukan
//!   `frappe.get_traceback(with_context=True)` (perluasan DEV-37 yang diminta ke ORCH, handoff-s20), jadi
//!   `get_latest_submissions().exc` (`format_tb` = baris terakhir) sama dengan oracle.
//! - D-4 di dalam `submit`/`cancel` yang diantre tidak ditelan menjadi status `Failed` (fail-closed seperti aksi massal,
//!   `docs/stubs.md` bagian pembuka): job gagal dengan Error Log dan baris tetap `Queued`.
//! - `frappe.local.locked_documents` + hook `after_job` `file_lock.release_document_locks`: lock yang dibuat di dalam
//!   job (aksi massal 20..500 dokumen) dicatat di `ctx.ext` dan dilepas saat `Ctx` job dibuang di akhir job
//!   ([`LockedDocuments`]), bukan lewat hook app (Karat tidak menjalankan `after_job` app, jobs.md 5.2). Di request
//!   HTTP lock tidak dilepas di akhir request, seperti upstream.
//! - Method `unlock_doc` lewat `run_doc_method` tetap D-4 di `karat-desk/src/rest/mod.rs:controller_attr` (S-HTTP-21
//!   a; Submission Queue belum ada di `CONTROLLER_ATTRS`, milik S16/ORCH); badan method-nya ada di [`METHODS`].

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

/// Nama DocType.
pub const DOCTYPE: &str = "Submission Queue";
/// Job `frappe.model.document.execute_action(__doctype, __name, __action, **kwargs)`.
pub const EXECUTE_ACTION: &str = "frappe.model.document.execute_action";
/// Method `get_latest_submissions(doctype, docname)`.
pub const GET_LATEST_SUBMISSIONS: &str =
    "frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions";
/// Method `unlock_document(doctype, name)` (juga `server_action` tombol "Force Unlock").
pub const UNLOCK_DOCUMENT: &str = "frappe.model.document.unlock_document";
/// `DOCUMENT_LOCK_EXPIRY = 3 * 60 * 60`.
pub const DOCUMENT_LOCK_EXPIRY: f64 = 10_800.0;
/// `DOCUMENT_LOCK_SOFT_EXPIRY = 30 * 60`.
pub const DOCUMENT_LOCK_SOFT_EXPIRY: f64 = 1_800.0;
/// `frappe.get_system_settings("submission_queue_timeout") or 600`.
pub const DEFAULT_TIMEOUT: u64 = 600;
/// Aksi antrean Submission Queue (`queue_action("background_submission", ...)`).
pub const BACKGROUND_SUBMISSION: &str = "background_submission";
/// Atribut instance yang dipasang `SubmissionQueue.insert` (`self.to_be_queued_doc`, `self.action_for_queuing`);
/// bukan kolom, jadi tidak ikut `db_insert` maupun `as_dict`.
const TO_BE_QUEUED_DOC: &str = "to_be_queued_doc";
const ACTION_FOR_QUEUING: &str = "action_for_queuing";
const STATUS_QUEUED: &str = "Queued";
const STATUS_FINISHED: &str = "Finished";
const STATUS_FAILED: &str = "Failed";
/// Pesan `check_if_locked`.
pub const LOCKED_MESSAGE: &str =
    "This document is currently locked and queued for execution. Please try again after some time.";

/// Event yang diklaim (manifest: `hooks` = `after_insert`; `overrides` = `insert`, lewat [`bind_insert`]).
pub const EVENTS: &[Event] = &[Event::AfterInsert];

/// Method kelas `@frappe.whitelist()`: `unlock_doc`.
pub const METHODS: &[(&str, DocMethod)] = &[("unlock_doc", unlock_doc_method)];

/// Controller Submission Queue.
pub struct SubmissionQueueController;

/// Daftarkan Submission Queue `Ported` di registri bawaan.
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
                        "SubmissionQueueController tidak mengklaim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Daftarkan method whitelisted dan job modul ini di registri komposisi (`karat_cli::registry`).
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

// --- Signature dan lock berkas ---

/// `str(x)` Python untuk nama dokumen (`None` -> `"None"`).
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

/// `file_lock.get_lock_path(signature)` = `get_site_path("locks", f"{name.lower()}.lock")`. `None` bila `Ctx` di luar
/// pipeline (uji tanpa direktori sites): tidak ada lock yang bisa ada.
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
    FrappeError::internal(format!("lock dokumen {}: {e}", path.display()))
}

/// `file_lock.lock_exists` + `lock_age`: umur detik (`time() - st_mtime`) bila berkas ada.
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

/// `file_lock.delete_lock`: `os.remove`, `OSError` ditelan.
fn delete_lock(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// `file_lock.create_lock` -> `touch_file` (`open(path, "a")` lalu `os.utime`). Direktori `locks` tidak dibuat
/// (dibuat `bench new-site`, `installer.py:make_site_dirs`); berkas yang muncul di antara cek dan buat dibiarkan
/// (`check_lock` True -> `False` tanpa galat).
fn create_lock(path: &Path) -> FrappeResult<()> {
    let file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(|e| io_error(path, &e))?;
    file.set_modified(SystemTime::now())
        .map_err(|e| io_error(path, &e))
}

/// Properti `Document.is_locked`: lock ada dan umurnya <= `DOCUMENT_LOCK_EXPIRY`.
pub fn is_locked(ctx: &Ctx, doctype: &str, name: &Value) -> FrappeResult<bool> {
    let Some(path) = lock_path(ctx, &get_signature(doctype, name)) else {
        return Ok(false);
    };
    Ok(lock_age(&path)?.is_some_and(|age| age <= DOCUMENT_LOCK_EXPIRY))
}

/// `Document.check_if_locked()` (`_save`, `discard`): `creation` falsy atau tidak ter-lock -> lolos; selain itu
/// `frappe.throw(..., title="Document Queued", primary_action=..., exc=DocumentLockedError)` dengan tombol "Force
/// Unlock" (`unlock_document`) bila umur lock > `DOCUMENT_LOCK_SOFT_EXPIRY`.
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

/// `frappe.local.locked_documents` di `Ctx` job: path lock yang dibuat [`lock`] selama job dan belum dilepas
/// [`unlock`]. Hook `after_job` `file_lock.release_document_locks` (`hooks.py:after_job`, dijalankan `execute_job`
/// di `finally` sesudah commit/rollback job) melepas semuanya; Karat melepasnya saat nilai ini dibuang bersama `Ctx`
/// job (akhir job, juga sebelum ulang deadlock yang membangun `Ctx` baru seperti `frappe.destroy`). Hanya dipasang di
/// `Ctx` job: request HTTP tidak melepas lock di akhir request.
///
/// Tiap path dicatat bersama `mtime` berkas saat lock dibuat dan hanya dihapus bila `mtime`-nya masih sama: upstream
/// `frappe.db.after_rollback.add(self.unlock)` sekaligus mengeluarkan dokumen dari `locked_documents`, sedangkan item
/// `after_rollback` Karat ([`FsUndo::Remove`]) hanya menghapus berkas, jadi tanpa pembanding ini lock yang dibuat
/// proses lain sesudah rollback ikut terhapus.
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

/// `Document.lock()` tanpa `timeout`: lock yang masih berlaku -> `DocumentLockedError` (tanpa pesan); lock kedaluwarsa
/// dihapus; lalu berkas lock dibuat dan dicatat di `locked_documents` (hanya `Ctx` job, [`LockedDocuments`]).
/// Mengembalikan path berkas.
pub fn lock(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<PathBuf> {
    let path = lock_path(ctx, &get_signature(doctype, name))
        .ok_or_else(|| FrappeError::internal("ServerPaths tidak terpasang (lock dokumen)"))?;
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

/// `Document.unlock()`: hapus berkas lock (tidak ada = no-op) dan keluarkan dari `locked_documents`.
pub fn unlock(ctx: &mut Ctx, doctype: &str, name: &Value) {
    let Some(path) = lock_path(ctx, &get_signature(doctype, name)) else {
        return;
    };
    delete_lock(&path);
    if let Some(locked) = ctx.ext.get_mut::<LockedDocuments>() {
        locked.0.retain(|(p, _)| p != &path);
    }
}

// --- Insert dan antrean ---

/// Argumen `SubmissionQueue.insert(to_be_queued_doc, action)` yang diteruskan [`queue_submission`] ke insert lewat
/// `ctx.ext` (bukan field dokumen, jadi dict klien tidak bisa memalsukannya).
#[derive(Debug, Clone)]
struct InsertArgs {
    to_be_queued_doc: Json,
    action: String,
}

/// Override `SubmissionQueue.insert(self, to_be_queued_doc, action)`, dipanggil `lifecycle::insert_with` sesudah
/// `shadow::reach(st, "insert")`: tanpa argumen dari [`queue_submission`] (mis. `frappe.client.insert`, REST POST)
/// -> `TypeError` dua argumen posisi hilang; dengan argumen: `self.status = "Queued"`, atribut instance, lalu
/// `super().insert(ignore_permissions=True)`.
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

/// Dict JSON dokumen yang diantre: `doctype`, semua field `__dict__` (termasuk `__islocal`, `localname`), dan baris
/// child per field Table (rekursif).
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

/// Bangun ulang dokumen dari [`doc_payload`] (unpickle `to_be_queued_doc` di worker).
async fn doc_from_payload(ctx: &mut Ctx, payload: &Json) -> FrappeResult<DocState> {
    let (Json::Object(m), Some(doctype)) = (
        payload,
        payload
            .get("doctype")
            .and_then(Json::as_str)
            .map(str::to_owned),
    ) else {
        return Err(FrappeError::internal(
            "to_be_queued_doc bukan dict dokumen (payload execute_action)",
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

/// `frappe.db.get_value("Submission Queue", {"ref_doctype", "ref_docname", "status": "Queued"})` (urutan bawaan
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

/// `queue_submission(doc, action, alert=True)`: Submission Queue `Queued` yang sudah ada untuk dokumen ini -> alert
/// oranye tanpa insert; selain itu `frappe.new_doc("Submission Queue")`, `ref_doctype`/`ref_docname`,
/// `queue.insert(doc, action)`, lalu alert hijau bila `alert`.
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
    // Argumen yang tidak terpakai (insert gagal sebelum `bind_insert`) tidak boleh bocor ke insert berikutnya.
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

/// Properti `queued_doc`: `getattr(self, "to_be_queued_doc", frappe.get_doc(self.ref_doctype, self.ref_docname))`.
/// Argumen bawaan `getattr` dievaluasi lebih dulu, jadi dokumen referensi selalu dimuat (`DoesNotExistError` bila
/// tidak ada) walau atributnya ada.
async fn load_ref(ctx: &mut Ctx, sq: &Document) -> FrappeResult<Document> {
    let doctype = sq.get("ref_doctype").map(pyval::cstr).unwrap_or_default();
    let name = sq.get("ref_docname").cloned().unwrap_or(Value::Null);
    match load::get_doc_by(ctx, &doctype, &name, false).await? {
        Some(loaded) => Ok(loaded.doc),
        None => Err(load::not_found(ctx, &doctype, &py_str(&name))),
    }
}

/// `after_insert` -> `queue_action("background_submission", to_be_queued_doc=self.queued_doc,
/// action_for_queuing=..., timeout=..., enqueue_after_commit=True)`: `check_if_locked` (Submission Queue sendiri),
/// `self.lock()` = `queued_doc.lock()` (dokumen yang diantre), `frappe.db.after_rollback.add(self.unlock)`, lalu
/// `enqueue(execute_action, __doctype, __name, __action, ...)` sesudah commit.
async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let payload = match st.doc.get(TO_BE_QUEUED_DOC) {
        Some(Value::Json(j)) => j.clone(),
        _ => {
            return Err(FrappeError::internal(
                "Submission Queue tanpa to_be_queued_doc (insert di luar queue_submission)",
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

/// `frappe.db.set_value("Submission Queue", name, values, update_modified=False)`: `UPDATE` tanpa hook dan tanpa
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

/// `frappe.db.commit()` di tengah job (item after-commit yang siap ikut dijalankan).
async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `frappe.db.rollback()` di tengah job (`after_rollback` seketika, G2A-2).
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
        if pyval::cstr(&doctype) != DOCTYPE || pyval::cstr(&action) != BACKGROUND_SUBMISSION {
            // Karat hanya meng-enqueue `execute_action` dari `SubmissionQueue.after_insert`.
            return Err(FrappeError::internal(format!(
                "execute_action {}.{} tidak di-enqueue Karat",
                pyval::cstr(&doctype),
                pyval::cstr(&action)
            )));
        }
        execute_action(ctx, &name, &kwargs).await?;
        Ok(None)
    })
}

/// `execute_action` untuk `Submission Queue`/`background_submission`: `doc = frappe.get_doc(...)`, `doc.unlock()`
/// (= `queued_doc.unlock()`, dokumen referensi dimuat ulang dari DB), `background_submission(**kwargs)`; exception di
/// luar `try` milik `background_submission` -> rollback lalu Comment "Action Failed"; terakhir `doc.notify_update()`.
async fn execute_action(
    ctx: &mut Ctx,
    name: &Value,
    kwargs: &Map<String, Json>,
) -> FrappeResult<()> {
    let Some(loaded) = load::get_doc_by(ctx, DOCTYPE, name, false).await? else {
        return Err(load::not_found(ctx, DOCTYPE, &py_str(name)));
    };
    let mut sq = DocState::from_loaded(loaded.doc, loaded.metas);
    let ref_doc = load_ref(ctx, &sq.doc).await?;
    unlock(ctx, &ref_doc.doctype, &doc_name_value(&ref_doc));
    if let Err(err) = background_submission(ctx, &mut sq, kwargs).await {
        if err.exc == ExcType::NotImplementedError {
            return Err(err);
        }
        rollback(ctx).await?;
        let msg = match ctx.message_log.last() {
            Some(m) => match &m.message {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            },
            None => format!("<pre><code>{err}</pre></code>"),
        };
        let text = format!("Action Failed<br><br>{msg}");
        let sq_name = doc_name_value(&sq.doc);
        crate::comment::add_comment(ctx, DOCTYPE, &sq_name, "Comment", Some(&text), None, None)
            .await?;
    }
    lifecycle::notify_update(ctx, &sq);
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
    // `self.update_job_id(get_current_job().id)`: set_value tanpa `modified`, lalu commit.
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

/// `time_diff_in_seconds(now(), self.created_at)` dibulatkan `cint` (potong ke nol).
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
                "creation Submission Queue bukan datetime naive: {creation:?}"
            )));
        }
    };
    let diff = (now - created).as_seconds_f64();
    // `cint(float)` = `int(float)`: potong ke nol.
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
    // `frappe.db.get_value("User", owner, "email")` None -> `make_notification_logs` tanpa penerima (tidak ada User
    // ber-email None), jadi job tanpa efek tidak di-enqueue.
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

/// Method dokumen `SubmissionQueue.unlock_doc()`: status bukan `Queued` -> `None`; selain itu `queued_doc.unlock()`
/// (dokumen referensi dimuat) lalu `frappe.msgprint("Document Unlocked")`.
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

/// `SubmissionQueue.unlock()` = `self.queued_doc.unlock()`: atribut `to_be_queued_doc` (dokumen yang baru diantre di
/// request yang sama) bila ada, selain itu dokumen referensi yang dimuat.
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
/// `doc.check_permission("write")`, `doc.unlock()` (Submission Queue: `queued_doc.unlock()`), lalu alert "Document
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

/// `format_tb(traceback)`: kosong/`None` -> `None`; selain itu baris terakhir `traceback.strip().split("\n")`.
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
        // `frappe.has_permission(doctype, "read", doc=docname, throw=True)`: nama int dimuat apa adanya
        // (`frappe.get_doc(meta.name, 5)`, perbandingan numerik MariaDB); int 0 falsy = cek tingkat DocType.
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

/// Properti `SubmissionQueue.created_at` = `self.creation` (penyedia [`crate::virtuals`]).
pub fn created_at_field<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
) -> BoxFuture<'a, FrappeResult<Value>> {
    Box::pin(async move { Ok(doc.get("creation").cloned().unwrap_or(Value::Null)) })
}

/// Properti `SubmissionQueue.enqueued_by` = `self.owner` (penyedia [`crate::virtuals`]).
pub fn enqueued_by_field<'a>(
    _ctx: &'a mut Ctx,
    doc: &'a Document,
) -> BoxFuture<'a, FrappeResult<Value>> {
    Box::pin(async move { Ok(doc.get("owner").cloned().unwrap_or(Value::Null)) })
}

// --- SHA-224 ---
//
// `karat-doc` belum bergantung pada crate `sha2` (dependency workspace yang sudah tercatat di `docs/deps.md`; manifest
// crate milik ORCH, M5-D22 e): SHA-224 (FIPS 180-4 bagian 6.3, inti SHA-256 dengan nilai awal sendiri dan keluaran 28
// byte) ditulis di sini untuk nama berkas lock (`usedforsecurity=False` upstream), diuji dengan vektor NIST. Permintaan
// ORCH di handoff-s20: ganti dengan `sha2::Sha224` bila `sha2.workspace = true` ditambahkan ke `karat-doc`.

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const SHA224_IV: [u32; 8] = [
    0xc105_9ed8,
    0x367c_d507,
    0x3070_dd17,
    0xf70e_5939,
    0xffc0_0b31,
    0x6858_1511,
    0x64f9_8fa7,
    0xbefa_4fa4,
];

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for (wi, chunk) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *wi = u32::from_be_bytes(*chunk);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *s = s.wrapping_add(v);
    }
}

/// SHA-224 hex huruf kecil (`hashlib.sha224(data).hexdigest()`).
pub fn sha224_hex(data: &[u8]) -> String {
    let mut state = SHA224_IV;
    let bit_len = u64::try_from(data.len())
        .unwrap_or(u64::MAX)
        .wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        sha256_compress(&mut state, block);
    }
    state
        .iter()
        .take(7)
        .flat_map(|w| w.to_be_bytes())
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Vektor NIST FIPS 180-4 (contoh SHA-224) dan pesan dua blok.
    #[test]
    fn sha224_vektor_nist() {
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
        // Batas padding satu/dua blok dan pesan panjang: `hashlib.sha224(b"a" * n).hexdigest()` (CPython host).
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
            assert_eq!(sha224_hex(&vec![b'a'; n]), hex, "panjang {n}");
        }
    }

    /// `get_signature` = `sha224(f"{doctype}:{name}")` (nilai pertama dihitung CPython host), `str(None)` = `"None"`,
    /// int apa adanya.
    #[test]
    fn signature_seperti_python() {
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
    fn format_tb_baris_terakhir() {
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
        // `strip()` membuang spasi tepi; baris kosong di tengah tetap dihitung.
        assert_eq!(format_tb(Some("  a\n\n")), Some("a".to_owned()));
    }

    #[test]
    fn payload_bolak_balik_field_dan_child() {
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

    /// Lock berkas: tidak ada -> buat; masih berlaku -> `DocumentLockedError`; umur di atas 3 jam -> dianggap tidak
    /// ter-lock dan diganti; `unlock` menghapus.
    #[test]
    fn umur_lock_dan_kedaluwarsa() {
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
        // Hapus yang tidak ada tidak gagal (`OSError` ditelan).
        delete_lock(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_documents_dilepas_saat_dibuang() {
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
        // `after_rollback` menghapus b.lock, lalu proses lain me-lock dokumen yang sama (mtime lain).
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
