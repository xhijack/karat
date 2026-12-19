//! Operasi dokumen untuk API tulis (M3 S13, `docs/m3/interfaces.md` bagian 9 `ops`):
//!
//! - [`new_doc_with`]: `frappe.new_doc(doctype, **kwargs)` (`model/document.py:new_doc`,
//!   `model/create_new.py:get_new_doc`), dengan kwargs `parent_doc`, `parentfield`, `as_dict` yang ditelan;
//! - [`get_doc_for_update`]: `frappe.get_doc(doctype, name, for_update=True)`;
//! - `DocState::update`: `Document.update(d)`;
//! - [`run_whitelisted`] / [`run_method_on`]: `Document.run_method(method, **kwargs)` untuk method `Document` yang
//!   di-whitelist (`submit`, `cancel`, `discard`, `add_comment`) dan method whitelisted controller yang di-port,
//!   dipakai `execute_doc_method` dan `run_doc_method` (signature: [`method_params`], G3-fix-u K-M5-45 a);
//! - [`check_if_latest`]: `doc.check_if_latest()` eksplisit `run_doc_method`.

use crate::{DocState, defaults, lifecycle, load, pyval, shadow};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Hasil `frappe.new_doc(...)`. Bentuk varian mengikuti kontrak `interfaces.md` bagian 9 (nilai sekali pakai yang
/// langsung dibongkar pemanggil, jadi ukuran varian tidak relevan).
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum NewDoc {
    /// `Document` baru (template + kwargs).
    Doc(DocState),
    /// `as_dict` truthy: `get_new_doc` mengembalikan `frappe._dict`, bukan `Document`. Atribut apa pun yang dibaca
    /// pemanggil (mis. `.insert`) adalah `_dict.get(nama)`; lihat [`not_callable`].
    AsDict,
}

/// `TypeError: '<tipe>' object is not callable` untuk `frappe._dict(...).<attr>()` (`_dict.__getattr__ = dict.get`):
/// `value` = isi key bernama atribut itu di kwargs (None bila tidak ada).
pub fn not_callable(value: Option<&Json>) -> FrappeError {
    let t = value.map_or("NoneType", karat_db::query::py::type_name);
    FrappeError::new(ExcType::TypeError, format!("'{t}' object is not callable"))
}

/// `ImportError` `get_controller(doctype)` untuk DocType yang tidak ada (`load_doctype_module(doctype, "Core")`).
async fn import_error(ctx: &mut Ctx, doctype: &str) -> FrappeError {
    match karat_meta::modules::doctype_package(ctx, "Core", doctype).await {
        Ok(Some(package)) => FrappeError::new(
            ExcType::ImportError,
            format!(
                "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
            ),
        ),
        Ok(None) => FrappeError::not_implemented(format!(
            "modul DocType {doctype:?} di luar pipeline request"
        )),
        Err(e) => e.into(),
    }
}

/// `frappe.get_meta(doctype)` di jalur `get_doc`/`new_doc`: `get_controller` dijalankan lebih dulu upstream, jadi
/// DocType yang tidak ada menjadi `ImportError`, bukan `DoesNotExistError`.
async fn meta_or_import_error(
    ctx: &mut Ctx,
    doctype: &str,
) -> FrappeResult<std::sync::Arc<karat_core::DocMeta>> {
    match karat_meta::get_meta(ctx, doctype).await {
        Ok(m) => Ok(m),
        Err(e) => {
            let e: FrappeError = e.into();
            if e.exc.is_a(ExcType::DoesNotExistError) {
                return Err(import_error(ctx, doctype).await);
            }
            Err(e)
        }
    }
}

/// `frappe.new_doc(doctype, *, parent_doc=None, parentfield=None, as_dict=False, **kwargs)` dengan `data` sebagai
/// kwargs (`create_doc` v1/v2: `doctype` sudah di-pop pemanggil).
///
/// `get_new_doc`: template (`make_new_doc`, `ImportError` untuk DocType tak dikenal), lalu
/// `set_dynamic_default_values(doc, parent_doc, parentfield)`. `parent_doc` dari body selalu objek JSON, bukan
/// `Document`: bila truthy, `parent_doc.get(<ref>)` (field berdefault `:DocType`) atau `parent_doc.name` gagal
/// dengan `AttributeError` (dict punya `get` sehingga lookup default dinamisnya tetap dijalankan dulu).
/// `parentfield` truthy masuk template. `as_dict` truthy -> [`NewDoc::AsDict`]. Selain itu
/// `frappe.get_doc(template).update(kwargs)`.
pub async fn new_doc_with(
    ctx: &mut Ctx,
    doctype: &str,
    mut data: Map<String, Json>,
) -> FrappeResult<NewDoc> {
    let parent_doc = data.shift_remove("parent_doc");
    let parentfield = data.shift_remove("parentfield");
    let as_dict = data.shift_remove("as_dict");
    let meta = meta_or_import_error(ctx, doctype).await?;
    let mut template = defaults::new_doc_template(ctx, &meta).await?;
    if let Some(parent) = parent_doc.filter(karat_core::pystr::truthy) {
        let dynamic = meta.fields.iter().any(|df| {
            df.get_str("default")
                .is_some_and(|d| d.starts_with(':') && df.fieldname().is_some())
        });
        let t = karat_db::query::py::type_name(&parent);
        if let Json::Object(fields) = &parent {
            if dynamic {
                // `parent_doc.get(ref_fieldname)` lalu `frappe.db.get_value(...)` untuk setiap default `:DocType`.
                let mut p = Document::new(t);
                for (k, v) in fields {
                    p.set(k.clone(), pyval::from_json(v));
                }
                defaults::new_doc_template_for(ctx, &meta, Some(&p), None).await?;
            }
        } else if dynamic {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{t}' object has no attribute 'get'"),
            ));
        }
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{t}' object has no attribute 'name'"),
        ));
    }
    if let Some(pf) = parentfield.filter(karat_core::pystr::truthy) {
        template.insert("parentfield".into(), pyval::from_json(&pf));
    }
    if as_dict.as_ref().is_some_and(karat_core::pystr::truthy) {
        return Ok(NewDoc::AsDict);
    }
    let mut st = DocState::from_values(ctx, doctype, template).await?;
    st.update(ctx, &data).await?;
    Ok(NewDoc::Doc(st))
}

