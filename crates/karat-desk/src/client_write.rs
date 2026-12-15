//! Method tulis `frappe/client.py` (FR-API-3, docs/m3/writeapi.md 2.5 dan 3.7): `insert`, `insert_many`, `save`,
//! `set_value`, `submit`, `cancel`, `delete`, `bulk_update`, serta [`insert_doc`] dan [`delete_doc`] yang juga
//! dipakai REST v2.
//!
//! Semua method `methods=["POST", "PUT"]` kecuali `delete` (`["DELETE", "POST"]`). Tipe argumen mengikuti anotasi
//! upstream (pydantic, [`ParamType::Union`]). Respons dokumen = `copy_with_fieldlevel_read_permissions().as_dict()`
//! dengan null, dibangun dari dokumen di memori (M3-D10); field ber-mask dikirim apa adanya seperti `get_valid_dict`
//! ([`restore_masked`]).

use crate::form::load::restore_masked;
use crate::rest::{self, DocTarget};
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

/// `client.py:insert_many`: batas dokumen per request.
const INSERT_MANY_LIMIT: usize = 200;

/// `type(x).__name__` untuk nilai hasil `json.loads`.
fn type_name(v: &Json) -> &'static str {
    karat_db::query::py::type_name(v)
}

/// Kunci dict Python dari nilai JSON (`dict.__setitem__`): list dan dict tidak hashable (pesan Python 3.14), nilai
/// lain menjadi kunci teks (`str` apa adanya, angka/bool/None lewat `repr`).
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

/// Elemen iterasi Python atas nilai hasil `json.loads`: list -> elemen, dict -> kunci, str -> karakter. Nilai lain
/// tidak bisa diiterasi (None bila demikian).
fn py_iter(v: &Json) -> Option<Vec<Json>> {
    match v {
        Json::Array(items) => Some(items.clone()),
        Json::Object(map) => Some(map.keys().cloned().map(Json::String).collect()),
        Json::String(s) => Some(s.chars().map(|c| Json::String(c.to_string())).collect()),
        _ => None,
    }
}

/// `TypeError: '<tipe>' object is not iterable`.
fn not_iterable(v: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("'{}' object is not iterable", type_name(v)),
    )
}

/// `frappe._dict(doc)` = `dict(doc)`: dict disalin; list/str diiterasi sebagai pasangan kunci-nilai (pesan error
/// Python 3.14: elemen yang tidak bisa diiterasi mendapat catatan `Cannot convert dictionary update sequence element
/// #i to a sequence`, yang menjadi baris terakhir traceback); nilai lain `TypeError` tidak bisa diiterasi.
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

/// `json.loads(text)` stdlib (`frappe/client.py:insert/insert_many/save/submit/bulk_update`): keputusan terima/tolak
/// Python, nilai yang tidak bisa diwakili D-4 ([`karat_meta::user_settings::json_loads_stdlib`]).
fn json_loads(text: &str) -> FrappeResult<Json> {
    karat_meta::user_settings::json_loads_stdlib(text)
}

/// Argumen `str | X`: string di-`json.loads`, selain itu apa adanya.
fn loads_if_str(v: &Json) -> FrappeResult<Json> {
    match v {
        Json::String(s) => json_loads(s),
        other => Ok(other.clone()),
    }
}

/// `ImportError` `load_doctype_module(doctype, "Core")` untuk DocType yang tidak ada (`get_controller`).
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

/// `get_controller(doctype)` sebelum `Document(**d)`: DocType yang tidak ada -> `ImportError`, bukan
/// `DoesNotExistError` meta.
pub(crate) async fn check_controller(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    match karat_meta::get_meta(ctx, doctype).await {
        Ok(_) => Ok(()),
        Err(karat_meta::MetaError::NotFound { .. }) => Err(import_error(ctx, doctype).await?),
        Err(e) => Err(e.into()),
    }
}

