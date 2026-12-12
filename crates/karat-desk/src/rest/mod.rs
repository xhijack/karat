//! REST API baca (FR-API-1/2): handler endpoint `frappe/api/v1.py` dan `frappe/api/v2.py` yang didaftarkan ke
//! router `karat-http` lewat [`karat_http::Registry::api_endpoint`] (docs/m2/api.md 2.6-2.20).
//!
//! - [`v1`]: `document_list` (`/api/resource/<dt>`), `read_doc` (+ `expand_links`), `execute_doc_method`.
//! - [`v2`]: `document_list` (mode qb, `has_next_page`), `read_doc`, `copy_doc`, `get_meta`, `count`,
//!   `/method/<doctype>/<method>`, `logout`, `execute_doc_method`, discovery.
//! - [`expand`]: `utils/data.py:attach_expanded_links` (dipakai juga `frappe.client.get_list`).
//! - [`write`]: `create_doc`/`update_doc` v1 dan v2 (M3 S13).

pub mod document_methods;
pub mod expand;
pub mod v1;
pub mod v2;
pub mod write;

use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_doc::load::Loaded;
use serde_json::Value as Json;

/// Argumen `frappe.get_doc(doctype, ...)`.
#[derive(Debug, Clone, PartialEq)]
pub enum DocTarget {
    /// `frappe.get_doc(doctype)` (nama = None untuk DocType biasa; Single memuat dokumennya).
    Single,
    /// Nama `str | int` (`SELECT * ... WHERE name = %s`).
    Name(Json),
    /// Filter dict/list (`frappe.db.get_value(doctype, filters, "*")`, `ORDER BY creation DESC LIMIT 1`).
    Filters(Json),
}

impl DocTarget {
    /// Argumen kedua `frappe.get_doc` dari nilai JSON (hasil `frappe.parse_json`).
    pub fn from_json(v: Json) -> Self {
        match v {
            Json::Object(_) | Json::Array(_) => DocTarget::Filters(v),
            other => DocTarget::Name(other),
        }
    }
}

/// `str(name)` Python untuk pesan `{doctype} {name} not found`.
fn name_repr(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => karat_doc::pyval::py_repr_json(other).unwrap_or_else(|| other.to_string()),
    }
}

/// `frappe.throw(_("{0} {1} not found"), DoesNotExistError(doctype=doctype))` (`Document.load_from_db`).
pub fn not_found(doctype: &str, name: &Json) -> FrappeError {
    FrappeError::throw(
        ExcType::DoesNotExistError,
        format!("{doctype} {} not found", name_repr(name)),
    )
    .with_doctype(doctype)
}