/// `frappe.get_doc(doctype, name, for_update=True)`: `get_controller` (`ImportError` untuk DocType tak dikenal),
/// lalu `load_from_db` dengan `FOR UPDATE` (induk dan child). Tidak ada -> `DoesNotExistError`
/// "`{doctype} {name} not found`" ber-`doctype`.
///
/// Single: nama str/int yang diminta dipertahankan seperti `rest::get_doc` (review G2 B-2, verifikasi tulis G3):
/// `Document.__init__` memasang `self.name = args[1]`, `load_from_db` Single hanya menimpa key yang ada di tabSingles,
/// lalu `update_single` (`model/document.py` 1020-1035) menulis `name` itu ke tabSingles. Oracle: `PUT
/// /api/resource/KT Single V4/x` menyimpan baris `name` = `x`. Nama bertipe lain untuk Single tetap nama DocType.
pub async fn get_doc_for_update(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
) -> FrappeResult<DocState> {
    let meta = meta_or_import_error(ctx, doctype).await?;
    let key = match name {
        Json::String(s) => Value::from(s.as_str()),
        Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
        _ if meta.issingle() => Value::from(doctype),
        other => {
            // STUB S-HTTP-21: `frappe.get_doc(doctype, name, for_update=True)` dengan nama selain str/int (tepi
            // FR-API-1; jalur REST selalu memberi str dari path).
            return Err(FrappeError::not_implemented(format!(
                "get_doc for_update dengan nama bertipe {}",
                karat_db::query::py::type_name(other)
            )));
        }
    };
    match load::get_doc_by(ctx, doctype, &key, true).await? {
        Some(loaded) => Ok(DocState::from_loaded(loaded.doc, loaded.metas)),
        None => {
            let shown = match name {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            };
            Err(load::not_found(ctx, doctype, &shown))
        }
    }
}

impl DocState {
    /// `Document.update(d)` (`model/document.py` 2373–2398): key di luar `RESERVED_KEYWORDS` masuk `__dict__`
    /// (nilai JSON menjadi objek Python, [`pyval::from_json`]); field Table yang disebut diganti barisnya.
    pub async fn update(&mut self, _ctx: &mut Ctx, data: &Map<String, Json>) -> FrappeResult<()> {
        let values = data
            .iter()
            .map(|(k, v)| (k.clone(), pyval::from_json(v)))
            .collect();
        shadow::note_table_rows(self, data);
        crate::child::update_values(&mut self.doc, &self.metas, values)
    }