/// `frappe.get_doc(dict)` dari dict klien: `ImportError` DocType tak dikenal lebih dulu, lalu
/// [`DocState::from_dict`] (`"doctype" is a required key`, doctype bukan teks).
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

/// `frappe.get_doc(first, second)` (dua argumen posisional, `simple_singledispatch` atas tipe argumen pertama):
/// str -> `get_doc_str`, dict -> `get_doc_from_dict` (menolak argumen kedua), selain itu `ValueError`.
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

/// `get_doc(*args)` tanpa handler untuk tipe argumen pertama.
pub(crate) fn first_arg_error() -> FrappeError {
    FrappeError::new(
        ExcType::ValueError,
        "First non keyword argument must be a string or dict",
    )
}

/// `frappe.is_table(doctype)`: `doctype in <DocType istable=1>` (perbandingan persis; nilai bukan teks tidak pernah
/// cocok). Meta dari cache (M3-D5: tanpa consistent read sebelum `getseries`).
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

/// `doc.copy_with_fieldlevel_read_permissions().as_dict()`.
pub async fn response_dict(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Json> {
    Ok(Json::Object(
        copy_read_dict(ctx, st, AsDict::default()).await?,
    ))
}

/// `doc.copy_with_fieldlevel_read_permissions()` lalu `as_dict` dengan `opts` (`Document.__json__` = `as_dict(
/// no_nulls=True)` untuk respons v1, `.as_dict()` untuk v2 dan `frappe.client`). Placeholder mask field numerik
/// tetap `XXXXXXXX` ([`masked_as_dict`]).
pub(crate) async fn copy_read_dict(
    ctx: &mut Ctx,
    st: &DocState,
    opts: AsDict,
) -> FrappeResult<Map<String, Json>> {
    // `copy_with_fieldlevel_read_permissions()` lalu `as_dict()` pada dokumen klien (temuan review L1a-41). Respons
    // v1 (`no_nulls`) memanggil `as_dict` lewat `Document.__json__` saat `frappe/utils/response.py:as_json`
    // menserialisasi, di luar `frappe.api.handle`: TypeError-nya lolos ke gunicorn (500 HTML).
    shadow::reach(st, "copy_with_fieldlevel_read_permissions")?;
    if opts.no_nulls {
        // `json_handler` -> `doc.__json__()` sebelum `as_dict` (temuan review K32 L1a-3).
        shadow::json_handler(ctx, st).await?;
        shadow::reach(st, "as_dict").map_err(|e| FrappeError::uncaught(e.exc, e.message))?;
    } else {
        shadow::reach(st, "as_dict")?;
    }
    let (doc, masked) = perm_write::copy_with_fieldlevel_read_permissions_masked(ctx, st).await?;
    masked_as_dict(&doc, &st.metas, &masked, opts)
}

/// `as_dict` untuk dokumen yang sudah di-`mask_fields`: `model/document.py:get_valid_dict` meneruskan nilai field di
/// `flags.masked_fieldnames` yang truthy apa adanya, tanpa koersi fieldtype (placeholder tidak menjadi 0).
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

/// `client.py:insert_doc(doc)` untuk dict: DocType child disisipkan lewat induknya (`get_doc(parenttype, parent)`
/// tanpa cek izin, `append`, `parent.save()`) dan yang dikembalikan **induk**; selain itu `get_doc(doc).insert()`.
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
    // `frappe.get_doc(doc).insert()`: tanpa `save`/`_save`, lalu `copy_with_fieldlevel_read_permissions().as_dict()`
    // (temuan review L1a-41).
    st.shadow_path = Some(shadow::Path::ClientInsert);
    st.shadow_tail = shadow::Tail::CopyAsDict;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// `parent.append(key, doc)` dengan `key` bukan `str` (`frappe/model/document.py:Document.append`): langkah pertamanya
/// `self.__dict__.get(key)`, jadi list/dict gagal `TypeError` unhashable; key hashable (int/float/bool, tidak pernah
/// field Table) sampai ke `_init_child` -> `AttributeError(key)` dengan teks `str(key)` (temuan review L6-03, K22).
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

/// `insert_doc(doc)` untuk nilai hasil `json.loads` apa pun (`frappe._dict(doc)` lebih dulu).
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

/// `len(x)` Python untuk nilai hasil `json.loads`.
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
        let mut names = Vec::new();
        for doc in py_iter(&docs).unwrap_or_default() {
            let st = insert_doc_json(ctx, &doc).await?;
            names.push(st.doc.get("name").map_or(Json::Null, Value::to_json));
        }
        Ok(Some(Json::Array(names)))
    })
}

