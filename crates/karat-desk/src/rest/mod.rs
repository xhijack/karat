//! Read REST API (FR-API-1/2): the endpoint handlers of `frappe/api/v1.py` and `frappe/api/v2.py`, registered with
//! the `karat-http` router through [`karat_http::Registry::api_endpoint`] (docs/m2/api.md 2.6-2.20).
//!
//! - [`v1`]: `document_list` (`/api/resource/<dt>`), `read_doc` (+ `expand_links`), `execute_doc_method`.
//! - [`v2`]: `document_list` (qb mode, `has_next_page`), `read_doc`, `copy_doc`, `get_meta`, `count`,
//!   `/method/<doctype>/<method>`, `logout`, `execute_doc_method`, discovery.
//! - [`expand`]: `utils/data.py:attach_expanded_links` (also used by `frappe.client.get_list`).
//! - [`write`]: `create_doc`/`update_doc` v1 and v2 (M3 S13).

pub mod document_methods;
pub mod expand;
pub mod v1;
pub mod v2;
pub mod write;

use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_doc::load::Loaded;
use karat_sdk::app::apps;
use serde_json::Value as Json;

/// The arguments of `frappe.get_doc(doctype, ...)`.
#[derive(Debug, Clone, PartialEq)]
pub enum DocTarget {
    /// `frappe.get_doc(doctype)` (name = None for a normal DocType; a Single loads its document).
    Single,
    /// A `str | int` name (`SELECT * ... WHERE name = %s`).
    Name(Json),
    /// Filter dict/list (`frappe.db.get_value(doctype, filters, "*")`, `ORDER BY creation DESC LIMIT 1`).
    Filters(Json),
}

impl DocTarget {
    /// The second argument of `frappe.get_doc` from a JSON value (from `frappe.parse_json`).
    pub fn from_json(v: Json) -> Self {
        match v {
            Json::Object(_) | Json::Array(_) => DocTarget::Filters(v),
            other => DocTarget::Name(other),
        }
    }
}

/// Python `str(name)` for the message `{doctype} {name} not found`.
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