    /// Dokumen menerima key klien lewat [`DocState::update`] lalu `insert()` (`direct_insert`, `create_doc` REST)
    /// atau `save()`: key yang menutupi method `Document` diperiksa dengan urutan jalur `savedocs` ([`shadow`]).
    /// `insert()` langsung tidak pernah memanggil `save`/`_save`, jadi kedua key itu dibuang dari dokumen (tidak
    /// terlihat di DB maupun `as_dict`).
    pub fn mark_client_keys(&mut self, direct_insert: bool) {
        self.from_client = true;
        if direct_insert {
            self.doc.fields.shift_remove("save");
            self.doc.fields.shift_remove("_save");
            // `frappe.new_doc(doctype, **data)`: method konstruksi sudah dipanggil sebelum key klien terpasang
            // (temuan review L1a-41).
            self.shadow_path = Some(shadow::Path::RestCreate);
        } else {
            // `get_doc` dari DB lalu `update(data)` dan `save()`.
            self.shadow_path = Some(shadow::Path::LoadedUpdate);
        }
    }
}

/// Hasil `doc.run_method(method, ...)` untuk method `Document` yang di-whitelist.
#[derive(Debug, Clone, PartialEq)]
pub enum RunResult {
    /// `None` (mis. `discard`).
    None,
    /// Dokumen itu sendiri (`submit`/`cancel` mengembalikan `self.save()`): diserialisasi pemanggil saat respons
    /// dibangun (v1 `as_dict(no_nulls=True)`).
    SelfDoc,
    /// Nilai lain (komposisi `add_to_return_value` hook).
    Value(Json),
}

/// `Document.run_method(method, **kwargs)` (`model/document.py` 1562–1584) untuk method `Document` yang
/// di-whitelist dan sudah di-port: `submit`, `cancel` (mengembalikan `self`), `discard` (`None`), serta method
/// whitelisted kelas controller yang di-port (`DocController::methods`, mis. `File.optimize_file`).
///
/// - binding argumen lebih dulu ([`run_method_binding_error`]): kwargs `self`/`method` bentrok dengan parameter
///   posisi `run_method`;
/// - `method` diawali `_` -> `Exception`;
/// - key kwargs lain ditolak method tanpa parameter (`Document.submit() got an unexpected keyword argument ...`);
///   method berparameter ([`method_params`]: `Role.replicate_role`, `Document.add_comment`) menerima kwargs dan
///   memeriksa sendiri tipe (`validate_argument_types` whitelist) lalu binding CPython (G3-fix-u, K-M5-45 a);
/// - `Document.hook`: `doc_events[doctype][method]` + `doc_events["*"][method]`, lalu `run_notifications`,
///   `run_webhooks`, `run_server_script_for_doc_event`, `run_automations` (untuk nama method selain event hanya
///   Notification `Method` yang bisa aktif: pagar konfigurasi aktif seperti `dispatch::run_method`).
pub async fn run_method_on(
    ctx: &mut Ctx,
    st: &mut DocState,
    method: &str,
    kwargs: Map<String, Json>,
) -> FrappeResult<RunResult> {
    if let Some(err) = run_method_binding_error(&kwargs) {
        return Err(err);
    }
    if method.starts_with('_') {
        return Err(FrappeError::new(
            ExcType::Exception,
            "Run method is for hooks, avoid usage on internal methods",
        ));
    }
    // Method whitelisted kelas controller yang di-port (`DocController::methods`, mis. `File.optimize_file`, review
    // G4 A-1); kelas controller menimpa `Document` di MRO.
    let controller_method = controller_method(st, method);
    if controller_method.is_none()
        && !matches!(method, "submit" | "cancel" | "discard" | "add_comment")
    {
        // STUB S-HTTP-21: method `Document` whitelisted lain (`rename` M7) dan method controller yang belum di-port
        // (M6) belum dijalankan.
        return Err(FrappeError::not_implemented(format!(
            "run_method {}.{method}",
            st.doc.doctype
        )));
    }
    let Some(params) = method_params(&st.doc.doctype, method, controller_method.is_some()) else {
        // STUB S-HTTP-21: method controller yang di-port tanpa baris signature di `method_params`.
        return Err(FrappeError::not_implemented(format!(
            "run_method {}.{method} (signature)",
            st.doc.doctype
        )));
    };
    if params.is_empty()
        && let Some(key) = kwargs.keys().next()
    {
        let class = if controller_method.is_some() {
            st.doc.doctype.replace([' ', '-'], "")
        } else {
            "Document".to_owned()
        };
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("{class}.{method}() got an unexpected keyword argument '{key}'"),
        ));
    }
    // `Document.hook(fn)`: handler `doc_events` untuk nama method ini dijalankan setelah method-nya.
    let doctype = st.doc.doctype.clone();
    let hooks = crate::guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let handler = [doctype.as_str(), "*"].iter().find_map(|key| {
        doc_events
            .and_then(|d| d.get(*key))
            .and_then(|m| m.get(method))
            .filter(|h| karat_core::pystr::truthy(h))
            .cloned()
    });
    if let Some(h) = handler {
        // STUB S-HTTP-21: handler `doc_events` untuk nama method whitelisted (`submit`/`cancel`/`discard`);
        // upstream menjalankannya setelah method (hasilnya digabung `add_to_return_value`).
        return Err(FrappeError::not_implemented(format!(
            "doc_events {doctype}.{method}: {h}"
        )));
    }
    let out = match (controller_method, method) {
        (Some(f), _) => match f(ctx, st, kwargs).await? {
            Some(v) => RunResult::Value(v),
            None => RunResult::None,
        },
        (None, "add_comment") => RunResult::Value(add_comment_method(ctx, st, &kwargs).await?),
        (None, "submit") => {
            lifecycle::submit(ctx, st).await?;
            RunResult::SelfDoc
        }
        (None, "cancel") => {
            lifecycle::cancel(ctx, st).await?;
            RunResult::SelfDoc
        }
        (None, _) => {
            lifecycle::discard(ctx, st).await?;
            RunResult::None
        }
    };
    // `run_notifications(method)`: Notification `Method` bisa cocok; webhook, Server Script, dan otomasi hanya
    // untuk nama event.
    let config = crate::guard::active_config(ctx, &doctype).await?;
    if config.has(crate::guard::Source::Notification) {
        return Err(crate::guard::config_not_implemented(
            &doctype,
            crate::guard::Source::Notification,
        ));
    }
    Ok(out)
}