/// `frappe.get_doc(doctype, target)`: `get_controller(doctype)` dulu (DocType tak dikenal -> `ImportError` modul
/// `frappe.core.doctype.<scrub>`, `model/document.py:import_controller` dengan module default `Core`), lalu
/// `load_from_db` (tidak ada -> `DoesNotExistError` ber-`doctype`). Single: nama string/int yang diminta diteruskan
/// (`Document.__init__` memasang `self.name = args[1]`, lalu `init_from_dict(get_singles_dict)` hanya menimpa key yang
/// ada, `model/document.py:load_from_db` 498-505), jadi tabSingles tanpa baris `name` mempertahankan nama permintaan
/// (review G2 B-2; [`karat_doc::load::get_doc_by`], L1e-02); tanpa nama (`get_doc_str(doctype)`) nama None; filter
/// memakai nama DocType. Baris `name` di tabSingles (Single yang pernah disimpan) tetap menimpa nama itu.
pub async fn get_doc(ctx: &mut Ctx, doctype: &str, target: DocTarget) -> FrappeResult<Loaded> {
    let meta = match karat_meta::get_meta(ctx, doctype).await {
        Ok(m) => m,
        Err(e) => {
            let e: FrappeError = e.into();
            if e.exc.is_a(ExcType::DoesNotExistError) {
                return Err(import_error(ctx, doctype).await?);
            }
            return Err(e);
        }
    };
    let loaded = match &target {
        _ if meta.issingle() => {
            let requested = match &target {
                DocTarget::Name(Json::String(s)) => Value::from(s.as_str()),
                DocTarget::Name(Json::Number(n)) if n.as_i64().is_some() => {
                    Value::Int(n.as_i64().unwrap_or_default())
                }
                // `get_doc_str(doctype)` = `controller(doctype, None)`: nama None (oracle `frappe.client.get`
                // tanpa `name` pada KT Single V4 menjawab `name: null`).
                DocTarget::Single | DocTarget::Name(Json::Null) => Value::Null,
                // `frappe.get_doc(doctype, {filter})` memasang dict sebagai nama; tidak ditiru (masukan eksotis).
                _ => Value::from(doctype),
            };
            karat_doc::load::get_doc_by(ctx, doctype, &requested, false).await?
        }
        DocTarget::Single => None,
        DocTarget::Name(n) => match n {
            Json::String(s) => {
                karat_doc::load::get_doc_by(ctx, doctype, &Value::from(s.as_str()), false).await?
            }
            Json::Number(num) if num.as_i64().is_some() => {
                let i = num.as_i64().unwrap_or_default();
                karat_doc::load::get_doc_by(ctx, doctype, &Value::Int(i), false).await?
            }
            Json::Null => None,
            other => {
                // STUB S-HTTP-02: `frappe.get_doc` dengan nama bertipe lain (float, bool) di jalur REST.
                return Err(FrappeError::not_implemented(format!(
                    "frappe.get_doc dengan nama bertipe {}",
                    karat_db::query::py::type_name(other)
                )));
            }
        },
        DocTarget::Filters(f) => karat_doc::copy::get_doc_by_filters(ctx, doctype, f).await?,
    };
    match loaded {
        Some(l) => Ok(l),
        None => {
            let name = match target {
                DocTarget::Single => Json::Null,
                DocTarget::Name(n) | DocTarget::Filters(n) => n,
            };
            Err(not_found(doctype, &name))
        }
    }
}

/// `frappe.get_lazy_doc(doctype, name)`: `get_lazy_controller` (`frappe.get_meta(doctype)` dulu, lalu
/// `get_controller`), lalu baris dokumen tanpa child (`LazyDocument` memuat child saat atributnya diakses), jadi
/// child table virtual (mis. `User.active_sessions`) tidak tersentuh. Single memakai [`get_doc`].
///
/// DocType tak dikenal: `DoesNotExistError` "DocType X not found" dari `get_meta` apa adanya (temuan review M2
/// PERM-3), bukan `ImportError` seperti [`get_doc`] yang memanggil `get_controller` lebih dulu.
pub async fn get_lazy_doc(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
) -> FrappeResult<karat_core::Document> {
    let meta = karat_meta::get_meta(ctx, doctype)
        .await
        .map_err(FrappeError::from)?;
    if meta.issingle() || meta.is_virtual() || doctype == "DocType" {
        return Ok(get_doc(ctx, doctype, DocTarget::Name(name.clone()))
            .await?
            .doc);
    }
    karat_doc::controller::check_requested_name(ctx, doctype, &meta).await?;
    let value = match name {
        Json::String(s) => Value::from(s.as_str()),
        Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
        _ => return Err(not_found(doctype, name)),
    };
    let sql = format!(
        "SELECT * FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(&meta.name))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(&value)).await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(not_found(doctype, name));
    };
    let mut doc = karat_core::Document::new(meta.name.clone());
    doc.fields = row;
    Ok(doc)
}

