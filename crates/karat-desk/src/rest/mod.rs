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
    /// Method whitelisted kelas controller yang di-port (`DocController::methods`, mis. `File.optimize_file`;
    /// `fn.__module__` untuk pesan 403 Guest).
    WhitelistedIn { module: String },
    /// Fungsi kelas controller yang tidak di-whitelist (`fn.__module__`, `fn.__name__`), mis.
    /// `frappe.core.doctype.file.file.unzip` (review G4 A-1).
    NotWhitelistedIn { module: String, name: String },
}

/// DocType `Ported` yang atribut kelas controllernya dibaca dari manifest controller inti (`fingerprints`,
/// `whitelisted`, `properties`, `class_attrs`), beserta penentu nilai atribut non-fungsi (properti, atribut kelas, dan
/// atribut instance yang dipasang `__init__`, bukan field). DocType `Ported` lain tetap D-4 untuk atribut kelas
/// controller (S-HTTP-21 bagian (a), M6).
type ValueAttrs = fn(&Document, &str) -> FrappeResult<Option<DocAttr>>;
const CONTROLLER_ATTRS: &[(&str, ValueAttrs)] = &[
    ("File", file_value_attr),
    ("Customize Form", no_value_attr),
    ("Role", no_value_attr),
    ("User", user_value_attr),
];

/// Kelas controller tanpa properti, atribut kelas, maupun atribut instance `__init__` (manifest: `properties`,
/// `class_attrs`, `init` kosong), mis. `CustomizeForm` (M5 S16) dan `Role` (G3-fix-u, K-M5-45 a): semua atribut
/// non-field adalah fungsi kelas.
fn no_value_attr(_doc: &Document, _method: &str) -> FrappeResult<Option<DocAttr>> {
    Ok(None)
}

/// Atribut non-fungsi kelas `User` (`core/doctype/user/user.py`; G3-fix-u, K-M5-45 a). Manifest: `init`
/// `__setup__` hanya mengisi `flags` (bukan atribut baru), properti `active_sessions` adalah field Table virtual yang
/// sudah dijawab [`doc_attr`] sebelum kelas controller (penyedia `karat_doc::virtuals`), dan atribut kelas
/// `__new_password = None` (158) yang di-mangle Python menjadi `_User__new_password` (nilai None). Nama tanpa mangle
/// `__new_password` tidak ada di kelas maupun instance.
fn user_value_attr(_doc: &Document, method: &str) -> FrappeResult<Option<DocAttr>> {
    Ok(match method {
        "_User__new_password" => Some(DocAttr::Value {
            truthy: false,
            err: attr_not_function(method, &Value::Null),
        }),
        "__new_password" => Some(DocAttr::Missing),
        _ => None,
    })
}

/// Atribut non-fungsi kelas `File` (review G4 A-1; nilai dibaca `is_whitelisted(<nilai>)`, pesan per tipe Python
/// diamati di oracle 13 Des 2026): `__init__` (80-87) memasang `content` (`self.get("content") or b""`) dan `decode`
/// (`self.get("decode", False)`, di oracle `None`), properti `is_remote_file` (bool) dan `unique_url` (`file_url` +
/// `?fid=` untuk privat), atribut kelas `no_feed_on_delete = True`. Key dokumen bernama sama sudah ditangani lebih dulu
/// (instance `__dict__`).
fn file_value_attr(doc: &Document, method: &str) -> FrappeResult<Option<DocAttr>> {
    let value = |truthy: bool, err: FrappeError| Ok(Some(DocAttr::Value { truthy, err }));
    let file_url = doc.get("file_url").filter(|v| karat_doc::pyval::truthy(v));
    match method {
        "content" => value(
            false,
            FrappeError::new(
                ExcType::AttributeError,
                "'bytes' object has no attribute '__module__'. Did you mean: '__mod__'?",
            ),
        ),
        "decode" => value(false, attr_not_function(method, &Value::Null)),
        "is_remote_file" => {
            let remote = file_url.is_none_or(|u| {
                let u = karat_doc::pyval::cstr(u);
                karat_doc::file::ops::URL_PREFIXES
                    .iter()
                    .any(|p| u.starts_with(p))
            });
            value(
                remote,
                attr_not_function(method, &Value::Json(Json::Bool(remote))),
            )
        }
        "no_feed_on_delete" => value(
            true,
            attr_not_function(method, &Value::Json(Json::Bool(true))),
        ),
        "unique_url" => {
            let private = doc.get("is_private").is_some_and(karat_doc::pyval::truthy);
            match (private, doc.get("file_url")) {
                (true, Some(Value::Str(_))) => {
                    value(true, attr_not_function(method, &Value::from("x")))
                }
                (true, _) => Err(FrappeError::new(
                    ExcType::TypeError,
                    "unsupported operand type(s) for +: 'NoneType' and 'str'",
                )),
                (false, Some(v)) => {
                    value(karat_doc::pyval::truthy(v), attr_not_function(method, v))
                }
                (false, None) => value(false, attr_not_function(method, &Value::Null)),
            }
        }
        _ => Ok(None),
    }
}

