//! Write methods of `frappe/client.py` (FR-API-3, docs/m3/writeapi.md 2.5 and 3.7): `insert`, `insert_many`, `save`,
//! `set_value`, `submit`, `cancel`, `delete`, `bulk_update`, and [`insert_doc`] and [`delete_doc`], which REST v2 uses
//! too.
//!
//! All methods are `methods=["POST", "PUT"]` except `delete` (`["DELETE", "POST"]`). Argument types follow upstream's
//! annotations (pydantic, [`ParamType::Union`]). Document response =
//! `copy_with_fieldlevel_read_permissions().as_dict()` with nulls, built from the document in memory (M3-D10); masked
//! fields are sent as they are, like `get_valid_dict` ([`restore_masked`]).

use crate::form::load::restore_masked;
use crate::rest::{self, DocTarget};
use karat_core::model::DOCTYPE_TABLE_FIELDS;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::delete::{self, DeleteOpts};
use karat_doc::{AsDict, DocState, child, lifecycle, perm_write, pyval, shadow};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::fields::MaskedNames;
use serde_json::{Map, Value as Json, json};

/// `str | dict[str, typing.Any]`.
const STR_DICT: ParamType = ParamType::Union(&[Atom::Str, Atom::DictStrAny]);
/// `str | list[dict[str, typing.Any]]`.
const STR_LIST_DICT: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::DictStrAny])]);
/// `str | int`.
const STR_INT: ParamType = ParamType::Union(&[Atom::Str, Atom::Int]);

/// `client.py:insert_many`: limit of documents per request.
const INSERT_MANY_LIMIT: usize = 200;

/// `type(x).__name__` for a `json.loads` value.
fn type_name(v: &Json) -> &'static str {
    karat_db::query::py::type_name(v)
}

/// Python dict key from a JSON value (`dict.__setitem__`): list and dict are not hashable (Python 3.14 message), other
/// values become a text key (`str` as it is, number/bool/None through `repr`).
fn py_dict_key(k: &Json) -> FrappeResult<String> {
    match k {
        Json::String(s) => Ok(s.clone()),
        Json::Array(_) | Json::Object(_) => {
            let t = type_name(k);
            Err(FrappeError::new(
                ExcType::TypeError,
                format!("cannot use '{t}' as a dict key (unhashable type: '{t}')"),
            ))
        }
        other => Ok(pyval::py_repr_json(other).unwrap_or_else(|| other.to_string())),
    }
}

/// Elements of the Python iteration over a `json.loads` value: list -> elements, dict -> keys, str -> characters. Other
/// values cannot be iterated (None in that case).
fn py_iter(v: &Json) -> Option<Vec<Json>> {
    match v {
        Json::Array(items) => Some(items.clone()),
        Json::Object(map) => Some(map.keys().cloned().map(Json::String).collect()),
        Json::String(s) => Some(s.chars().map(|c| Json::String(c.to_string())).collect()),
        _ => None,
    }
}

/// `TypeError: '<type>' object is not iterable`.
fn not_iterable(v: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("'{}' object is not iterable", type_name(v)),
    )
}

/// `frappe._dict(doc)` = `dict(doc)`: a dict is copied; a list/str is iterated as key-value pairs (Python 3.14 error
/// message: an element that cannot be iterated gets the note `Cannot convert dictionary update sequence element
/// #i to a sequence`, which becomes the last line of the traceback); other values are a not-iterable `TypeError`.
pub fn py_dict(v: &Json) -> FrappeResult<Map<String, Json>> {
    if let Json::Object(map) = v {
        return Ok(map.clone());
    }
    let items = py_iter(v).ok_or_else(|| not_iterable(v))?;
    let mut out = Map::new();
    for (i, item) in items.iter().enumerate() {
        let Some(pair) = py_iter(item) else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "object is not iterable\nCannot convert dictionary update sequence element #{i} to a sequence"
                ),
            ));
        };
        let [k, val] = pair.as_slice() else {
            return Err(FrappeError::new(
                ExcType::ValueError,
                format!(
                    "dictionary update sequence element #{i} has length {}; 2 is required",
                    pair.len()
                ),
            ));
        };
        out.insert(py_dict_key(k)?, val.clone());
    }
    Ok(out)
}

/// stdlib `json.loads(text)` (`frappe/client.py:insert/insert_many/save/submit/bulk_update`): Python's accept/reject
/// decision, D-4 for values that cannot be represented ([`karat_meta::user_settings::json_loads_stdlib`]).
fn json_loads(text: &str) -> FrappeResult<Json> {
    karat_meta::user_settings::json_loads_stdlib(text)
}

/// Argument `str | X`: a string goes through `json.loads`, anything else stays as it is.
fn loads_if_str(v: &Json) -> FrappeResult<Json> {
    match v {
        Json::String(s) => json_loads(s),
        other => Ok(other.clone()),
    }
}

/// The `ImportError` of `load_doctype_module(doctype, "Core")` for a DocType that does not exist (`get_controller`).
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

/// `get_controller(doctype)` before `Document(**d)`: a DocType that does not exist -> `ImportError`, not the meta
/// `DoesNotExistError`.
pub(crate) async fn check_controller(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    match karat_meta::get_meta(ctx, doctype).await {
        Ok(_) => Ok(()),
        Err(karat_meta::MetaError::NotFound { .. }) => Err(import_error(ctx, doctype).await?),
        Err(e) => Err(e.into()),
    }
}

/// `frappe.get_doc(dict)` from a client dict: the `ImportError` of an unknown DocType first, then
/// [`DocState::from_dict`] (`"doctype" is a required key`, doctype is not text).
pub(crate) async fn doc_from_dict(
    ctx: &mut Ctx,
    data: Map<String, Json>,
) -> FrappeResult<DocState> {
    if let Some(Json::String(dt)) = data.get("doctype")
        && !dt.is_empty()
    {
        let dt = dt.clone();
        check_controller(ctx, &dt).await?;
    }
    DocState::from_dict(ctx, data).await
}

/// `frappe.get_doc(first, second)` (two positional arguments, `simple_singledispatch` on the type of the first
/// argument): str -> `get_doc_str`, dict -> `get_doc_from_dict` (rejects the second argument), otherwise `ValueError`.
pub(crate) async fn get_doc2(ctx: &mut Ctx, first: &Json, second: &Json) -> FrappeResult<DocState> {
    match first {
        Json::String(doctype) => {
            let loaded = rest::get_doc(ctx, doctype, DocTarget::from_json(second.clone())).await?;
            Ok(DocState::from_loaded(loaded.doc, loaded.metas))
        }
        Json::Object(_) => Err(FrappeError::new(
            ExcType::TypeError,
            "get_doc_from_dict() takes 1 positional argument but 2 were given",
        )),
        _ => Err(first_arg_error()),
    }
}