/// `ImportError` dari `load_doctype_module(doctype, "Core")` untuk DocType yang tidak ada.
async fn import_error(ctx: &mut Ctx, doctype: &str) -> FrappeResult<FrappeError> {
    let Some(package) = karat_meta::modules::doctype_package(ctx, "Core", doctype).await? else {
        return Ok(FrappeError::not_implemented(format!(
            "modul DocType {doctype:?} di luar pipeline request"
        )));
    };
    Ok(FrappeError::new(
        ExcType::ImportError,
        format!(
            "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
        ),
    ))
}

/// `utils/data.py:sbool(x)`: string `true`/`1` -> True, `false`/`0` -> False (tanpa beda huruf), selain itu nilai
/// apa adanya.
pub fn sbool(v: &Json) -> Json {
    match v {
        Json::String(s) => match s.to_lowercase().as_str() {
            "true" | "1" => Json::Bool(true),
            "false" | "0" => Json::Bool(false),
            _ => v.clone(),
        },
        other => other.clone(),
    }
}

/// Error iterasi Python (`py::iterate`) sebagai exception Frappe.
pub fn py_err(e: karat_db::query::py::PyErr) -> FrappeError {
    karat_db::query::QueryError::from(e).into()
}

/// `frappe/__init__.py:is_whitelisted` untuk method `Document` yang tidak di-whitelist: 403 dengan pesan
/// `Function <strong>module.name</strong> is not whitelisted.` (judul `Method Not Allowed`).
pub fn not_whitelisted(ctx: &mut Ctx, module: &str, name: &str) -> FrappeError {
    let msg = format!(
        "<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>{module}.{name}</strong> is not whitelisted.</div>"
    );
    ctx.throw_with(
        MsgPrint::new(msg)
            .raise(ExcType::PermissionError)
            .indicator("red")
            .title("Method Not Allowed"),
    )
}

/// `AttributeError` dari `frappe/__init__.py:is_whitelisted(<nilai atribut>)`: nilai bukan fungsi lolos `method not
/// in whitelisted`, lalu pesan 403 membaca `method.__module__` (lalu `__name__`). Pesan per tipe Python diamati di
/// oracle (8-9 Des 2026). List/dict (baris child, JSON dari dict klien) tidak bisa di-hash ([`unhashable`]).
fn attr_not_function(method: &str, v: &Value) -> FrappeError {
    let (t, attr, hint) = match v {
        Value::Str(_) | Value::Json(Json::String(_)) => ("str", "__module__", "__mod__"),
        // `Document.docstatus` adalah properti `DocStatus(int)`: kelasnya punya `__module__`, tidak punya `__name__`.
        Value::Int(_) if method == "docstatus" => ("DocStatus", "__name__", "__ne__"),
        Value::Int(_) => ("int", "__module__", "__mod__"),
        Value::Json(Json::Number(n)) if n.is_i64() || n.is_u64() => {
            ("int", "__module__", "__mod__")
        }
        Value::Float(_) | Value::Json(Json::Number(_)) => ("float", "__module__", "__mod__"),
        Value::Json(Json::Bool(_)) => ("bool", "__module__", "__mod__"),
        Value::Date(_) => ("datetime.date", "__module__", "__reduce__"),
        Value::Datetime(_) => ("datetime.datetime", "__module__", "__reduce__"),
        Value::Time(_) => ("datetime.timedelta", "__module__", "__mod__"),
        Value::Null | Value::Json(Json::Null) => ("NoneType", "__module__", "__reduce__"),
        Value::Json(Json::Array(_)) => return unhashable("list"),
        Value::Json(Json::Object(_)) => return unhashable("dict"),
    };
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{t}' object has no attribute '{attr}'. Did you mean: '{hint}'?"),
    )
}

/// `TypeError` `method not in whitelisted` untuk nilai yang tidak bisa di-hash (`set.__contains__`).
fn unhashable(t: &str) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("cannot use '{t}' as a set element (unhashable type: '{t}')"),
    )
}