/// `frappe.get_doc(doctype, target)`: `get_controller(doctype)` first (unknown DocType -> `ImportError` of the
/// module `frappe.core.doctype.<scrub>`, `model/document.py:import_controller` with default module `Core`), then
/// `load_from_db` (not there -> `DoesNotExistError` with `doctype`). Single: the requested string/int name is
/// passed on (`Document.__init__` sets `self.name = args[1]`, then `init_from_dict(get_singles_dict)` only
/// overrides keys that exist, `model/document.py:load_from_db` 498-505), so a tabSingles without a `name` row keeps
/// the requested name (review G2 B-2; [`karat_doc::load::get_doc_by`], L1e-02); without a name
/// (`get_doc_str(doctype)`) the name is None; a filter uses the DocType name. A `name` row in tabSingles (a Single
/// that was saved before) still overrides that name.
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
                // `get_doc_str(doctype)` = `controller(doctype, None)`: name None (on the oracle `frappe.client.get`
                // without `name` on KT Single V4 answers `name: null`).
                DocTarget::Single | DocTarget::Name(Json::Null) => Value::Null,
                // `frappe.get_doc(doctype, {filter})` sets the dict as the name; not replicated (exotic input).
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
                // STUB S-HTTP-02: `frappe.get_doc` with a name of another type (float, bool) on the REST path.
                return Err(FrappeError::not_implemented(format!(
                    "frappe.get_doc with a name of type {}",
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

/// `frappe.get_lazy_doc(doctype, name)`: `get_lazy_controller` (`frappe.get_meta(doctype)` first, then
/// `get_controller`), then the document row without children (`LazyDocument` loads children when their attribute is
/// accessed), so virtual child tables (e.g. `User.active_sessions`) are not touched. A Single uses [`get_doc`].
///
/// Unknown DocType: `DoesNotExistError` "DocType X not found" from `get_meta` as it is (review finding M2
/// PERM-3), not the `ImportError` of [`get_doc`], which calls `get_controller` first.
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

/// `ImportError` from `load_doctype_module(doctype, "Core")` for a DocType that does not exist.
async fn import_error(ctx: &mut Ctx, doctype: &str) -> FrappeResult<FrappeError> {
    let Some(package) = karat_meta::modules::doctype_package(ctx, "Core", doctype).await? else {
        return Ok(FrappeError::not_implemented(format!(
            "module of DocType {doctype:?} outside the request pipeline"
        )));
    };
    Ok(FrappeError::new(
        ExcType::ImportError,
        format!(
            "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
        ),
    ))
}

/// `utils/data.py:sbool(x)`: strings `true`/`1` -> True, `false`/`0` -> False (case-insensitive), otherwise the
/// value as it is.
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

/// A Python iteration error (`py::iterate`) as a Frappe exception.
pub fn py_err(e: karat_db::query::py::PyErr) -> FrappeError {
    karat_db::query::QueryError::from(e).into()
}

/// `frappe/__init__.py:is_whitelisted` for a `Document` method that is not whitelisted: 403 with the message
/// `Function <strong>module.name</strong> is not whitelisted.` (title `Method Not Allowed`).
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

/// `AttributeError` from `frappe/__init__.py:is_whitelisted(<attribute value>)`: a value that is not a function
/// passes `method not in whitelisted`, then the 403 message reads `method.__module__` (then `__name__`). The
/// messages per Python type were observed on the oracle (8-9 Dec 2026). A list/dict (child rows, JSON from a client
/// dict) is not hashable ([`unhashable`]).
fn attr_not_function(method: &str, v: &Value) -> FrappeError {
    let (t, attr, hint) = match v {
        Value::Str(_) | Value::Json(Json::String(_)) => ("str", "__module__", "__mod__"),
        // `Document.docstatus` is a `DocStatus(int)` property: its class has `__module__`, but no `__name__`.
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

/// The `method not in whitelisted` `TypeError` for a value that is not hashable (`set.__contains__`).
fn unhashable(t: &str) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("cannot use '{t}' as a set element (unhashable type: '{t}')"),
    )
}

/// The result of `getattr(doc, method)` as seen by `frappe.is_whitelisted(getattr(fn, "__func__", fn))`.
#[derive(Debug)]
pub enum DocAttr {
    /// No such attribute (class `Plain`): `getattr(doc, m, None)` None, `getattr(doc, m)` `AttributeError`.
    Missing,
    /// A property or instance attribute: the Python truthiness of its value and the error of `is_whitelisted(<value>)`.
    Value { truthy: bool, err: FrappeError },
    /// A `Document` function that is not whitelisted (`fn.__name__`).
    NotWhitelisted(&'static str),
    /// A whitelisted `Document` method (`submit`, `cancel`, `discard`, `rename`, `add_comment`).
    Whitelisted,
    /// A whitelisted method of a ported controller class (`DocController::methods`, e.g. `File.optimize_file`;
    /// `fn.__module__` for the Guest 403 message).
    WhitelistedIn { module: String },
    /// A function of the controller class that is not whitelisted (`fn.__module__`, `fn.__name__`), e.g.
    /// `frappe.core.doctype.file.file.unzip` (review G4 A-1).
    NotWhitelistedIn { module: String, name: String },
}

/// The `Ported` DocTypes whose controller class attributes are read from the core controller manifest
/// (`fingerprints`, `whitelisted`, `properties`, `class_attrs`), with what decides the value of non-function
/// attributes (properties, class attributes, and instance attributes set by `__init__` that are not fields). Other
/// `Ported` DocTypes stay D-4 for controller class attributes (S-HTTP-21 part (a)).
type ValueAttrs = fn(&Document, &str) -> FrappeResult<Option<DocAttr>>;
const CONTROLLER_ATTRS: &[(&str, ValueAttrs)] = &[
    ("File", file_value_attr),
    ("Customize Form", no_value_attr),
    ("Report", no_value_attr),
    ("Role", no_value_attr),
    ("DocType", no_value_attr),
    ("Module Def", no_value_attr),
    ("Workflow", no_value_attr),
    ("Print Format", no_value_attr),
    ("User", user_value_attr),
    ("Email Account", no_value_attr),
    ("Email Queue", no_value_attr),
    ("Dashboard", no_value_attr),
    ("Dashboard Chart", no_value_attr),
    ("Dashboard Chart Source", no_value_attr),
    ("Number Card", no_value_attr),
    ("Custom HTML Block", no_value_attr),
    ("Form Tour", no_value_attr),
    ("Module Onboarding", no_value_attr),
    ("Document Naming Settings", no_value_attr),
    ("Role Permission for Page and Report", no_value_attr),
    ("Email Group", no_value_attr),
];

/// Controller classes without properties, class attributes, or `__init__` instance attributes (manifest:
/// `properties`, `class_attrs`, `init` are empty), e.g. `CustomizeForm` (M5 S16), `Role` (G3-fix-u, K-M5-45 a),
/// `DocType` (M6 S9; `doctype.js` calls `check_pending_migration` when the form is opened), `ModuleDef`,
/// `Workflow`, `PrintFormat` (K-M6-91 b), and the dashboard, tour, and onboarding documents (K-M6-115): all
/// non-field attributes are class functions. Also `EmailAccount` (M6 S11b) and `EmailQueue`: their properties and
/// class attributes (`default_sender`, `to`, `DOCTYPE`) stay D-4 through the manifest.
fn no_value_attr(_doc: &Document, _method: &str) -> FrappeResult<Option<DocAttr>> {
    Ok(None)
}

/// Non-function attributes of the class `User` (`core/doctype/user/user.py`; G3-fix-u, K-M5-45 a). Manifest: `init`
/// `__setup__` only fills `flags` (not a new attribute), the property `active_sessions` is a virtual Table field
/// that [`doc_attr`] already answers before the controller class (provider `karat_doc::virtuals`), and the class
/// attribute `__new_password = None` (158) is mangled by Python into `_User__new_password` (value None). The
/// unmangled name `__new_password` exists neither in the class nor in the instance.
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

/// Non-function attributes of the class `File` (review G4 A-1; the value is read by `is_whitelisted(<value>)`, the
/// messages per Python type were observed on the oracle 13 Dec 2026): `__init__` (80-87) sets `content`
/// (`self.get("content") or b""`) and `decode` (`self.get("decode", False)`, on the oracle `None`), the properties
/// `is_remote_file` (bool) and `unique_url` (`file_url` + `?fid=` for private files), the class attribute
/// `no_feed_on_delete = True`. A document key with the same name has already been handled before this (instance
/// `__dict__`).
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

/// The result of an attribute lookup in the controller class (see [`controller_attr`]).
enum ControllerAttr {
    /// A controller class attribute that has been decided.
    Attr(DocAttr),
    /// A controller attribute that cannot be read yet: D-4 (S-HTTP-21) if it is not found in `Document`.
    Stub,
    /// Not a controller class attribute (class `Plain`, or a controller with a complete manifest that does not define
    /// it): go on to the `Document` attributes, then `Missing`.
    Absent,
}

/// Class attributes of the controller `meta.name` (the controller class comes before `Document` in the MRO). For
/// DocTypes in [`CONTROLLER_ATTRS`] (whose only base class is `Document`): a ported whitelisted method ->
/// [`DocAttr::WhitelistedIn`]; another function defined in the class (`hook:`/`override:`/`init:`/`method:` in the
/// manifest) -> [`DocAttr::NotWhitelistedIn`] with the controller module; properties, class attributes, and
/// `__init__` instance attributes through that DocType's value function (those not decided yet, and whitelisted
/// methods not ported yet, -> [`ControllerAttr::Stub`]); otherwise [`ControllerAttr::Absent`].
///
/// Rust app DocTypes have no manifest: their class = `DocController::methods` (whitelisted) plus the events that
/// are implemented ([`app_class`]).
fn controller_attr(doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<ControllerAttr> {
    use karat_doc::controller::{Status, core_manifest, registry};
    let ported = match registry().status(meta) {
        Status::Plain => return Ok(ControllerAttr::Absent),
        Status::Ported(c) => c,
        _ => return Ok(ControllerAttr::Stub),
    };
    if let Some((_, module)) = apps().doctype(meta.module().unwrap_or_default(), &meta.name) {
        return Ok(if ported.methods().iter().any(|(n, _)| *n == method) {
            ControllerAttr::Attr(DocAttr::WhitelistedIn { module })
        } else if ported.events().iter().any(|ev| ev.as_str() == method) {
            ControllerAttr::Attr(DocAttr::NotWhitelistedIn {
                module,
                name: method.to_owned(),
            })
        } else {
            ControllerAttr::Absent
        });
    }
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

/// `getattr(doc, method)` for `Document.is_whitelisted` and `run_doc_method`. Python order: class properties (data
/// descriptors: `meta`, `docstatus`, `parent_doc`) first, then `__dict__` (fields, child tables, client dict keys,
/// `flags`, `doctype`), then class attributes (`Document` functions, [`document_methods`]).
///
/// Other dunders (`__class__`, `__doc__`, dunder methods) and controller class attributes that are not equivalent
/// to `Document` are D-4 (S-HTTP-21).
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
        // The property `DocStatus(self.__dict__.get("docstatus") or 0)`.
        "docstatus" => {
            let ds = doc.get("docstatus").cloned().unwrap_or(Value::Null);
            let n = karat_doc::docstatus::docstatus_from_value(&ds)?;
            return value(n != 0, attr_not_function(method, &Value::Int(n)));
        }
        // `flags` is a `frappe._dict`: `getattr(flags, "__func__", flags)` = `_dict.get("__func__")` = None.
        "flags" => return value(true, attr_not_function(method, &Value::Null)),
        "doctype" => {
            let v = Value::from(doc.doctype.as_str());
            return value(!doc.doctype.is_empty(), attr_not_function(method, &v));
        }
        "dont_update_if_missing" => return value(false, unhashable("list")),
        "__dict__" => return value(true, unhashable("dict")),
        // `is_locked`: `file_lock.lock_exists(signature)` False (Karat never creates document locks; the
        // `queue_in_background` queue is D-4 S-DOC-18).
        "is_locked" => {
            return value(
                false,
                FrappeError::new(
                    ExcType::AttributeError,
                    "'bool' object has no attribute '__module__'. Did you mean: '__mod__'?",
                ),
            );
        }
        // `parent_doc`: `frappe.get_doc` never sets `_parent_doc`.
        "parent_doc" => return value(false, attr_not_function(method, &Value::Null)),
        // `set(get_permitted_fields(...))` always contains `default_fields` (never empty); `set in set` is
        // looked up as a `frozenset`, then the 403 message reads `__module__`.
        "permitted_fieldnames" => {
            return value(
                true,
                FrappeError::new(
                    ExcType::AttributeError,
                    "'set' object has no attribute '__module__'. Did you mean: '__reduce__'?",
                ),
            );
        }
        // The class attribute `__module__` is always text.
        "__module__" => return value(true, attr_not_function(method, &Value::from("x"))),
        _ => {}
    }
    if let Some(rows) = doc.children.get(method) {
        return value(!rows.is_empty(), unhashable("list"));
    }
    if let Some(v) = doc.get(method) {
        return value(karat_doc::pyval::truthy(v), attr_not_function(method, v));
    }
    // A field without a column (Section Break, Button) is not in `__dict__`, so a class method of the same name is
    // used (`init_valid_columns` 2705-2716; e.g. `update_series` in Document Naming Settings).
    let in_dict = |f: &karat_core::meta::MetaRow| {
        let ft = f.fieldtype();
        karat_core::model::is_table_fieldtype(ft) || !karat_core::model::is_no_value_fieldtype(ft)
    };
    if meta.get_field(method).is_some_and(in_dict) {
        // A field without a value in `__dict__` (e.g. a Table that is not loaded yet): `getattr` gives None.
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
        // STUB S-HTTP-21: another dunder (`__class__`, `__doc__`, dunder methods) passed on to `is_whitelisted`.
        return Err(FrappeError::not_implemented(format!(
            "execute_doc_method attribute {method}"
        )));
    }
    if matches!(controller, ControllerAttr::Stub) {
        // STUB S-HTTP-21: controller class attributes (methods, whitelisted or not) are not read from the controller
        // yet (`Ported` DocTypes other than File; File has been read from the manifest since review G4 A-1).
        return Err(FrappeError::not_implemented(format!(
            "execute_doc_method {}.{method} (controller)",
            meta.name
        )));
    }
    Ok(DocAttr::Missing)
}

/// `frappe.is_whitelisted(fn)` for a `Document` function found by [`doc_attr`]: 403 for a function that is not
/// whitelisted; whitelisted methods (all without `allow_guest`) are rejected for Guest, with `SessionExpired`
/// if the Guest session comes from an expired sid.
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
/// `werkzeug.NotFound("Method x not found")` (HTML 404); otherwise `frappe.is_whitelisted(fn)` ([`doc_attr`]).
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

/// `handler.py:run_doc_method` / `api/v2.py:run_doc_method`: `method_obj = getattr(doc, method)` (missing attribute
/// -> `AttributeError: '<Class>' object has no attribute '<m>'`), `fn = getattr(method_obj, "__func__",
/// method_obj)`, `is_whitelisted(fn)`. A falsy value is still passed on to `is_whitelisted` (no 404).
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

/// `AttributeError: '<Class>' object has no attribute '<m>'` with the CPython 3.14 suggestion that
/// `traceback.TracebackException` adds to the exception text (K-M5-45 c, P2 handoff-s16):
/// `_compute_suggestion_error` over `sorted(obj.__dir__())`; the innermost frame is `run_doc_method` (without
/// `self`), so names that start with `_` are hidden if the name looked up does not start with `_`; then
/// `_suggestions._generate_suggestions` ([`karat_db::query::py::suggestion`]) -> `. Did you mean: '<candidate>'?`.
/// Candidates: [`dir_public_names`].
///
/// A name that starts with `_` is also compared with the underscore attributes of `dir(doc)` (class dunders, the
/// `_user_tags` column and similar, instance attributes set by the calling path such as
/// `_original_modified`/`_action` on the `docs` path): D-4 (S-HTTP-21 part (c)), and so is a controller class that
/// the `dir()` manifest does not know.
fn missing_attr_error(doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<FrappeError> {
    if method.starts_with('_') {
        // STUB S-HTTP-21: the `Did you mean` suggestion for an attribute that starts with `_` (the underscore
        // candidates of `dir(doc)` depend on the calling path).
        return Err(FrappeError::not_implemented(format!(
            "AttributeError {}.{method} (dir() suggestion with an underscore)",
            meta.name
        )));
    }
    let Some(names) = dir_public_names(doc, meta)? else {
        // STUB S-HTTP-21: a controller class outside the `dir()` manifest (other apps, `dir_error`).
        return Err(FrappeError::not_implemented(format!(
            "AttributeError {}.{method} (controller class without a dir() manifest)",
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

/// The names of `dir(doc)` that do not start with `_`, sorted (`sorted(obj.__dir__())`), for a document from
/// `frappe.get_doc`: class attributes (core controller manifest: `dir_base.Document` properties and callables;
/// controller class: `dir_delta`, `class_attrs`, `dir_init_attrs`; custom tree DocType: the `NestedSet` delta;
/// other custom DocTypes and the fixture app: a `pass` class on `Document`; Rust app: [`app_class`]) plus instance
/// attributes (`Document.__init__`: `doctype`, `name`, `flags`; `init_from_dict`: `dont_update_if_missing`;
/// `SELECT *`/`init_valid_columns`: valid columns; `load_children_from_db`/`init_child_tables`: Table fields; other
/// document keys from the client dict). Data attributes of the class `Document` outside the manifest are only
/// dunders (`__dict__`, `__doc__`, `__firstlineno__`, `__module__`, `__static_attributes__`, `__weakref__`,
/// observed in the oracle image with Python 3.14.8), so they are not included. `None`: unknown controller class.
fn dir_public_names(doc: &Document, meta: &DocMeta) -> FrappeResult<Option<Vec<String>>> {
    let dirs = dir_manifest()?;
    let class: Vec<&str> = if let Some(entry) = dirs.doctypes.get(&meta.name) {
        match entry {
            Some(names) => names.iter().map(String::as_str).collect(),
            None => return Ok(None),
        }
    } else if let Some(names) = app_class(meta) {
        names
    } else if meta.custom() {
        if meta.truthy("is_tree") {
            dirs.nested.iter().map(String::as_str).collect()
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
    names.extend(class.into_iter().map(str::to_owned));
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

/// Controller class attributes of a Rust app DocType: whitelisted methods and implemented events. None if the
/// DocType does not belong to a Rust app.
fn app_class(meta: &DocMeta) -> Option<Vec<&'static str>> {
    use karat_doc::controller::{Status, registry};
    apps().doctype(meta.module().unwrap_or_default(), &meta.name)?;
    Some(match registry().status(meta) {
        Status::Ported(c) => c
            .methods()
            .iter()
            .map(|(name, _)| *name)
            .chain(c.events().iter().map(|ev| ev.as_str()))
            .collect(),
        _ => Vec::new(),
    })
}

/// The `dir_*` keys of the core controller manifest (`gen_core_controllers.py:scan_dir`), names only: `base` = the
/// properties and callables of `Document`; `nested` = the delta and `__init__` attributes of `NestedSet`; per
/// DocType the names of the delta, `class_attrs`, and `dir_init_attrs` (`None` if `dir_error`).
struct DirManifest {
    base: Vec<String>,
    nested: Vec<String>,
    doctypes: std::collections::HashMap<String, Option<Vec<String>>>,
}

fn dir_manifest() -> FrappeResult<&'static DirManifest> {
    static M: std::sync::OnceLock<Result<DirManifest, String>> = std::sync::OnceLock::new();
    M.get_or_init(|| parse_dir_manifest(karat_doc::controller::CORE_MANIFEST_JSON))
        .as_ref()
        .map_err(|e| {
            FrappeError::internal(format!("the controller dir() manifest is corrupt: {e}"))
        })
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
        .ok_or("manifest without dir_base.Document")?;
    let mut base = strs(base_doc.get("properties"));
    base.extend(strs(base_doc.get("callables")));
    base.extend(strs(base_doc.get("unknown")));
    let mut nested = keys(root.pointer("/dir_base/NestedSet/delta"));
    nested.extend(strs(root.pointer("/dir_base/NestedSet/init_attrs")));
    let dts = root
        .get("doctypes")
        .and_then(Json::as_object)
        .ok_or("manifest without doctypes")?;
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

/// `type(doc).__name__` for the class `Plain` (`model/document.py:import_controller`): custom DocType -> `Document`
/// (`NestedSet` if `is_tree`), otherwise `doctype.replace(" ", "").replace("-", "")`.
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

    /// Review G4 A-1: class attributes of the File controller from the core controller manifest (the messages per type
    /// were observed on the oracle, `read/file/run_doc_method_file`).
    #[test]
    fn file_controller_class_attributes() {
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
            _ => panic!("{m} is not a value"),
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
        // A `Ported` DocType outside `CONTROLLER_ATTRS` (Website Settings) stays D-4 for controller class attributes.
        let mut settings = DocMeta::new("Website Settings");
        settings.set_attr("module", Value::from("Website"));
        let err = doc_attr(
            &Document::new("Website Settings".to_owned()),
            &settings,
            "validate_footer_items",
        )
        .err()
        .unwrap();
        assert_eq!(err.exc, ExcType::NotImplementedError);
    }

    /// Class attributes of the Report controller (M6 S13): the ported methods, and other functions that are not
    /// whitelisted.
    #[test]
    fn report_controller_class_attributes() {
        let mut meta = DocMeta::new("Report");
        meta.set_attr("module", Value::from("Core"));
        let doc = Document::new("Report".to_owned());
        let attr = |m: &str| doc_attr(&doc, &meta, m).unwrap();
        for m in ["set_doctype_roles", "set_print_defaults", "toggle_disable"] {
            assert!(
                matches!(
                    attr(m),
                    DocAttr::WhitelistedIn { module } if module == "frappe.core.doctype.report.report"
                ),
                "{m}"
            );
        }
        for m in ["validate", "execute_query_report"] {
            assert!(
                matches!(attr(m), DocAttr::NotWhitelistedIn { name, .. } if name == m),
                "{m}"
            );
        }
        assert!(matches!(attr("nonexistent_xyz"), DocAttr::Missing));
    }

    /// M6 controller classes without whitelisted methods (K-M6-91 b): all their functions give 403, hooks and helpers
    /// alike.
    #[test]
    fn m6_controller_class_attributes() {
        for (doctype, module, path, names) in [
            (
                "Module Def",
                "Core",
                "frappe.core.doctype.module_def.module_def",
                ["on_update", "before_rename", "delete_module_from_file"],
            ),
            (
                "Workflow",
                "Workflow",
                "frappe.workflow.doctype.workflow.workflow",
                ["validate", "set_active", "validate_docstatus"],
            ),
        ] {
            let mut meta = DocMeta::new(doctype);
            meta.set_attr("module", Value::from(module));
            let doc = Document::new(doctype.to_owned());
            let attr = |m: &str| doc_attr(&doc, &meta, m).unwrap();
            for m in names {
                assert!(
                    matches!(
                        attr(m),
                        DocAttr::NotWhitelistedIn { module, name } if module == path && name == m
                    ),
                    "{doctype} {m}"
                );
            }
            assert!(
                matches!(attr("nonexistent_xyz"), DocAttr::Missing),
                "{doctype}"
            );
        }
    }

    /// K-M5-45 (c): the CPython `Did you mean` suggestion over `dir(doc)` without underscore names; a name that starts
    /// with `_` is D-4.
    #[test]
    fn attribute_error_suggestions_from_dir_doc() {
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
        // A controller class outside the manifest and the fixture app: D-4.
        let mut other = DocMeta::new("App Lain");
        other.set_attr("module", Value::from("App Lain"));
        let d4 = missing_attr_error(&Document::new("App Lain".to_owned()), &other, "x")
            .err()
            .unwrap();
        assert_eq!(d4.exc, ExcType::NotImplementedError);
    }

    #[test]
    fn sbool_like_python() {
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
    fn target_and_not_found_message() {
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

    /// The `is_whitelisted(<value>)` messages per Python type, observed on the oracle 9 Dec 2026
    /// (`write/api/doc_method`).
    #[test]
    fn non_function_attribute_per_type() {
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