/// `frappe.get_doc(doc)` untuk argumen `doc: str | dict` setelah `json.loads`: dict -> dokumen klien; str ->
/// `get_doc_str(doctype)`; selain itu `ValueError`.
async fn get_doc_from_arg(ctx: &mut Ctx, doc: Json) -> FrappeResult<DocState> {
    match doc {
        Json::Object(map) => doc_from_dict(ctx, map).await,
        Json::String(_) => get_doc2(ctx, &doc, &Json::Null).await,
        _ => Err(first_arg_error()),
    }
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def save(doc: str | dict[str, Any])`: dict menggantikan dokumen
/// (field yang tidak dikirim menjadi None).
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

/// `AttributeError: '<tipe>' object has no attribute '<attr>'`.
fn no_attribute(v: &Json, attr: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{}' object has no attribute '{attr}'", type_name(v)),
    )
}

/// `values` `set_value`: `not value` -> `fieldname` (str di-`json.loads`, gagal -> `{fieldname: ""}`); selain itu
/// `{fieldname: value}`.
fn set_value_values(fieldname: &Json, value: &Json) -> FrappeResult<Json> {
    if !karat_core::pystr::truthy(value) {
        return Ok(match fieldname {
            // `frappe/client.py:set_value`: `try: values = json.loads(fieldname) except ValueError: values =
            // {fieldname: ""}`. Hanya `JSONDecodeError` (subkelas `ValueError`) yang jatuh ke cadangan;
            // `RecursionError` dan D-4 (literal di luar 64-bit, NaN, ..., temuan review L1d-41/L1d-43) diteruskan.
            Json::String(f) => match json_loads(f) {
                Ok(v) => v,
                Err(e) if e.exc == ExcType::JSONDecodeError => json!({ f.as_str(): "" }),
                Err(e) => return Err(e),
            },
            other => other.clone(),
        });
    }
    let mut m = Map::new();
    m.insert(py_dict_key(fieldname)?, value.clone());
    Ok(Json::Object(m))
}

/// `Document.update(values)` untuk `values` bukan dict: `AttributeError` `.items`.
fn values_map(values: Json) -> FrappeResult<Map<String, Json>> {
    match values {
        Json::Object(m) => Ok(m),
        other => Err(no_attribute(&other, "items")),
    }
}

/// `Document.update(d)` baris child (tanpa field Table): `__dict__.update` kecuali `RESERVED_KEYWORDS`.
fn update_row(row: &mut Document, values: &Map<String, Json>) {
    for (k, v) in values {
        if !karat_core::model::RESERVED_KEYWORDS.contains(&k.as_str()) {
            row.set(k.clone(), pyval::from_json(v));
        }
    }
}

/// Nilai `name` argumen (`str | int`) sebagai nilai filter SQL.
fn name_value(name: &Json) -> Value {
    match name {
        Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
        other => pyval::from_json(other),
    }
}

/// `frappe.db.get_value(doctype, name, [fields...])` baris child (tanpa baris -> None).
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