/// Hasil `getattr(doc, method)` dilihat dari `frappe.is_whitelisted(getattr(fn, "__func__", fn))`.
#[derive(Debug)]
pub enum DocAttr {
    /// Atribut tidak ada (kelas `Plain`): `getattr(doc, m, None)` None, `getattr(doc, m)` `AttributeError`.
    Missing,
    /// Properti atau atribut instance: kebenaran Python nilainya dan error `is_whitelisted(<nilai>)`.
    Value { truthy: bool, err: FrappeError },
    /// Fungsi `Document` yang tidak di-whitelist (`fn.__name__`).
    NotWhitelisted(&'static str),
    /// Method `Document` yang di-whitelist (`submit`, `cancel`, `discard`, `rename`, `add_comment`).
    Whitelisted,
}

/// `getattr(doc, method)` untuk `Document.is_whitelisted` dan `run_doc_method`. Urutan Python: properti kelas (data
/// descriptor: `meta`, `docstatus`, `parent_doc`) dulu, lalu `__dict__` (field, child table, key dict klien,
/// `flags`, `doctype`), lalu atribut kelas (fungsi `Document`, [`document_methods`]).
///
/// Dunder lain (`__class__`, `__doc__`, method dunder) dan atribut kelas controller yang tidak setara `Document`
/// adalah D-4 (S-HTTP-21).
pub fn doc_attr(doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<DocAttr> {
    let value = |truthy: bool, err: FrappeError| Ok(DocAttr::Value { truthy, err });
    match method {
        "meta" => {
            return value(
                true,
                FrappeError::new(
                    ExcType::AttributeError,
                    "'Meta' object has no attribute '__name__'. Did you mean: '__ne__'?",
                ),
            );
        }
        // Properti `DocStatus(self.__dict__.get("docstatus") or 0)`.
        "docstatus" => {
            let ds = doc.get("docstatus").cloned().unwrap_or(Value::Null);
            let n = karat_doc::docstatus::docstatus_from_value(&ds)?;
            return value(n != 0, attr_not_function(method, &Value::Int(n)));
        }
        // `flags` adalah `frappe._dict`: `getattr(flags, "__func__", flags)` = `_dict.get("__func__")` = None.
        "flags" => return value(true, attr_not_function(method, &Value::Null)),
        "doctype" => {
            let v = Value::from(doc.doctype.as_str());
            return value(!doc.doctype.is_empty(), attr_not_function(method, &v));
        }
        "dont_update_if_missing" => return value(false, unhashable("list")),
        "__dict__" => return value(true, unhashable("dict")),
        // `is_locked`: `file_lock.lock_exists(signature)` False (Karat tidak pernah membuat lock dokumen; antrean
        // `queue_in_background` D-4 S-DOC-18).
        "is_locked" => {
            return value(
                false,
                FrappeError::new(
                    ExcType::AttributeError,
                    "'bool' object has no attribute '__module__'. Did you mean: '__mod__'?",
                ),
            );
        }
        // `parent_doc`: `_parent_doc` tidak pernah dipasang `frappe.get_doc`.
        "parent_doc" => return value(false, attr_not_function(method, &Value::Null)),
        // `set(get_permitted_fields(...))` selalu memuat `default_fields` (tidak pernah kosong); `set in set`
        // dicari sebagai `frozenset`, lalu pesan 403 membaca `__module__`.
        "permitted_fieldnames" => {
            return value(
                true,
                FrappeError::new(
                    ExcType::AttributeError,
                    "'set' object has no attribute '__module__'. Did you mean: '__reduce__'?",
                ),
            );
        }
        // Atribut kelas `__module__` selalu teks.
        "__module__" => return value(true, attr_not_function(method, &Value::from("x"))),
        _ => {}
    }
    if let Some(rows) = doc.children.get(method) {
        return value(!rows.is_empty(), unhashable("list"));
    }
    if let Some(v) = doc.get(method) {
        return value(karat_doc::pyval::truthy(v), attr_not_function(method, v));
    }
    if meta.get_field(method).is_some() {
        // Field tanpa nilai di `__dict__` (mis. Table yang belum dimuat): `getattr` memberi None.
        return value(false, attr_not_function(method, &Value::Null));
    }
    if let Some((_, qual)) = document_methods::NOT_WHITELISTED
        .iter()
        .find(|(n, _)| *n == method)
    {
        return Ok(DocAttr::NotWhitelisted(qual));
    }
    if document_methods::WHITELISTED.contains(&method) {
        return Ok(DocAttr::Whitelisted);
    }
    if method.starts_with("__") {
        // STUB S-HTTP-21: dunder lain (`__class__`, `__doc__`, method dunder) diteruskan ke `is_whitelisted`.
        return Err(FrappeError::not_implemented(format!(
            "execute_doc_method atribut {method}"
        )));
    }
    if !matches!(
        karat_doc::controller::registry().status(meta),
        karat_doc::controller::Status::Plain
    ) {
        // STUB S-HTTP-21: atribut kelas controller (method whitelisted maupun tidak) belum dibaca dari controller.
        return Err(FrappeError::not_implemented(format!(
            "execute_doc_method {}.{method} (controller)",
            meta.name
        )));
    }
    Ok(DocAttr::Missing)
}

/// `frappe.is_whitelisted(fn)` untuk fungsi `Document` yang ditemukan [`doc_attr`]: 403 untuk fungsi yang tidak
/// di-whitelist; method yang di-whitelist (semua tanpa `allow_guest`) ditolak bagi Guest, dengan `SessionExpired`
/// bila sesi Guest berasal dari sid kedaluwarsa.
fn is_whitelisted_fn(ctx: &mut Ctx, attr: DocAttr, method: &str) -> FrappeResult<()> {
    match attr {
        DocAttr::NotWhitelisted(qual) => Err(not_whitelisted(ctx, "frappe.model.document", qual)),
        DocAttr::Whitelisted if ctx.is_guest() => {
            if ctx
                .response
                .get("session_expired")
                .is_some_and(karat_core::pystr::truthy)
            {
                return Err(FrappeError::new(ExcType::SessionExpired, ""));
            }
            Err(not_whitelisted(ctx, "frappe.model.document", method))
        }
        DocAttr::Whitelisted => Ok(()),
        DocAttr::Value { err, .. } => Err(err),
        DocAttr::Missing => Err(FrappeError::http_not_found(format!(
            "Method {method} not found"
        ))),
    }
}

/// `Document.is_whitelisted(method)` (`model/document.py`): `getattr(self, method, None)` falsy ->
/// `werkzeug.NotFound("Method x not found")` (HTML 404); selain itu `frappe.is_whitelisted(fn)` ([`doc_attr`]).
pub fn is_whitelisted_doc_method(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    method: &str,
) -> FrappeResult<()> {
    let attr = match doc_attr(doc, meta, method)? {
        DocAttr::Value { truthy: false, .. } => DocAttr::Missing,
        other => other,
    };
    is_whitelisted_fn(ctx, attr, method)
}

/// `handler.py:run_doc_method` / `api/v2.py:run_doc_method`: `method_obj = getattr(doc, method)` (atribut tidak
/// ada -> `AttributeError: '<Kelas>' object has no attribute '<m>'`), `fn = getattr(method_obj, "__func__",
/// method_obj)`, `is_whitelisted(fn)`. Nilai falsy tetap diteruskan ke `is_whitelisted` (tanpa 404).
pub fn getattr_whitelisted(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    method: &str,
) -> FrappeResult<()> {
    match doc_attr(doc, meta, method)? {
        DocAttr::Missing => Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute '{method}'",
                controller_class_name(meta)
            ),
        )),
        other => is_whitelisted_fn(ctx, other, method),
    }
}