/// `get_doc(*args)` without a handler for the type of the first argument.
pub(crate) fn first_arg_error() -> FrappeError {
    FrappeError::new(
        ExcType::ValueError,
        "First non keyword argument must be a string or dict",
    )
}

/// `frappe.is_table(doctype)`: `doctype in <DocType istable=1>` (exact comparison; a value that is not text never
/// matches). Meta from the cache (M3-D5: no consistent read before `getseries`).
async fn is_table(ctx: &mut Ctx, doctype: Option<&Json>) -> FrappeResult<bool> {
    let Some(Json::String(dt)) = doctype else {
        return Ok(false);
    };
    match karat_meta::get_meta(ctx, dt).await {
        Ok(meta) => Ok(meta.name == *dt && meta.istable()),
        Err(karat_meta::MetaError::NotFound { .. }) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Document as the return value of a method: `as_dict` as it is, without the field permission copy (`return doc` =
/// `__json__` = `no_nulls`, `return doc.as_dict()` = default).
pub(crate) fn response_doc(st: &DocState, opts: AsDict) -> FrappeResult<Json> {
    Ok(Json::Object(karat_doc::as_dict(&st.doc, &st.metas, opts)?))
}

/// `doc.copy_with_fieldlevel_read_permissions().as_dict()`.
pub async fn response_dict(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Json> {
    Ok(Json::Object(
        copy_read_dict(ctx, st, AsDict::default()).await?,
    ))
}

/// `doc.copy_with_fieldlevel_read_permissions()`, then `as_dict` with `opts` (`Document.__json__` = `as_dict(
/// no_nulls=True)` for v1 responses, `.as_dict()` for v2 and `frappe.client`). The mask placeholder of a numeric field
/// stays `XXXXXXXX` ([`masked_as_dict`]).
pub(crate) async fn copy_read_dict(
    ctx: &mut Ctx,
    st: &DocState,
    opts: AsDict,
) -> FrappeResult<Map<String, Json>> {
    // `copy_with_fieldlevel_read_permissions()`, then `as_dict()` on a client document (review finding L1a-41). A v1
    // response (`no_nulls`) calls `as_dict` through `Document.__json__` when `frappe/utils/response.py:as_json`
    // serialises, outside `frappe.api.handle`: its TypeError escapes to gunicorn (HTML 500).
    shadow::reach(st, "copy_with_fieldlevel_read_permissions")?;
    if opts.no_nulls {
        // `json_handler` -> `doc.__json__()` before `as_dict` (review K32 finding L1a-3).
        shadow::json_handler(ctx, st).await?;
        shadow::reach(st, "as_dict").map_err(|e| FrappeError::uncaught(e.exc, e.message))?;
    } else {
        shadow::reach(st, "as_dict")?;
    }
    let (doc, masked) = perm_write::copy_with_fieldlevel_read_permissions_masked(ctx, st).await?;
    masked_as_dict(&doc, &st.metas, &masked, opts)
}

/// `as_dict` for a document that went through `mask_fields`: `model/document.py:get_valid_dict` passes the truthy
/// values of the fields in `flags.masked_fieldnames` on as they are, without fieldtype coercion (a placeholder does not
/// become 0).
pub(crate) fn masked_as_dict(
    doc: &Document,
    metas: &karat_doc::Metas,
    masked: &MaskedNames,
    opts: AsDict,
) -> FrappeResult<Map<String, Json>> {
    let mut d = karat_doc::as_dict(doc, metas, opts)?;
    restore_masked(&mut d, doc, masked);
    Ok(d)
}

/// `client.py:insert_doc(doc)` for a dict: a child DocType is inserted through its parent
/// (`get_doc(parenttype, parent)` without a permission check, `append`, `parent.save()`) and the **parent** is
/// returned; otherwise `get_doc(doc).insert()`.
pub async fn insert_doc(ctx: &mut Ctx, doc: Map<String, Json>) -> FrappeResult<DocState> {
    if is_table(ctx, doc.get("doctype")).await? {
        let field = |k: &str| doc.get(k).cloned().unwrap_or(Json::Null);
        let (parenttype, parent, parentfield) =
            (field("parenttype"), field("parent"), field("parentfield"));
        if ![&parenttype, &parent, &parentfield]
            .iter()
            .all(|v| karat_core::pystr::truthy(v))
        {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Parenttype, Parent and Parentfield are required to insert a child record",
            ));
        }
        let mut st = get_doc2(ctx, &parenttype, &parent).await?;
        let Json::String(parentfield) = parentfield else {
            return Err(append_key_error(&parentfield));
        };
        child::append(
            &mut st.doc,
            &st.metas,
            &parentfield,
            Value::Json(Json::Object(doc)),
        )?;
        lifecycle::save(ctx, &mut st).await?;
        return Ok(st);
    }
    let mut st = doc_from_dict(ctx, doc).await?;
    // `frappe.get_doc(doc).insert()`: without `save`/`_save`, then `copy_with_fieldlevel_read_permissions().as_dict()`
    // (review finding L1a-41).
    st.shadow_path = Some(shadow::Path::ClientInsert);
    st.shadow_tail = shadow::Tail::CopyAsDict;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// `parent.append(key, doc)` with a `key` that is not `str` (`frappe/model/document.py:Document.append`): its first
/// step is `self.__dict__.get(key)`, so list/dict fail with an unhashable `TypeError`; a hashable key (int/float/bool,
/// never a Table field) reaches `_init_child` -> `AttributeError(key)` with the text `str(key)` (review finding L6-03,
/// K22).
fn append_key_error(key: &Json) -> FrappeError {
    match key {
        Json::Array(_) | Json::Object(_) => {
            let t = karat_db::query::py::type_name(key);
            FrappeError::new(
                ExcType::TypeError,
                format!("cannot use '{t}' as a dict key (unhashable type: '{t}')"),
            )
        }
        other => FrappeError::new(
            ExcType::AttributeError,
            pyval::cstr(&pyval::from_json(other)),
        ),
    }
}

/// `insert_doc(doc)` for any `json.loads` value (`frappe._dict(doc)` first).
async fn insert_doc_json(ctx: &mut Ctx, doc: &Json) -> FrappeResult<DocState> {
    let map = py_dict(doc)?;
    insert_doc(ctx, map).await
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def insert(doc: str | dict[str, Any] | None = None)`.
fn insert<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doc = loads_if_str(args.get("doc").unwrap_or(&Json::Null))?;
        let st = insert_doc_json(ctx, &doc).await?;
        Ok(Some(response_dict(ctx, &st).await?))
    })
}

/// Python's `len(x)` for a `json.loads` value.
fn py_len(v: &Json) -> FrappeResult<usize> {
    match v {
        Json::Array(items) => Ok(items.len()),
        Json::Object(map) => Ok(map.len()),
        Json::String(s) => Ok(s.chars().count()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!("object of type '{}' has no len()", type_name(other)),
        )),
    }
}

/// Saving a DocType commits in the middle (`frappe.db.updatedb`), so a D-4 that only appears in a later document of the
/// batch cannot take that DocType back. A batch of more than one document that saves a DocType is answered with D-4
/// before the first document is written; upstream commits per DocType and finishes. A Custom Field batch still runs,
/// with a commit per document like upstream.
fn check_doctype_batch(
    method: &str,
    docs: &[Json],
    saves_doctype: impl Fn(&Map<String, Json>) -> bool,
) -> FrappeResult<()> {
    let is_doctype = |doc: &Json| match doc {
        Json::Object(map) => saves_doctype(map),
        pairs => py_dict(pairs).is_ok_and(|map| saves_doctype(&map)),
    };
    if docs.len() > 1 && docs.iter().any(is_doctype) {
        // STUB S-DOC-23: batch with a DocType and other documents.
        return Err(FrappeError::not_implemented(format!(
            "{method} of several documents at once with a DocType"
        )));
    }
    Ok(())
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def insert_many(docs: str | list[dict[str, Any]] | None = None)`.
fn insert_many<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let docs = loads_if_str(args.get("docs").unwrap_or(&Json::Null))?;
        if py_len(&docs)? > INSERT_MANY_LIMIT {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Only 200 inserts allowed in one request",
            ));
        }
        let docs = py_iter(&docs).unwrap_or_default();
        check_doctype_batch("frappe.client.insert_many", &docs, |doc| {
            let is = |key: &str, v: &str| doc.get(key).and_then(Json::as_str) == Some(v);
            // A child row of DocType is inserted by saving its parent ([`insert_doc`]).
            is("doctype", "DocType")
                || (is("parenttype", "DocType")
                    && DOCTYPE_TABLE_FIELDS.iter().any(|(_, t)| is("doctype", t)))
        })?;
        let mut names = Vec::new();
        for doc in docs {
            let st = insert_doc_json(ctx, &doc).await?;
            names.push(st.doc.get("name").map_or(Json::Null, Value::to_json));
        }
        Ok(Some(Json::Array(names)))
    })
}