/// Method whitelisted kelas controller yang di-port untuk `method` (`DocController::methods`; kelas controller
/// menimpa `Document` di MRO).
fn controller_method(st: &DocState, method: &str) -> Option<crate::controller::DocMethod> {
    match crate::controller::registry().status(st.meta()) {
        crate::controller::Status::Ported(c) => c
            .methods()
            .iter()
            .find(|(n, _)| *n == method)
            .map(|(_, f)| *f),
        _ => None,
    }
}

/// [`method_params`] untuk method yang akan dijalankan [`run_method_on`] atas `st` (`inspect.signature(method_obj)`
/// `handler.py:run_doc_method`; `None` = belum dijalankan Karat, D-4 di [`run_method_on`]).
pub fn doc_method_params(st: &DocState, method: &str) -> Option<&'static [&'static str]> {
    method_params(
        &st.doc.doctype,
        method,
        controller_method(st, method).is_some(),
    )
}

/// Parameter method whitelisted selain `self` (`inspect.signature` upstream, urutan deklarasi) untuk method controller
/// yang di-port (`DocController::methods`) dan method `Document` yang dijalankan [`run_method_on`]. Dipakai
/// `handler.py:run_doc_method` (v1: tanpa parameter -> `run_method(method)`, parameter `args` atau `args` bukan dict
/// -> satu argumen posisional, selain itu `**args`) dan `api/v2.py:get_newargs` (key di luar parameter dibuang).
/// `None` = signature belum dicatat (fail-closed D-4 S-HTTP-21 a).
pub fn method_params(
    doctype: &str,
    method: &str,
    controller: bool,
) -> Option<&'static [&'static str]> {
    if !controller {
        // `model/document.py`: `submit`/`cancel`/`discard(self)` (1665-1679), `add_comment` (2065-2072).
        return match method {
            "submit" | "cancel" | "discard" => Some(&[]),
            "add_comment" => Some(&["comment_type", "text", "comment_email", "comment_by"]),
            _ => None,
        };
    }
    match (doctype, method) {
        // `role.py:Role.replicate_role(self, cur_role: str, new_role: str)` (91-92).
        ("Role", "replicate_role") => Some(&["cur_role", "new_role"]),
        // `user.py:populate_role_profile_roles(self)`, `file.py:optimize_file(self)`,
        // `submission_queue.py:unlock_doc(self)`, method `customize_form.py` (semuanya hanya `self`).
        ("User", "populate_role_profile_roles")
        | ("File", "optimize_file")
        | ("Submission Queue", "unlock_doc")
        | (
            "Customize Form",
            "fetch_to_customize" | "save_customization" | "reset_to_defaults" | "reset_layout"
            | "trim_table",
        ) => Some(&[]),
        _ => None,
    }
}