/// `type(doc).__name__` untuk kelas `Plain` (`model/document.py:import_controller`): DocType kustom -> `Document`
/// (`NestedSet` bila `is_tree`), selain itu `doctype.replace(" ", "").replace("-", "")`.
fn controller_class_name(meta: &DocMeta) -> String {
    if meta.custom() {
        return if meta.truthy("is_tree") {
            "NestedSet".into()
        } else {
            "Document".into()
        };
    }
    meta.name.replace([' ', '-'], "")
}

pub fn register(reg: &mut karat_http::Registry) {
    v1::register(reg);
    v2::register(reg);
    write::register(reg);
    crate::handler::register(reg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sbool_seperti_python() {
        assert_eq!(sbool(&json!("true")), json!(true));
        assert_eq!(sbool(&json!("TRUE")), json!(true));
        assert_eq!(sbool(&json!("1")), json!(true));
        assert_eq!(sbool(&json!("False")), json!(false));
        assert_eq!(sbool(&json!("0")), json!(false));
        assert_eq!(sbool(&json!("ya")), json!("ya"));
        assert_eq!(sbool(&json!(0)), json!(0));
        assert_eq!(sbool(&json!(null)), json!(null));
    }

    #[test]
    fn target_dan_pesan_not_found() {
        assert_eq!(
            DocTarget::from_json(json!({"a": 1})),
            DocTarget::Filters(json!({"a": 1}))
        );
        assert_eq!(
            DocTarget::from_json(json!("x")),
            DocTarget::Name(json!("x"))
        );
        assert_eq!(DocTarget::from_json(json!(5)), DocTarget::Name(json!(5)));
        let e = not_found("KT Simple", &json!({"title": "zzz", "qty": 1}));
        assert_eq!(e.message, "KT Simple {'title': 'zzz', 'qty': 1} not found");
        assert_eq!(e.doctype.as_deref(), Some("KT Simple"));
        assert_eq!(
            not_found("KT Simple", &json!(null)).message,
            "KT Simple None not found"
        );
        assert_eq!(
            not_found("KT Simple", &json!(123)).message,
            "KT Simple 123 not found"
        );
        assert!(
            document_methods::NOT_WHITELISTED
                .iter()
                .any(|(n, _)| *n == "get_title")
        );
        assert!(document_methods::WHITELISTED.contains(&"submit"));
    }

    /// Pesan `is_whitelisted(<nilai>)` per tipe Python, diamati di oracle 9 Des 2026 (`write/api/doc_method`).
    #[test]
    fn atribut_bukan_fungsi_per_tipe() {
        let msg = |m: &str, v: Value| attr_not_function(m, &v).message;
        assert_eq!(
            msg("count", Value::Int(5)),
            "'int' object has no attribute '__module__'. Did you mean: '__mod__'?"
        );
        assert_eq!(
            msg("docstatus", Value::Int(1)),
            "'DocStatus' object has no attribute '__name__'. Did you mean: '__ne__'?"
        );
        assert_eq!(
            msg("ratio", Value::Float(1.5)),
            "'float' object has no attribute '__module__'. Did you mean: '__mod__'?"
        );
        assert_eq!(
            msg("title", Value::from("x")),
            "'str' object has no attribute '__module__'. Did you mean: '__mod__'?"
        );
        assert_eq!(
            msg("json_data", Value::Json(json!("{}"))),
            "'str' object has no attribute '__module__'. Did you mean: '__mod__'?"
        );
        let e = attr_not_function("json_data", &Value::Json(json!({"a": 1})));
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            msg("parent_doc", Value::Null),
            "'NoneType' object has no attribute '__module__'. Did you mean: '__reduce__'?"
        );
        assert_eq!(
            msg("x", Value::Json(json!(true))),
            "'bool' object has no attribute '__module__'. Did you mean: '__mod__'?"
        );
        let e = unhashable("list");
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "cannot use 'list' as a set element (unhashable type: 'list')"
        );
    }
}