/// `frappe.get_doc(doc)` for the argument `doc: str | dict` after `json.loads`: dict -> client document; str ->
/// `get_doc_str(doctype)`; otherwise `ValueError`.
async fn get_doc_from_arg(ctx: &mut Ctx, doc: Json) -> FrappeResult<DocState> {
    match doc {
        Json::Object(map) => doc_from_dict(ctx, map).await,
        Json::String(_) => get_doc2(ctx, &doc, &Json::Null).await,
        _ => Err(first_arg_error()),
    }
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def save(doc: str | dict[str, Any])`: the dict replaces the document
/// (fields that are not sent become None).
fn save<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doc = loads_if_str(args.get("doc").unwrap_or(&Json::Null))?;
        let mut st = get_doc_from_arg(ctx, doc).await?;
        if st.from_client {
            st.shadow_path = Some(shadow::path_of(&st));
            st.shadow_tail = shadow::Tail::CopyAsDict;
        }
        st.email_frames = st.email_frames_for(false);
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(response_dict(ctx, &st).await?))
    })
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def submit(doc: str | dict[str, Any])`.
fn submit<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doc = loads_if_str(args.get("doc").unwrap_or(&Json::Null))?;
        let mut st = get_doc_from_arg(ctx, doc).await?;
        if st.from_client {
            st.shadow_path = Some(shadow::path_for_action(&st, "Submit"));
            st.shadow_tail = shadow::Tail::CopyAsDict;
        }
        st.email_frames = st.email_frames_for(true);
        lifecycle::submit(ctx, &mut st).await?;
        Ok(Some(response_dict(ctx, &st).await?))
    })
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def cancel(doctype: str, name: str | int)`.
fn cancel<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.get("doctype").cloned().unwrap_or(Json::Null);
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let mut st = get_doc2(ctx, &doctype, &name).await?;
        lifecycle::cancel(ctx, &mut st).await?;
        Ok(Some(response_dict(ctx, &st).await?))
    })
}

/// `AttributeError: '<type>' object has no attribute '<attr>'`.
fn no_attribute(v: &Json, attr: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{}' object has no attribute '{attr}'", type_name(v)),
    )
}

/// `values` of `set_value`: `not value` -> `fieldname` (a str goes through `json.loads`, failure -> `{fieldname: ""}`);
/// otherwise `{fieldname: value}`.
fn set_value_values(fieldname: &Json, value: &Json) -> FrappeResult<Json> {
    if !karat_core::pystr::truthy(value) {
        return Ok(match fieldname {
            // `frappe/client.py:set_value`: `try: values = json.loads(fieldname) except ValueError: values =
            // {fieldname: ""}`. Only `JSONDecodeError` (a subclass of `ValueError`) takes the fallback;
            // `RecursionError`, D-4 (literals outside 64-bit, NaN, ..., review findings L1d-41/L1d-43), and text above
            // the limit (DEV-82) are passed on.
            Json::String(f) => karat_meta::user_settings::json_loads_if_json(f)?
                .unwrap_or_else(|| json!({ f.as_str(): "" })),
            other => other.clone(),
        });
    }
    let mut m = Map::new();
    m.insert(py_dict_key(fieldname)?, value.clone());
    Ok(Json::Object(m))
}

/// `Document.update(values)` for `values` that is not a dict: `AttributeError` `.items`.
fn values_map(values: Json) -> FrappeResult<Map<String, Json>> {
    match values {
        Json::Object(m) => Ok(m),
        other => Err(no_attribute(&other, "items")),
    }
}