/// `row.name == name` (`str | int` argumen).
fn row_name_is(row: &Document, name: &Json) -> bool {
    row.get("name")
        .is_some_and(|n| pyval::py_eq(n, &pyval::from_json(name)))
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def set_value(doctype: str, name: str | int, fieldname: str |
/// dict[str, Any], value: Any | None = None)`. Transport menentukan hasil: `value=0` JSON falsy (nilai diambil dari
/// `fieldname`), `value="0"` form truthy.
fn set_value<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let fieldname = args.get("fieldname").cloned().unwrap_or(Json::Null);
        let value = args.get("value").cloned().unwrap_or(Json::Null);
        if let Json::String(f) = &fieldname
            && karat_core::document::DEFAULT_FIELDS
                .iter()
                .chain(karat_core::document::CHILD_TABLE_FIELDS)
                .any(|s| s == f)
        {
            return Err(ctx.throw(ExcType::ValidationError, "Cannot edit standard fields"));
        }
        let values = set_value_values(&fieldname, &value)?;
        let meta = karat_meta::get_meta(ctx, &doctype)
            .await
            .map_err(FrappeError::from)?;
        let mut st = if !meta.istable() {
            let mut st = get_doc2(ctx, &Json::String(doctype.clone()), &name).await?;
            let values = values_map(values)?;
            // `doc.update(values)` lalu `doc.save()`: key `values` menutupi method `Document` (temuan review L1a-41).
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
            let Some(row) =
                child_row_parent(ctx, &doctype, &name, &["parenttype", "parent"]).await?
            else {
                return Err(no_attribute(&Json::Null, "parenttype"));
            };
            let [parenttype, parent] = [&row[0], &row[1]].map(Value::to_json);
            let mut st = get_doc2(ctx, &parenttype, &parent).await?;
            // `doc.getone({"doctype": doctype, "name": name})`: urutan `get_all_children`.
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
        Ok(Some(response_dict(ctx, &st).await?))
    })
}