/// Pesan PermissionError DEV-58 untuk `comment_type` selain "Comment" dari pemanggil selain Administrator.
pub fn add_comment_type_denied(comment_type: &str) -> String {
    format!("Not permitted to add a comment of type {comment_type}")
}

/// DEV-58 (K-M5-71, U5 K12; review G4 G4B-4), fail-safe: `Document.add_comment` lewat pintu whitelisted
/// (`run_doc_method` v1/v2, REST `execute_doc_method` v1/v2; semuanya lewat [`run_method_on`]) untuk pemanggil selain
/// Administrator menolak `comment_type` selain "Comment" (PermissionError sebelum tulisan apa pun) dan memaksa
/// `comment_email` = user sesi dan `comment_by` = `get_fullname()` user sesi, seperti
/// `frappe/desk/form/utils.py:add_comment` (27-50). Upstream `model/document.py:Document.add_comment` (2066-2087)
/// memakai ketiga nilai dari klien dengan `ignore_permissions`, dan `handler.py:run_doc_method` cukup izin read,
/// sehingga pembaca dokumen bisa menulis Comment atas nama user lain. Administrator tetap paritas (nilai klien).
async fn add_comment_author(
    ctx: &mut Ctx,
    comment_type: &str,
    comment_email: Option<&str>,
    comment_by: Option<&str>,
) -> FrappeResult<(Option<String>, Option<String>)> {
    if ctx.user == "Administrator" {
        return Ok((
            comment_email.map(str::to_owned),
            comment_by.map(str::to_owned),
        ));
    }
    if comment_type != "Comment" {
        return Err(ctx.throw(
            ExcType::PermissionError,
            add_comment_type_denied(comment_type),
        ));
    }
    let user = ctx.user.clone();
    let full_name = karat_auth::feed::get_fullname(ctx, &user).await?;
    Ok((Some(user), Some(full_name)))
}

/// `Document.add_comment(self, comment_type: str = "Comment", text: str | None = None, comment_email: str | None =
/// None, comment_by: str | None = None)` (`model/document.py` 2065-2087) lewat `run_method`: `validate_argument_types`
/// whitelist lebih dulu (urutan anotasi), lalu binding CPython, lalu insert Comment `ignore_permissions` (hasilnya
/// `Document` Comment, diserialisasi `as_dict(no_nulls=True)` oleh `json_handler`).
async fn add_comment_method(
    ctx: &mut Ctx,
    st: &mut DocState,
    kwargs: &Map<String, Json>,
) -> FrappeResult<Json> {
    const PARAMS: [&str; 4] = ["comment_type", "text", "comment_email", "comment_by"];
    if let Some(v) = kwargs.get("comment_type")
        && !v.is_string()
    {
        return Err(FrappeError::new(
            ExcType::FrappeTypeError,
            format!(
                "Argument 'comment_type' in 'frappe.model.document.Document.add_comment' should be of type 'str' but \
                 got '{}' instead.",
                karat_db::query::py::type_name(v)
            ),
        ));
    }
    // `text`/`comment_email`/`comment_by: str | None = None`: tipe gabungan `Union[str | None, NoneType]`, nama
    // `qualified_name` = `str | None` (modul `typing`, diamati di image oracle v16.63.1, Python 3.14).
    for k in &PARAMS[1..] {
        if let Some(v) = kwargs.get(*k)
            && !(v.is_string() || v.is_null())
        {
            return Err(FrappeError::new(
                ExcType::FrappeTypeError,
                format!(
                    "Argument '{k}' in 'frappe.model.document.Document.add_comment' should be of type 'str | None' \
                     but got '{}' instead.",
                    karat_db::query::py::type_name(v)
                ),
            ));
        }
    }
    if let Some(key) = kwargs.keys().find(|k| !PARAMS.contains(&k.as_str())) {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("Document.add_comment() got an unexpected keyword argument '{key}'"),
        ));
    }
    let text_of = |k: &str| kwargs.get(k).and_then(Json::as_str);
    let comment_type = text_of("comment_type").unwrap_or("Comment");
    let (comment_email, comment_by) = add_comment_author(
        ctx,
        comment_type,
        text_of("comment_email"),
        text_of("comment_by"),
    )
    .await?;
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doctype = st.doc.doctype.clone();
    let comment = crate::comment::add_comment(
        ctx,
        &doctype,
        &name,
        comment_type,
        text_of("text"),
        comment_email.as_deref(),
        comment_by.as_deref(),
    )
    .await?;
    Ok(Json::Object(crate::as_dict(
        &comment.doc,
        &comment.metas,
        crate::AsDict { no_nulls: true },
    )?))
}