/// `Document.update(d)` of a child row (without Table fields): `__dict__.update` except `RESERVED_KEYWORDS`.
fn update_row(row: &mut Document, values: &Map<String, Json>) {
    for (k, v) in values {
        if !karat_core::model::RESERVED_KEYWORDS.contains(&k.as_str()) {
            row.set(k.clone(), pyval::from_json(v));
        }
    }
}

/// The `name` argument value (`str | int`) as an SQL filter value.
fn name_value(name: &Json) -> Value {
    match name {
        Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
        other => pyval::from_json(other),
    }
}

/// `frappe.db.get_value(doctype, name, [fields...])` of a child row (no row -> None).
async fn child_row_parent(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
    fields: &[&str],
) -> FrappeResult<Option<Vec<Value>>> {
    let cols = fields
        .iter()
        .map(|f| karat_db::quote_ident(f))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT {cols} FROM {} WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[name_value(name)]).await?;
    Ok(rows.into_iter().next().map(|row| {
        fields
            .iter()
            .map(|f| row.get(*f).cloned().unwrap_or(Value::Null))
            .collect()
    }))
}

/// `row.name == name` (argument `str | int`).
fn row_name_is(row: &Document, name: &Json) -> bool {
    row.get("name")
        .is_some_and(|n| pyval::py_eq(n, &pyval::from_json(name)))
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def set_value(doctype: str, name: str | int, fieldname: str | dict[str,
/// Any], value: Any | None = None)`. The transport decides the result: JSON `value=0` is falsy (the values are taken
/// from `fieldname`), form `value="0"` is truthy.
fn set_value<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let arg = |k: &str| args.get(k).cloned().unwrap_or(Json::Null);
        let st = set_doc_value(ctx, &doctype, arg("name"), arg("fieldname"), arg("value")).await?;
        Ok(Some(response_dict(ctx, &st).await?))
    })
}

/// Body of `client.py:set_value` (`frappe.set_value` for server code, e.g. `kanban_board.py`): the document that was
/// saved.
pub(crate) async fn set_doc_value(
    ctx: &mut Ctx,
    doctype: &str,
    name: Json,
    fieldname: Json,
    value: Json,
) -> FrappeResult<DocState> {
    if let Json::String(f) = &fieldname
        && karat_core::document::DEFAULT_FIELDS
            .iter()
            .chain(karat_core::document::CHILD_TABLE_FIELDS)
            .any(|s| s == f)
    {
        return Err(ctx.throw(ExcType::ValidationError, "Cannot edit standard fields"));
    }
    let values = set_value_values(&fieldname, &value)?;
    let meta = karat_meta::get_meta(ctx, doctype)
        .await
        .map_err(FrappeError::from)?;
    let mut st = if !meta.istable() {
        let mut st = get_doc2(ctx, &Json::String(doctype.to_owned()), &name).await?;
        let values = values_map(values)?;
        // `doc.update(values)`, then `doc.save()`: keys of `values` shadow `Document` methods (review finding L1a-41).
        shadow::note_table_rows(&mut st, &values);
        let values = values
            .iter()
            .map(|(k, v)| (k.clone(), pyval::from_json(v)))
            .collect();
        child::update_values(&mut st.doc, &st.metas, values)?;
        st.from_client = true;
        st.shadow_path = Some(shadow::Path::LoadedUpdate);
        st.shadow_tail = shadow::Tail::CopyAsDict;
        st
    } else {
        let Some(row) = child_row_parent(ctx, doctype, &name, &["parenttype", "parent"]).await?
        else {
            return Err(no_attribute(&Json::Null, "parenttype"));
        };
        let [parenttype, parent] = [&row[0], &row[1]].map(Value::to_json);
        let mut st = get_doc2(ctx, &parenttype, &parent).await?;
        // `doc.getone({"doctype": doctype, "name": name})`: in `get_all_children` order.
        let Some(child_row) = st
            .doc
            .children
            .values_mut()
            .flatten()
            .find(|r| r.doctype == doctype && row_name_is(r, &name))
        else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        };
        let values = values_map(values)?;
        update_row(child_row, &values);
        st
    };
    lifecycle::save(ctx, &mut st).await?;
    Ok(st)
}

/// `client.py:delete_doc(doctype, name)`: a child row is deleted through its parent (`parent.remove(row)` +
/// `parent.save()`, `idx` is renumbered, the parent's `on_update` runs); otherwise `frappe.delete_doc(doctype, name,
/// ignore_missing=False)`.
pub async fn delete_doc(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<()> {
    if !is_table(ctx, Some(&Json::String(doctype.to_owned()))).await? {
        // `frappe.delete_doc(doctype, name, ignore_missing=False)`: an unknown DocType -> the `DoesNotExistError` of
        // the `is_virtual_doctype` (`get_meta`) inside it.
        let opts = DeleteOpts {
            ignore_missing: false,
            ..DeleteOpts::default()
        };
        delete::delete_doc(ctx, doctype, &name_value(name), &opts).await?;
        return Ok(());
    }
    let Some(row) =
        child_row_parent(ctx, doctype, name, &["parenttype", "parent", "parentfield"]).await?
    else {
        return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype(doctype));
    };
    let [parenttype, parent, parentfield] = [&row[0], &row[1], &row[2]].map(Value::to_json);
    let mut st = get_doc2(ctx, &parenttype, &parent).await?;
    let parent_doctype = st.doc.doctype.clone();
    let allowed = karat_perm::has_permission(
        ctx,
        karat_perm::HasPerm::new(&parent_doctype, "write").doc(&st.doc),
    )
    .await?;
    if !allowed {
        return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype(doctype));
    }
    let parentfield = parentfield.as_str().unwrap_or_default().to_owned();
    // `for row in parent.get(parentfield)`.
    let Some(rows) = st.doc.children.get(&parentfield) else {
        return iter_non_table_rows(st.doc.get(&parentfield));
    };
    let found = rows
        .iter()
        .find(|r| row_name_is(r, name))
        .and_then(|r| r.get("name").map(pyval::cstr));
    if let Some(row_name) = found {
        child::remove(&mut st.doc, &parentfield, &row_name);
        lifecycle::save(ctx, &mut st).await?;
    }
    Ok(())
}