/// `client.py:delete_doc(doctype, name)`: baris child dihapus lewat induknya (`parent.remove(row)` +
/// `parent.save()`, `idx` dinomori ulang, `on_update` induk jalan); selain itu `frappe.delete_doc(doctype, name,
/// ignore_missing=False)`.
pub async fn delete_doc(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<()> {
    if !is_table(ctx, Some(&Json::String(doctype.to_owned()))).await? {
        // `frappe.delete_doc(doctype, name, ignore_missing=False)`: DocType tak dikenal -> `DoesNotExistError` dari
        // `is_virtual_doctype` (`get_meta`) di dalamnya.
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

/// `for row in parent.get(parentfield): row.name` bila `parentfield` baris di DB bukan field Table induk (data tidak
/// konsisten): None/angka tidak bisa diiterasi, teks diiterasi per karakter (`AttributeError` pada `.name`; teks kosong
/// tidak diiterasi sama sekali).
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

/// `doc.pop("flags", None)` pada elemen `docs` `bulk_update` (di luar `try`).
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

/// `doc[key]` dict `bulk_update` (`KeyError` bila tidak ada).
fn item(doc: &Map<String, Json>, key: &str) -> FrappeResult<Json> {
    doc.get(key)
        .cloned()
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{key}'")))
}

/// `existing_doc.update(doc)` memutasi dict baris child di `doc` (`_init_child`: `value["doctype"] = doctype`).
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

/// Satu dokumen `bulk_update` di dalam `try`.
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

/// Isi `client.py:bulk_update` setelah `json.loads(docs)`: exception per dokumen ditangkap **tanpa savepoint** dan
/// dikumpulkan di `failed_docs` (`exc` = teks gaya traceback Karat, DEV-1); pesan `msgprint` dokumen gagal tetap
/// masuk `_server_messages`.
///
/// Kecuali D-4 (`NotImplementedError`, temuan review L3-01/L5-01/L6-01, K22): upstream tidak punya padanannya
/// (di oracle simpan itu selesai penuh), jadi `except Exception` tidak boleh menelannya. Sebagian D-4 baru muncul
/// sesudah `db_update` (mis. `attach_files_to_document` di `on_update`, stub S-DOC-17); bila ditelan, commit akhir
/// request menyimpan tulisan parsial tanpa efek yang ditolak. Error diteruskan: pipeline me-rollback seluruh
/// request (termasuk dokumen batch yang sudah tersimpan, tanpa commit di tengah) dan menjawab 501, sama dengan pagar
/// `karat_doc::delete::delete_bulk`.
pub(crate) async fn bulk_update_docs(ctx: &mut Ctx, docs: &Json) -> FrappeResult<Json> {
    let items = py_iter(docs).ok_or_else(|| not_iterable(docs))?;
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

/// `@frappe.whitelist(methods=["POST", "PUT"]) def bulk_update(docs: str)` (lihat [`bulk_update_docs`]).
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
    fn dict_dari_dict_dan_pasangan() {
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
        // JSON value 0: falsy, fieldname bukan JSON -> {fieldname: ""}.
        assert_eq!(
            set_value_values(&json!("qty"), &json!(0)).ok(),
            Some(json!({"qty": ""}))
        );
        // form "0": truthy.
        assert_eq!(
            set_value_values(&json!("qty"), &json!("0")).ok(),
            Some(json!({"qty": "0"}))
        );
        // fieldname JSON dict sebagai string.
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

    /// Temuan review L1d-41/L1d-43: cadangan `{fieldname: ""}` hanya untuk `JSONDecodeError` (`except ValueError`);
    /// teks yang diterima `json.loads` Python tetapi tidak bisa diwakili (NaN, integer di luar 64-bit) D-4 S-DOC-20,
    /// bukan diam-diam menjadi `{teks: ""}` atau float; nesting di atas 128 nyata.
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

    /// Temuan review L3-02 (K22): respons REST tulis memakai [`masked_as_dict`]; placeholder mask Int/Currency (dan
    /// baris child) tidak dikoersi menjadi 0 seperti `as_dict` polos, dengan atau tanpa `no_nulls` (v1).
    #[test]
    fn placeholder_mask_numerik_tidak_menjadi_nol() {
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

        let polos = karat_doc::as_dict(&doc, &metas, AsDict::default()).unwrap();
        assert_eq!(polos["qty"], json!(0));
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

    /// `Document.append` dengan key bukan teks (ekspektasi oracle di `write/client/review_insert_parentfield`).
    #[test]
    fn append_key_bukan_teks() {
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
    fn baris_parentfield_bukan_table() {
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
    fn panjang_python() {
        assert_eq!(py_len(&json!([1, 2])).ok(), Some(2));
        assert_eq!(py_len(&json!("ab")).ok(), Some(2));
        assert_eq!(
            py_len(&Json::Null).err().map(|e| e.exception_line()),
            Some("TypeError: object of type 'NoneType' has no len()".into())
        );
    }

    /// Uji DB (butuh `KARAT_TEST_SITES`, DB pribadi berisi snapshot; semua tulisan dokumen di-rollback, kunci seri
    /// unik dihapus):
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

        /// Kunci `tabSeries` unik (`current` 0) di transaksi sendiri, supaya `getseries` hanya mengunci baris.
        async fn kunci_seri(site: &Arc<Site>, add: bool) -> String {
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

        async fn hapus_kunci(site: &Arc<Site>, key: &str) {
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

        /// Statement transaksi request (tanpa `Detached`) sebelum `getseries`.
        fn sebelum_getseries(events: &[TxEvent]) -> Vec<String> {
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
                .unwrap_or_else(|| panic!("getseries tidak terekam: {sqls:#?}"));
            sqls[..pos].to_vec()
        }

        /// M3-D5 (handoff-wave2 bagian 2 butir 2): `frappe.client.insert` KT Series sesi Administrator setelah cache
        /// hangat. `frappe.is_table` (meta dari cache), `get_controller`, dan `insert` tidak membaca apa pun di
        /// transaksi request sebelum `getseries`, jadi 50 insert serentak tidak gagal 1020.
        #[tokio::test]
        async fn insert_doc_statement_pertama_getseries() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            };
            let key = kunci_seri(&site, true).await;
            let mut ctx = ctx_for(site.clone()).await;
            insert_doc(&mut ctx, payload(&key)).await.unwrap();
            ctx.db.rollback_and_chain().await.unwrap();

            ctx.db.start_recording();
            let st = insert_doc(&mut ctx, payload(&key)).await.unwrap();
            let events = ctx.db.stop_recording();
            ctx.db.rollback_and_chain().await.unwrap();
            hapus_kunci(&site, &key).await;
            assert_eq!(st.doc.name(), Some(format!("{key}0001").as_str()));
            let before = sebelum_getseries(&events);
            assert!(
                before.is_empty(),
                "bacaan transaksi sebelum penamaan: {before:#?}"
            );
        }

        /// Sama untuk `frappe.client.save` dokumen baru (`__islocal`, `get_doc(dict)` lalu `save()` = insert).
        #[tokio::test]
        async fn save_baru_statement_pertama_getseries() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            };
            let key = kunci_seri(&site, true).await;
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
            hapus_kunci(&site, &key).await;
            assert_eq!(st.doc.name(), Some(format!("{key}0001").as_str()));
            let before = sebelum_getseries(&events);
            assert!(
                before.is_empty(),
                "bacaan transaksi sebelum penamaan: {before:#?}"
            );
        }

        /// `insert_doc` baris child: induk dimuat lalu disimpan, dan yang dikembalikan induk dengan baris baru
        /// (`parent.append` + `parent.save()`); tanpa parent/parentfield -> 417.
        #[tokio::test]
        async fn insert_doc_child_lewat_induk() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
            let tanpa_parent = json!({"doctype": "KT Ref Doc Item", "parenttype": "KT Ref Doc",
                                      "parentfield": "items", "note": "c"});
            let err = insert_doc(&mut ctx, tanpa_parent.as_object().cloned().unwrap())
                .await
                .err()
                .unwrap();
            assert_eq!(err.exc, ExcType::ValidationError);
            ctx.db.rollback_and_chain().await.unwrap();
        }

        /// Temuan review L3-01/L5-01/L6-01 (K22): D-4 di tengah `bulk_update` (Attach berubah ke URL ->
        /// `attach_files_to_document` di `on_update`, stub S-DOC-17, sesudah `db_update`) diteruskan sebagai
        /// `NotImplementedError`, bukan masuk `failed_docs` lalu di-commit; error lain tetap `except Exception`.
        #[tokio::test]
        async fn bulk_update_tidak_menelan_d4() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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

            // Error biasa: tetap dikumpulkan di failed_docs.
            let out = bulk_update_docs(
                &mut ctx,
                &json!([{"doctype": "KT Simple", "docname": "e2e-s21-tidak-ada", "title": "x"}]),
            )
            .await
            .unwrap();
            assert_eq!(out["failed_docs"].as_array().map(Vec::len), Some(1));

            // D-4 pada dokumen kedua sesudah db_update dokumen pertama: diteruskan, dokumen pertama ikut di-rollback
            // pipeline. Pemicu: Int float >= 2^63 (baris registri S-DOC-20, `serialize.rs:cint_exact` lewat `get_valid_dict`).
            // Sejak `9566f0d` (S9, S-DOC-17) lampiran URL yang insert File-nya gagal tidak lagi D-4
            // (`file/utils.py:attach_files_to_document` -> `log_error("Error Attaching File")`), jadi tidak bisa
            // dipakai sebagai pemicu.
            let docs = json!([
                {"doctype": "KT Simple", "docname": simple_name, "title": "e2e-s21-bulk-update-baru"},
                {"doctype": "KT Types", "docname": types_name, "count": 1e30}
            ]);
            let err = bulk_update_docs(&mut ctx, &docs).await.err().unwrap();
            assert_eq!(err.exc, ExcType::NotImplementedError, "{err}");
            assert!(
                err.to_string()
                    .contains("nilai Int di luar i64 (int Python tak terbatas)"),
                "{err}"
            );
            ctx.db.rollback_and_chain().await.unwrap();
        }
    }
}