/// Hasil pencarian atribut di kelas controller (lihat [`controller_attr`]).
enum ControllerAttr {
    /// Atribut kelas controller yang sudah diputuskan.
    Attr(DocAttr),
    /// Atribut controller yang belum bisa dibaca: D-4 (S-HTTP-21) bila tidak ditemukan di `Document`.
    Stub,
    /// Bukan atribut kelas controller (kelas `Plain`, atau controller manifest-lengkap yang tidak mendefinisikannya):
    /// lanjut ke atribut `Document`, lalu `Missing`.
    Absent,
}

/// Atribut kelas controller `meta.name` (kelas controller ada di depan `Document` pada MRO). Untuk DocType di
/// [`CONTROLLER_ATTRS`] (kelas dasar hanya `Document`): method whitelisted yang di-port -> [`DocAttr::WhitelistedIn`];
/// fungsi lain yang didefinisikan di kelas (`hook:`/`override:`/`init:`/`method:` di manifest) ->
/// [`DocAttr::NotWhitelistedIn`] dengan modul controller; properti, atribut kelas, dan atribut instance `__init__` lewat
/// penentu nilai DocType itu (yang belum ditentukan, dan method whitelisted yang belum di-port, ->
/// [`ControllerAttr::Stub`]); selain itu [`ControllerAttr::Absent`].
fn controller_attr(doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<ControllerAttr> {
    use karat_doc::controller::{Status, core_manifest, registry};
    let ported = match registry().status(meta) {
        Status::Plain => return Ok(ControllerAttr::Absent),
        Status::Ported(c) => c,
        _ => return Ok(ControllerAttr::Stub),
    };
    let Some((_, value_attr)) = CONTROLLER_ATTRS.iter().find(|(d, _)| *d == meta.name) else {
        return Ok(ControllerAttr::Stub);
    };
    let Some(m) = core_manifest()?
        .get(&meta.name)
        .filter(|m| m.class_found && m.bases.iter().all(|b| b == "Document"))
    else {
        return Ok(ControllerAttr::Stub);
    };
    let module = m
        .path
        .strip_suffix(".py")
        .unwrap_or(&m.path)
        .replace('/', ".");
    if ported.methods().iter().any(|(n, _)| *n == method) {
        return Ok(ControllerAttr::Attr(DocAttr::WhitelistedIn { module }));
    }
    if let Some(attr) = value_attr(doc, method)? {
        return Ok(ControllerAttr::Attr(attr));
    }
    if m.whitelisted.iter().any(|w| w == method)
        || m.properties.iter().any(|p| p == method)
        || m.class_attrs.contains_key(method)
    {
        return Ok(ControllerAttr::Stub);
    }
    let defined = ["hook", "override", "init", "method"]
        .iter()
        .any(|k| m.fingerprints.contains_key(&format!("{k}:{method}")));
    if defined {
        return Ok(ControllerAttr::Attr(DocAttr::NotWhitelistedIn {
            module,
            name: method.to_owned(),
        }));
    }
    Ok(ControllerAttr::Absent)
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
    let controller = controller_attr(doc, meta, method)?;
    if let ControllerAttr::Attr(attr) = controller {
        return Ok(attr);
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
    if matches!(controller, ControllerAttr::Stub) {
        // STUB S-HTTP-21: atribut kelas controller (method whitelisted maupun tidak) belum dibaca dari controller
        // (DocType `Ported` selain File; File dibaca dari manifest sejak review G4 A-1).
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
        DocAttr::NotWhitelistedIn { module, name } => Err(not_whitelisted(ctx, &module, &name)),
        DocAttr::Whitelisted | DocAttr::WhitelistedIn { .. } if ctx.is_guest() => {
            if ctx
                .response
                .get("session_expired")
                .is_some_and(karat_core::pystr::truthy)
            {
                return Err(FrappeError::new(ExcType::SessionExpired, ""));
            }
            let module = match &attr {
                DocAttr::WhitelistedIn { module } => module.as_str(),
                _ => "frappe.model.document",
            };
            Err(not_whitelisted(ctx, module, method))
        }
        DocAttr::Whitelisted | DocAttr::WhitelistedIn { .. } => Ok(()),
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
        DocAttr::Missing => Err(missing_attr_error(doc, meta, method)?),
        other => is_whitelisted_fn(ctx, other, method),
    }
}

/// `AttributeError: '<Kelas>' object has no attribute '<m>'` beserta saran CPython 3.14 yang ditambahkan
/// `traceback.TracebackException` ke teks exception (K-M5-45 c, P2 handoff-s16): `_compute_suggestion_error` atas
/// `sorted(obj.__dir__())`; frame terdalam adalah `run_doc_method` (tanpa `self`), jadi nama berawalan `_` disembunyikan
/// bila nama yang dicari tidak berawalan `_`; lalu `_suggestions._generate_suggestions`
/// ([`karat_db::query::py::suggestion`]) -> `. Did you mean: '<kandidat>'?`. Kandidat: [`dir_public_names`].
///
/// Nama berawalan `_` membandingkan juga atribut bergaris bawah `dir(doc)` (dunder kelas, kolom `_user_tags` dan
/// sejenisnya, atribut instans yang dipasang jalur pemanggil seperti `_original_modified`/`_action` pada jalur `docs`):
/// D-4 (S-HTTP-21 bagian (c)), begitu juga kelas controller yang tidak dikenal manifest `dir()`.
fn missing_attr_error(doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<FrappeError> {
    if method.starts_with('_') {
        // STUB S-HTTP-21: saran `Did you mean` untuk atribut berawalan `_` (kandidat `dir(doc)` bergaris bawah
        // bergantung jalur pemanggil).
        return Err(FrappeError::not_implemented(format!(
            "AttributeError {}.{method} (saran dir() bergaris bawah)",
            meta.name
        )));
    }
    let Some(names) = dir_public_names(doc, meta)? else {
        // STUB S-HTTP-21: kelas controller di luar manifest `dir()` (app lain, `dir_error`).
        return Err(FrappeError::not_implemented(format!(
            "AttributeError {}.{method} (kelas controller tanpa manifest dir())",
            meta.name
        )));
    };
    let candidates: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut message = format!(
        "'{}' object has no attribute '{method}'",
        controller_class_name(meta)
    );
    if let Some(hint) = karat_db::query::py::suggestion(method, &candidates) {
        message.push_str(&format!(". Did you mean: '{hint}'?"));
    }
    Ok(FrappeError::new(ExcType::AttributeError, message))
}

/// Nama `dir(doc)` yang tidak berawalan `_`, terurut (`sorted(obj.__dir__())`), untuk dokumen dari `frappe.get_doc`:
/// atribut kelas (manifest controller inti `dir_base.Document` properti dan callable; kelas controller: `dir_delta`,
/// `class_attrs`, `dir_init_attrs`; DocType kustom tree: delta `NestedSet`; DocType kustom lain dan app fixture: kelas
/// `pass` atas `Document`) ditambah atribut instans (`Document.__init__`: `doctype`, `name`, `flags`; `init_from_dict`:
/// `dont_update_if_missing`; `SELECT *`/`init_valid_columns`: kolom valid; `load_children_from_db`/`init_child_tables`:
/// field Table; key dokumen lain dari dict klien). Atribut data kelas `Document` di luar manifest hanya dunder
/// (`__dict__`, `__doc__`, `__firstlineno__`, `__module__`, `__static_attributes__`, `__weakref__`, diamati di image
/// oracle Python 3.14.8), jadi tidak ikut. `None`: kelas controller tidak dikenal.
fn dir_public_names(doc: &Document, meta: &DocMeta) -> FrappeResult<Option<Vec<String>>> {
    let dirs = dir_manifest()?;
    let class: Vec<&String> = if let Some(entry) = dirs.doctypes.get(&meta.name) {
        match entry {
            Some(names) => names.iter().collect(),
            None => return Ok(None),
        }
    } else if meta.custom() {
        if meta.truthy("is_tree") {
            dirs.nested.iter().collect()
        } else {
            Vec::new()
        }
    } else if matches!(
        meta.module(),
        Some("Karat Fixtures" | "Karat Fixtures V4" | "Karat Fixtures V5")
    ) {
        Vec::new()
    } else {
        return Ok(None);
    };
    let mut names: std::collections::BTreeSet<String> = dirs.base.iter().cloned().collect();
    names.extend(class.into_iter().cloned());
    names.extend(
        ["doctype", "name", "flags", "dont_update_if_missing"]
            .iter()
            .map(|s| (*s).to_owned()),
    );
    names.extend(meta.valid_columns());
    names.extend(
        meta.table_fields(true)
            .iter()
            .filter_map(|f| f.fieldname().map(str::to_owned)),
    );
    names.extend(doc.children.keys().cloned());
    names.extend(
        doc.fields
            .keys()
            .filter(|k| meta.get_field(k).is_none())
            .cloned(),
    );
    Ok(Some(
        names.into_iter().filter(|n| !n.starts_with('_')).collect(),
    ))
}

/// Kunci `dir_*` manifest controller inti (`gen_core_controllers.py:scan_dir`), hanya nama: `base` = properti dan
/// callable `Document`; `nested` = delta dan atribut `__init__` `NestedSet`; per DocType nama delta, `class_attrs`, dan
/// `dir_init_attrs` (`None` bila `dir_error`).
struct DirManifest {
    base: Vec<String>,
    nested: Vec<String>,
    doctypes: std::collections::HashMap<String, Option<Vec<String>>>,
}

fn dir_manifest() -> FrappeResult<&'static DirManifest> {
    static M: std::sync::OnceLock<Result<DirManifest, String>> = std::sync::OnceLock::new();
    M.get_or_init(|| parse_dir_manifest(karat_doc::controller::CORE_MANIFEST_JSON))
        .as_ref()
        .map_err(|e| FrappeError::internal(format!("manifest dir() controller rusak: {e}")))
}

fn parse_dir_manifest(raw: &str) -> Result<DirManifest, String> {
    let root: Json = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let strs = |v: Option<&Json>| -> Vec<String> {
        v.and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Json::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let keys = |v: Option<&Json>| -> Vec<String> {
        v.and_then(Json::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    let base_doc = root
        .pointer("/dir_base/Document")
        .ok_or("manifest tanpa dir_base.Document")?;
    let mut base = strs(base_doc.get("properties"));
    base.extend(strs(base_doc.get("callables")));
    base.extend(strs(base_doc.get("unknown")));
    let mut nested = keys(root.pointer("/dir_base/NestedSet/delta"));
    nested.extend(strs(root.pointer("/dir_base/NestedSet/init_attrs")));
    let dts = root
        .get("doctypes")
        .and_then(Json::as_object)
        .ok_or("manifest tanpa doctypes")?;
    let mut doctypes = std::collections::HashMap::new();
    for (name, e) in dts {
        let entry = if e.get("dir_error").is_some_and(|v| !v.is_null()) {
            None
        } else {
            let mut names = keys(e.get("dir_delta"));
            names.extend(keys(e.get("class_attrs")));
            names.extend(strs(e.get("dir_init_attrs")));
            Some(names)
        };
        doctypes.insert(name.clone(), entry);
    }
    Ok(DirManifest {
        base,
        nested,
        doctypes,
    })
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

    /// Review G4 A-1: atribut kelas controller File dari manifest controller inti (pesan per tipe diamati di oracle,
    /// `read/file/run_doc_method_file`).
    #[test]
    fn atribut_kelas_controller_file() {
        let mut meta = DocMeta::new("File");
        meta.set_attr("module", Value::from("Core"));
        let mut doc = Document::new("File".to_owned());
        doc.set("name", Value::from("f1"));
        doc.set("file_url", Value::from("/private/files/a.png"));
        doc.set("is_private", Value::Int(1));
        let attr = |m: &str| doc_attr(&doc, &meta, m).unwrap();
        assert!(matches!(
            attr("optimize_file"),
            DocAttr::WhitelistedIn { module } if module == "frappe.core.doctype.file.file"
        ));
        for m in [
            "unzip",
            "get_content",
            "validate",
            "_delete_file_on_disk",
            "__init__",
        ] {
            assert!(
                matches!(
                    attr(m),
                    DocAttr::NotWhitelistedIn { module, name }
                        if module == "frappe.core.doctype.file.file" && name == m
                ),
                "{m}"
            );
        }
        assert!(matches!(attr("save"), DocAttr::NotWhitelisted("save")));
        assert!(matches!(attr("nonexistent_xyz"), DocAttr::Missing));
        let value = |m: &str| match attr(m) {
            DocAttr::Value { truthy, err } => (truthy, err.message),
            _ => panic!("{m} bukan nilai"),
        };
        let msg = |t: &str, hint: &str| {
            format!("'{t}' object has no attribute '__module__'. Did you mean: '{hint}'?")
        };
        assert_eq!(value("content"), (false, msg("bytes", "__mod__")));
        assert_eq!(value("decode"), (false, msg("NoneType", "__reduce__")));
        assert_eq!(value("unique_url"), (true, msg("str", "__mod__")));
        assert_eq!(value("is_remote_file"), (false, msg("bool", "__mod__")));
        assert_eq!(value("no_feed_on_delete"), (true, msg("bool", "__mod__")));
        let mut remote = doc.clone();
        remote.set("file_url", Value::from("https://example.com/x.pdf"));
        assert!(matches!(
            doc_attr(&remote, &meta, "is_remote_file").unwrap(),
            DocAttr::Value { truthy: true, .. }
        ));
        // DocType `Ported` lain (Report) tetap D-4 untuk atribut kelas controller.
        let mut report = DocMeta::new("Report");
        report.set_attr("module", Value::from("Core"));
        let err = doc_attr(
            &Document::new("Report".to_owned()),
            &report,
            "toggle_disable",
        )
        .err()
        .unwrap();
        assert_eq!(err.exc, ExcType::NotImplementedError);
    }

    /// K-M5-45 (c): saran CPython `Did you mean` atas `dir(doc)` tanpa nama bergaris bawah; nama berawalan `_` D-4.
    #[test]
    fn saran_attribute_error_dir_doc() {
        let mut meta = DocMeta::new("Role");
        meta.set_attr("module", Value::from("Core"));
        let mut row = indexmap::IndexMap::new();
        row.insert("fieldname".to_owned(), Value::from("role_name"));
        row.insert("fieldtype".to_owned(), Value::from("Data"));
        meta.fields.push(karat_core::MetaRow::new("DocField", row));
        let mut doc = Document::new("Role".to_owned());
        doc.set("name", Value::from("KT User"));
        doc.set("role_name", Value::from("KT User"));
        let msg = |m: &str| missing_attr_error(&doc, &meta, m).map(|e| (e.exc, e.message));
        let attr = |m: &str, hint: Option<&str>| {
            let base = format!("'Role' object has no attribute '{m}'");
            let message = match hint {
                Some(h) => format!("{base}. Did you mean: '{h}'?"),
                None => base,
            };
            Ok((ExcType::AttributeError, message))
        };
        assert_eq!(
            msg("replicate_rol"),
            attr("replicate_rol", Some("replicate_role"))
        );
        assert_eq!(msg("role_nam"), attr("role_nam", Some("role_name")));
        assert_eq!(msg("nope_method"), attr("nope_method", Some("run_method")));
        assert_eq!(msg("nope"), attr("nope", None));
        let d4 = missing_attr_error(&doc, &meta, "_nope").err().unwrap();
        assert_eq!(d4.exc, ExcType::NotImplementedError);
        // Kelas controller di luar manifest dan app fixture: D-4.
        let mut other = DocMeta::new("App Lain");
        other.set_attr("module", Value::from("App Lain"));
        let d4 = missing_attr_error(&Document::new("App Lain".to_owned()), &other, "x")
            .err()
            .unwrap();
        assert_eq!(d4.exc, ExcType::NotImplementedError);
    }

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