/// `for row in parent.get(parentfield): row.name` if the row's `parentfield` in the DB is not a Table field of the
/// parent (inconsistent data): None/a number cannot be iterated, text is iterated per character (`AttributeError` on
/// `.name`; empty text is not iterated at all).
fn iter_non_table_rows(v: Option<&Value>) -> FrappeResult<()> {
    let v = v.unwrap_or(&Value::Null);
    match pyval::as_str(v) {
        Some("") => Ok(()),
        Some(_) => Err(FrappeError::new(
            ExcType::AttributeError,
            "'str' object has no attribute 'name'",
        )),
        None => Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", pyval::py_type_name(v)),
        )),
    }
}

/// `@frappe.whitelist(methods=["DELETE", "POST"]) def delete(doctype: str, name: str | int)`: 200 `{}`.
fn delete<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        delete_doc(ctx, &doctype, &name).await?;
        Ok(None)
    })
}

/// `doc.pop("flags", None)` on the elements of `docs` in `bulk_update` (outside the `try`).
fn pop_flags(doc: &mut Json) -> FrappeResult<()> {
    match doc {
        Json::Object(m) => {
            m.shift_remove("flags");
            Ok(())
        }
        Json::Array(_) => Err(FrappeError::new(
            ExcType::TypeError,
            "pop expected at most 1 argument, got 2",
        )),
        other => Err(no_attribute(other, "pop")),
    }
}

/// `doc[key]` of a dict in `bulk_update` (`KeyError` if missing).
fn item(doc: &Map<String, Json>, key: &str) -> FrappeResult<Json> {
    doc.get(key)
        .cloned()
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{key}'")))
}

/// `existing_doc.update(doc)` mutates the child row dicts in `doc` (`_init_child`: `value["doctype"] = doctype`).
fn mark_child_rows(doc: &mut Map<String, Json>, st: &DocState) {
    for (fieldname, child_doctype) in st.metas.parent.table_doctypes(true) {
        if let Some(Json::Array(rows)) = doc.get_mut(&fieldname) {
            for row in rows.iter_mut() {
                if let Json::Object(r) = row {
                    r.insert("doctype".into(), Json::String(child_doctype.clone()));
                }
            }
        }
    }
}

/// One `bulk_update` document inside the `try`.
async fn bulk_update_one(ctx: &mut Ctx, doc: &mut Map<String, Json>) -> FrappeResult<()> {
    let doctype = item(doc, "doctype")?;
    let docname = item(doc, "docname")?;
    let mut st = get_doc2(ctx, &doctype, &docname).await?;
    mark_child_rows(doc, &st);
    let values = doc
        .iter()
        .map(|(k, v)| (k.clone(), pyval::from_json(v)))
        .collect();
    child::update_values(&mut st.doc, &st.metas, values)?;
    lifecycle::save(ctx, &mut st).await
}