/// Binding argumen CPython untuk `doc.run_method(method, **kwargs)` (signature `model/document.py:
/// Document.run_method(self, method, *args, **kwargs)`, temuan review L3-05): `self` dan `method` sudah terisi
/// secara posisi, jadi key kwargs **pertama** menurut urutannya yang sama dengan salah satunya menjadi
/// `TypeError: Document.run_method() got multiple values for argument '<key>'` sebelum badan method berjalan. Key
/// lain (termasuk yang lebih dulu) masuk `**kwargs` dan tidak dilaporkan di sini.
pub fn run_method_binding_error(kwargs: &Map<String, Json>) -> Option<FrappeError> {
    let key = kwargs
        .keys()
        .find(|k| matches!(k.as_str(), "self" | "method"))?;
    Some(FrappeError::new(
        ExcType::TypeError,
        format!("Document.run_method() got multiple values for argument '{key}'"),
    ))
}

/// Kontrak `interfaces.md` bagian 9: [`run_method_on`] dengan dokumen itu sendiri diserialisasi
/// `as_dict(no_nulls=True)` (bentuk `frappe.response` untuk `Document`).
pub async fn run_whitelisted(
    ctx: &mut Ctx,
    st: &mut DocState,
    method: &str,
    kwargs: Map<String, Json>,
) -> FrappeResult<Option<Json>> {
    Ok(match run_method_on(ctx, st, method, kwargs).await? {
        RunResult::None => None,
        RunResult::Value(v) => Some(v),
        RunResult::SelfDoc => Some(Json::Object(crate::as_dict(
            &st.doc,
            &st.metas,
            crate::AsDict { no_nulls: true },
        )?)),
    })
}

/// `doc.check_if_latest()` yang dipanggil langsung oleh `handler.py:run_doc_method` dan `api/v2.py:run_doc_method`
/// (`document.py` 1361–1392) sebelum method dijalankan: `load_doc_before_save(raise_exception=True)`, `_action`
/// default `save`, perbandingan `modified` DB dengan `_original_modified`, lalu `check_docstatus_transition`. Satu
/// implementasi dengan jalur simpan (`lifecycle.rs:check_if_latest`, K22).
pub async fn check_if_latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    lifecycle::check_if_latest(ctx, st).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn binding(kwargs: Json) -> Option<String> {
        let Json::Object(map) = kwargs else {
            panic!("bukan objek");
        };
        run_method_binding_error(&map).map(|e| {
            assert_eq!(e.exc, ExcType::TypeError);
            e.message
        })
    }

    #[test]
    fn binding_run_method_key_bentrok_pertama() {
        let msg = |k: &str| format!("Document.run_method() got multiple values for argument '{k}'");
        assert_eq!(binding(json!({})), None);
        assert_eq!(binding(json!({"x": 1, "y": 2})), None);
        assert_eq!(binding(json!({"self": 1})), Some(msg("self")));
        assert_eq!(binding(json!({"x": 1, "self": 1})), Some(msg("self")));
        assert_eq!(
            binding(json!({"method": 2, "self": 1})),
            Some(msg("method"))
        );
        assert_eq!(binding(json!({"self": 1, "method": 2})), Some(msg("self")));
        assert_eq!(binding(json!({"y": 0, "method": "x"})), Some(msg("method")));
    }

    #[test]
    fn pesan_tidak_bisa_dipanggil() {
        assert_eq!(
            not_callable(None).message,
            "'NoneType' object is not callable"
        );
        assert_eq!(
            not_callable(Some(&json!("x"))).message,
            "'str' object is not callable"
        );
        assert_eq!(
            not_callable(Some(&json!(1.5))).message,
            "'float' object is not callable"
        );
        assert_eq!(not_callable(Some(&json!(null))).exc, ExcType::TypeError);
    }
}