/// Body of `client.py:bulk_update` after `json.loads(docs)`: the exception of each document is caught **without a
/// savepoint** and collected in `failed_docs` (`exc` = text in the style of a Karat traceback, DEV-1); the `msgprint`
/// messages of failed documents still go into `_server_messages`.
///
/// Except D-4 (`NotImplementedError`, review findings L3-01/L5-01/L6-01, K22): it has no upstream counterpart (in the
/// oracle that save finishes completely), so `except Exception` must not swallow it. Some D-4s only appear after
/// `db_update` (e.g. `attach_files_to_document` in `on_update`, stub S-DOC-17); if swallowed, the commit at the end of
/// the request stores a partial write without the rejected effect. The error is passed on: the pipeline rolls the
/// request back and answers 501, the same as the guard of `karat_doc::delete::delete_bulk`. Earlier documents of the
/// batch are rolled back too, except those whose save commits in the middle: Custom Field (`updatedb`) and User
/// (sessions and password) stay stored, and a batch with a DocType is rejected up front ([`check_doctype_batch`]).
pub(crate) async fn bulk_update_docs(ctx: &mut Ctx, docs: &Json) -> FrappeResult<Json> {
    let items = py_iter(docs).ok_or_else(|| not_iterable(docs))?;
    check_doctype_batch("frappe.client.bulk_update", &items, |doc| {
        doc.get("doctype").and_then(Json::as_str) == Some("DocType")
    })?;
    let mut failed = Vec::new();
    for mut doc in items {
        pop_flags(&mut doc)?;
        let Json::Object(mut map) = doc else {
            continue;
        };
        if let Err(mut e) = bulk_update_one(ctx, &mut map).await {
            ctx.absorb_pending_message(&mut e);
            if e.exc == ExcType::NotImplementedError {
                return Err(e);
            }
            failed.push(json!({ "doc": Json::Object(map), "exc": e.to_string() }));
        }
    }
    Ok(json!({ "failed_docs": failed }))
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def bulk_update(docs: str)` (see [`bulk_update_docs`]).
fn bulk_update<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let docs = json_loads(args.str("docs").unwrap_or_default())?;
        Ok(Some(bulk_update_docs(ctx, &docs).await?))
    })
}

pub fn register(reg: &mut Registry) {
    let post_put = ["POST", "PUT"];
    reg.method(
        MethodSpec::new("frappe.client.insert", insert)
            .methods(&post_put)
            .params(&[Param::optional("doc", STR_DICT)]),
    );
    reg.method(
        MethodSpec::new("frappe.client.insert_many", insert_many)
            .methods(&post_put)
            .params(&[Param::optional("docs", STR_LIST_DICT)]),
    );
    reg.method(
        MethodSpec::new("frappe.client.save", save)
            .methods(&post_put)
            .params(&[Param::required("doc", STR_DICT)]),
    );
    reg.method(
        MethodSpec::new("frappe.client.set_value", set_value)
            .methods(&post_put)
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", STR_INT),
                Param::required("fieldname", STR_DICT),
                Param::optional("value", ParamType::Any),
            ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.submit", submit)
            .methods(&post_put)
            .params(&[Param::required("doc", STR_DICT)]),
    );
    reg.method(
        MethodSpec::new("frappe.client.cancel", cancel)
            .methods(&post_put)
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", STR_INT),
            ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.delete", delete)
            .methods(&["DELETE", "POST"])
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", STR_INT),
            ]),
    );
    reg.method(
        MethodSpec::new("frappe.client.bulk_update", bulk_update)
            .methods(&post_put)
            .params(&[Param::required("docs", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_line(r: FrappeResult<Map<String, Json>>) -> String {
        r.err().map(|e| e.exception_line()).unwrap_or_default()
    }

    #[test]
    fn dict_from_dict_and_pairs() {
        assert_eq!(
            py_dict(&json!({"a": 1})).ok(),
            Some(json!({"a": 1}).as_object().cloned().unwrap_or_default())
        );
        let m = py_dict(
            &json!([["doctype", "KT Simple"], "ab", {"k": 1, "v": 2}, [1, null], ["doctype", "X"]]),
        );
        assert_eq!(
            m.ok().map(Json::Object),
            Some(json!({"doctype": "X", "a": "b", "k": "v", "1": null}))
        );
        assert_eq!(py_dict(&json!("")).ok(), Some(Map::new()));
    }

    #[test]
    fn dict_error_python_314() {
        assert_eq!(
            err_line(py_dict(&Json::Null)),
            "TypeError: 'NoneType' object is not iterable"
        );
        assert_eq!(
            err_line(py_dict(&json!(5))),
            "TypeError: 'int' object is not iterable"
        );
        assert_eq!(
            err_line(py_dict(&json!([1]))),
            "Cannot convert dictionary update sequence element #0 to a sequence"
        );
        assert_eq!(
            err_line(py_dict(&json!([["a", 1], null]))),
            "Cannot convert dictionary update sequence element #1 to a sequence"
        );
        assert_eq!(
            err_line(py_dict(&json!("ab"))),
            "ValueError: dictionary update sequence element #0 has length 1; 2 is required"
        );
        assert_eq!(
            err_line(py_dict(&json!([[1, 2, 3]]))),
            "ValueError: dictionary update sequence element #0 has length 3; 2 is required"
        );
        assert_eq!(
            err_line(py_dict(&json!([[[1], 2]]))),
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')"
        );
    }

    #[test]
    fn set_value_falsy() {
        // JSON value 0: falsy, fieldname is not JSON -> {fieldname: ""}.
        assert_eq!(
            set_value_values(&json!("qty"), &json!(0)).ok(),
            Some(json!({"qty": ""}))
        );
        // form "0": truthy.
        assert_eq!(
            set_value_values(&json!("qty"), &json!("0")).ok(),
            Some(json!({"qty": "0"}))
        );
        // fieldname is a JSON dict as a string.
        assert_eq!(
            set_value_values(&json!("{\"qty\": 3}"), &Json::Null).ok(),
            Some(json!({"qty": 3}))
        );
        assert_eq!(
            set_value_values(&json!("5"), &Json::Null).ok(),
            Some(json!(5))
        );
        assert_eq!(
            set_value_values(&json!({"qty": 1}), &json!(false)).ok(),
            Some(json!({"qty": 1}))
        );
        assert_eq!(
            set_value_values(&json!({"qty": 1}), &json!(2))
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: cannot use 'dict' as a dict key (unhashable type: 'dict')".into())
        );
        assert_eq!(
            values_map(json!([1])).err().map(|e| e.exception_line()),
            Some("AttributeError: 'list' object has no attribute 'items'".into())
        );
    }

    /// Review findings L1d-41/L1d-43: the fallback `{fieldname: ""}` is only for `JSONDecodeError`
    /// (`except ValueError`); text that Python's `json.loads` accepts but that cannot be represented (NaN, integers
    /// outside 64-bit) is D-4 S-DOC-20, not silently `{text: ""}` or a float; nesting above 128 gives its real value.
    #[test]
    fn set_value_json_loads_stdlib() {
        let exc = |f: &str| {
            set_value_values(&json!(f), &Json::Null)
                .err()
                .map(|e| e.exc)
        };
        assert_eq!(
            exc(r#"{"title": 99999999999999999999}"#),
            Some(ExcType::NotImplementedError)
        );
        assert_eq!(
            exc(r#"{"title": "x", "qty": NaN}"#),
            Some(ExcType::NotImplementedError)
        );
        assert_eq!(exc(r#"{"qty": 1e400}"#), Some(ExcType::NotImplementedError));
        assert_eq!(exc("NaN"), Some(ExcType::NotImplementedError));
        let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
        assert_eq!(exc(&over), Some(ExcType::JSONDecodeError));
        assert_eq!(
            set_value_values(&json!("{bukan json"), &Json::Null).ok(),
            Some(json!({"{bukan json": ""}))
        );
        let deep = format!("{{\"zz\": {}{}}}", "[".repeat(200), "]".repeat(200));
        let v = set_value_values(&json!(deep), &Json::Null).ok();
        assert!(v.is_some_and(|v| v.get("zz").is_some()));
        assert_eq!(
            exc(&"[".repeat(karat_core::html::PY_JSON_MAX_DEPTH + 1)),
            Some(ExcType::RecursionError)
        );
    }

    /// Review finding L3-02 (K22): REST write responses use [`masked_as_dict`]; the mask placeholder of Int/Currency
    /// (and of child rows) is not coerced to 0 as in a plain `as_dict`, with or without `no_nulls` (v1).
    #[test]
    fn numeric_mask_placeholder_does_not_become_zero() {
        use indexmap::IndexMap;
        use karat_core::{DocMeta, MetaRow};
        let df = |n: &str, t: &str, opts: Option<&str>| {
            let mut v = IndexMap::new();
            v.insert("fieldname".into(), Value::from(n));
            v.insert("fieldtype".into(), Value::from(t));
            if let Some(o) = opts {
                v.insert("options".into(), Value::from(o));
            }
            MetaRow::new("DocField", v)
        };
        let mut parent = DocMeta::new("KT Mask");
        parent.fields = vec![
            df("qty", "Int", None),
            df("rate", "Currency", None),
            df("note", "Data", None),
            df("rows", "Table", Some("KT Mask Row")),
        ];
        let mut row_meta = DocMeta::new("KT Mask Row");
        row_meta.fields = vec![df("pct", "Percent", None)];
        let mut metas = karat_doc::Metas::single(parent);
        metas.set_meta(std::sync::Arc::new(row_meta));

        let mut doc = Document::new("KT Mask");
        doc.set("name", Value::from("m1"));
        doc.set("qty", Value::from("XXXXXXXX"));
        doc.set("rate", Value::from("XXXXXXXX"));
        doc.set("note", Value::Null);
        let mut row = Document::new("KT Mask Row");
        row.set("name", Value::from("r1"));
        row.set("pct", Value::from("XXXXXXXX"));
        doc.children.insert("rows".into(), vec![row]);
        let mut masked = MaskedNames::default();
        masked.parent.extend(["qty".to_owned(), "rate".to_owned()]);
        masked
            .children
            .insert("rows".into(), ["pct".to_owned()].into_iter().collect());

        let plain = karat_doc::as_dict(&doc, &metas, AsDict::default()).unwrap();
        assert_eq!(plain["qty"], json!(0));
        for no_nulls in [false, true] {
            let d = masked_as_dict(&doc, &metas, &masked, AsDict { no_nulls }).unwrap();
            assert_eq!(d["qty"], json!("XXXXXXXX"), "no_nulls={no_nulls}");
            assert_eq!(d["rate"], json!("XXXXXXXX"), "no_nulls={no_nulls}");
            assert_eq!(
                d["rows"][0]["pct"],
                json!("XXXXXXXX"),
                "no_nulls={no_nulls}"
            );
            assert_eq!(d.contains_key("note"), !no_nulls);
        }
    }

    /// `Document.append` with a key that is not text (the oracle's expectation is in
    /// `write/client/review_insert_parentfield`).
    #[test]
    fn append_non_text_key() {
        let line = |v: Json| append_key_error(&v).exception_line();
        assert_eq!(
            line(json!(["items"])),
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')"
        );
        assert_eq!(
            line(json!(["ité"])),
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')"
        );
        assert_eq!(
            line(json!({"a": 1})),
            "TypeError: cannot use 'dict' as a dict key (unhashable type: 'dict')"
        );
        assert_eq!(line(json!(5)), "AttributeError: 5");
        assert_eq!(line(json!(1.5)), "AttributeError: 1.5");
        assert_eq!(line(json!(true)), "AttributeError: True");
    }

    #[test]
    fn bulk_update_pop_flags() {
        let mut d = json!({"doctype": "KT Simple", "flags": {"x": 1}, "docname": "a"});
        assert!(pop_flags(&mut d).is_ok());
        assert_eq!(d, json!({"doctype": "KT Simple", "docname": "a"}));
        let mut l = json!([1]);
        assert_eq!(
            pop_flags(&mut l).err().map(|e| e.exception_line()),
            Some("TypeError: pop expected at most 1 argument, got 2".into())
        );
        let mut s = json!("x");
        assert_eq!(
            pop_flags(&mut s).err().map(|e| e.exception_line()),
            Some("AttributeError: 'str' object has no attribute 'pop'".into())
        );
        let m = Map::new();
        assert_eq!(
            item(&m, "doctype").err().map(|e| e.to_string()),
            Some("KeyError: 'doctype'".into())
        );
    }

    #[test]
    fn row_with_non_table_parentfield() {
        let line = |v: Option<&Value>| iter_non_table_rows(v).err().map(|e| e.exception_line());
        assert_eq!(
            line(None),
            Some("TypeError: 'NoneType' object is not iterable".into())
        );
        assert_eq!(
            line(Some(&Value::Int(3))),
            Some("TypeError: 'int' object is not iterable".into())
        );
        assert_eq!(
            line(Some(&Value::Str("abc".into()))),
            Some("AttributeError: 'str' object has no attribute 'name'".into())
        );
        assert!(iter_non_table_rows(Some(&Value::Str(String::new()))).is_ok());
    }

    #[test]
    fn python_length() {
        assert_eq!(py_len(&json!([1, 2])).ok(), Some(2));
        assert_eq!(py_len(&json!("ab")).ok(), Some(2));
        assert_eq!(
            py_len(&Json::Null).err().map(|e| e.exception_line()),
            Some("TypeError: object of type 'NoneType' has no len()".into())
        );
    }

    /// DB tests (need `KARAT_TEST_SITES`, a private DB that holds the snapshot; all document writes are rolled back,
    /// unique series keys are deleted):
    ///
    /// ```text
    /// KARAT_DB=karat_m3s14 KARAT_SITES_DIR=var/sites-karat_m3s14 scripts/karat-env.sh
    /// KARAT_TEST_SITES=$PWD/var/sites-karat_m3s14 cargo test -p karat-desk --lib client_write
    /// ```
    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]

        use super::super::*;
        use karat_core::tx::TxEvent;
        use karat_core::{RequestHead, Site, SystemClock};
        use std::path::PathBuf;
        use std::sync::Arc;

        const GETSERIES_SQL: &str = "SELECT `current` FROM `tabSeries` WHERE `name`=? FOR UPDATE";

        async fn site() -> Option<Arc<Site>> {
            let sites = std::env::var("KARAT_TEST_SITES").ok()?;
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            Some(sites.get("karat.localhost").await.unwrap())
        }

        async fn ctx_for(site: Arc<Site>) -> Ctx {
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site,
                RequestHead::for_test("POST", "/api/method/frappe.client.insert", &[]),
                Arc::new(SystemClock),
                ss,
            );
            ctx.set_user("Administrator", Some("System User".into()));
            ctx
        }

        /// A unique `tabSeries` key (`current` 0) in its own transaction, so that `getseries` only locks a row.
        async fn series_key(site: &Arc<Site>, add: bool) -> String {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let key = format!("E2ECW{}-", nanos % 1_000_000_000);
            if add {
                let mut setup = ctx_for(site.clone()).await;
                karat_db::execute(
                    &mut setup.db,
                    "INSERT INTO `tabSeries` (`name`, `current`) VALUES (?, 0)",
                    &[Value::from(key.as_str())],
                )
                .await
                .unwrap();
                setup.db.commit_and_chain().await.unwrap();
            }
            key
        }

        async fn delete_key(site: &Arc<Site>, key: &str) {
            let mut setup = ctx_for(site.clone()).await;
            karat_db::execute(
                &mut setup.db,
                "DELETE FROM `tabSeries` WHERE `name` = ?",
                &[Value::from(key)],
            )
            .await
            .unwrap();
            setup.db.commit_and_chain().await.unwrap();
        }

        fn payload(key: &str) -> Map<String, Json> {
            let v = json!({"doctype": "KT Series", "naming_series": format!("{key}.####"),
                           "title": "e2e-s14-client-write-db"});
            v.as_object().cloned().unwrap()
        }

        /// Statements of the request transaction (without `Detached`) before `getseries`.
        fn before_getseries(events: &[TxEvent]) -> Vec<String> {
            let sqls: Vec<String> = events
                .iter()
                .skip_while(|e| !matches!(e, TxEvent::Begin))
                .filter_map(|e| match e {
                    TxEvent::Statement { sql, .. } => Some(sql.clone()),
                    _ => None,
                })
                .collect();
            let pos = sqls
                .iter()
                .position(|s| s == GETSERIES_SQL)
                .unwrap_or_else(|| panic!("getseries was not recorded: {sqls:#?}"));
            sqls[..pos].to_vec()
        }

        /// M3-D5 (handoff-wave2 section 2 item 2): `frappe.client.insert` of KT Series in an Administrator session
        /// after the cache is warm. `frappe.is_table` (meta from the cache), `get_controller`, and `insert` read
        /// nothing in the request transaction before `getseries`, so 50 concurrent inserts do not fail with 1020.
        #[tokio::test]
        async fn insert_doc_first_statement_is_getseries() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let key = series_key(&site, true).await;
            let mut ctx = ctx_for(site.clone()).await;
            insert_doc(&mut ctx, payload(&key)).await.unwrap();
            ctx.db.rollback_and_chain().await.unwrap();

            ctx.db.start_recording();
            let st = insert_doc(&mut ctx, payload(&key)).await.unwrap();
            let events = ctx.db.stop_recording();
            ctx.db.rollback_and_chain().await.unwrap();
            delete_key(&site, &key).await;
            assert_eq!(st.doc.name(), Some(format!("{key}0001").as_str()));
            let before = before_getseries(&events);
            assert!(
                before.is_empty(),
                "transaction reads before naming: {before:#?}"
            );
        }

        /// The same for `frappe.client.save` of a new document (`__islocal`, `get_doc(dict)`, then `save()` = insert).
        #[tokio::test]
        async fn save_new_first_statement_is_getseries() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let key = series_key(&site, true).await;
            let mut ctx = ctx_for(site.clone()).await;
            let mut local = payload(&key);
            local.insert("__islocal".into(), json!(1));
            let mut st = doc_from_dict(&mut ctx, local.clone()).await.unwrap();
            lifecycle::save(&mut ctx, &mut st).await.unwrap();
            ctx.db.rollback_and_chain().await.unwrap();

            ctx.db.start_recording();
            let mut st = doc_from_dict(&mut ctx, local).await.unwrap();
            st.shadow_path = Some(shadow::path_of(&st));
            lifecycle::save(&mut ctx, &mut st).await.unwrap();
            let events = ctx.db.stop_recording();
            ctx.db.rollback_and_chain().await.unwrap();
            delete_key(&site, &key).await;
            assert_eq!(st.doc.name(), Some(format!("{key}0001").as_str()));
            let before = before_getseries(&events);
            assert!(
                before.is_empty(),
                "transaction reads before naming: {before:#?}"
            );
        }

        /// `insert_doc` of a child row: the parent is loaded and saved, and the parent with the new row is returned
        /// (`parent.append` + `parent.save()`); without parent/parentfield -> 417.
        #[tokio::test]
        async fn insert_doc_child_through_parent() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let mut ctx = ctx_for(site).await;
            let parent = json!({"doctype": "KT Ref Doc", "title": "e2e-s14-client-write-child",
                                "items": [{"note": "a"}]});
            let st = insert_doc(&mut ctx, parent.as_object().cloned().unwrap())
                .await
                .unwrap();
            let name = st.doc.name().unwrap().to_owned();
            let child = json!({"doctype": "KT Ref Doc Item", "parenttype": "KT Ref Doc", "parent": name,
                               "parentfield": "items", "note": "b"});
            let st = insert_doc(&mut ctx, child.as_object().cloned().unwrap())
                .await
                .unwrap();
            assert_eq!(st.doc.doctype, "KT Ref Doc");
            let notes: Vec<String> = st.doc.children["items"]
                .iter()
                .map(|r| r.get("note").map(pyval::cstr).unwrap_or_default())
                .collect();
            assert_eq!(notes, ["a", "b"]);
            let without_parent = json!({"doctype": "KT Ref Doc Item", "parenttype": "KT Ref Doc",
                                      "parentfield": "items", "note": "c"});
            let err = insert_doc(&mut ctx, without_parent.as_object().cloned().unwrap())
                .await
                .err()
                .unwrap();
            assert_eq!(err.exc, ExcType::ValidationError);
            ctx.db.rollback_and_chain().await.unwrap();
        }

        /// Review findings L3-01/L5-01/L6-01 (K22): a D-4 in the middle of `bulk_update` (an Attach changed to a URL ->
        /// `attach_files_to_document` in `on_update`, stub S-DOC-17, after `db_update`) is passed on as
        /// `NotImplementedError`, not put into `failed_docs` and committed; other errors stay in `except Exception`.
        #[tokio::test]
        async fn bulk_update_does_not_swallow_d4() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let mut ctx = ctx_for(site).await;
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let types_name = format!("e2e-s21-bu-{}", nanos % 1_000_000_000);
            let simple = json!({"doctype": "KT Simple", "title": "e2e-s21-bulk-update"});
            let simple = insert_doc(&mut ctx, simple.as_object().cloned().unwrap())
                .await
                .unwrap();
            let simple_name = simple.doc.name().unwrap().to_owned();
            let types =
                json!({"doctype": "KT Types", "name": types_name, "title": "e2e-s21-bulk-update"});
            insert_doc(&mut ctx, types.as_object().cloned().unwrap())
                .await
                .unwrap();

            // Ordinary error: still collected in failed_docs.
            let out = bulk_update_docs(
                &mut ctx,
                &json!([{"doctype": "KT Simple", "docname": "e2e-s21-tidak-ada", "title": "x"}]),
            )
            .await
            .unwrap();
            assert_eq!(out["failed_docs"].as_array().map(Vec::len), Some(1));

            // D-4 in the second document after the db_update of the first: passed on, the pipeline rolls the first
            // document back too. Trigger: an Int from a float >= 2^63 (registry row S-DOC-20, `serialize.rs:cint_exact`
            // through `get_valid_dict`). Since `9566f0d` (S9, S-DOC-17) a URL attachment whose File insert fails is no
            // longer a D-4 (`file/utils.py:attach_files_to_document` -> `log_error("Error Attaching File")`), so it
            // cannot be used as the trigger.
            let docs = json!([
                {"doctype": "KT Simple", "docname": simple_name, "title": "e2e-s21-bulk-update-baru"},
                {"doctype": "KT Types", "docname": types_name, "count": 1e30}
            ]);
            let err = bulk_update_docs(&mut ctx, &docs).await.err().unwrap();
            assert_eq!(err.exc, ExcType::NotImplementedError, "{err}");
            assert!(
                err.to_string()
                    .contains("Int value outside i64 (unbounded Python int)"),
                "{err}"
            );
            ctx.db.rollback_and_chain().await.unwrap();
        }
    }
}
