//! File upload (FR-API-7, M4-D9, S10): `frappe/handler.py:upload_file` (v1 `/api/method/upload_file` and
//! `frappe.handler.upload_file`; v2 rule `/api/v2/method/upload_file`, S-HTTP-20), `check_write_permission`, and
//! `frappe/core/api/file.py` (`get_max_file_size`, `create_new_folder`, `move_file`, `unzip_file`, `zip_files`).
//! `get_attached_images`, `get_files_in_folder`, and `get_files_by_search_text` are in `file_read.rs`.

use indexmap::IndexMap;
use karat_core::limits::UPLOAD_IMAGE_BYTES;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::DocState;
use karat_doc::file::{FileContent, SiteFiles, mime, ops, store};
use karat_http::bridge::ApiArgs;
use karat_http::form::RequestFiles;
use karat_http::registry::{Args, Atom, MethodResult, MethodSpec, Param, ParamType};
use karat_http::{Endpoint, Registry};
use serde_json::Value as Json;
use std::sync::Arc;

/// `ALLOWED_MIMETYPES` (`handler.py` 28-46): uploads by Guest and by users without Desk access.
const ALLOWED_MIMETYPES: [&str; 17] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "application/pdf",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.oasis.opendocument.spreadsheet",
    "text/plain",
    "video/quicktime",
    "video/mp4",
    "text/csv",
    "audio/mp4",
    "audio/webm",
    "audio/ogg",
];

fn form(ctx: &Ctx, key: &str) -> Option<Json> {
    ctx.form_dict
        .get(key)
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
}

fn form_str(ctx: &Ctx, key: &str) -> Option<String> {
    form(ctx, key).map(|v| match v {
        Json::String(s) => s,
        other => other.to_string(),
    })
}

/// Python's `int(x)` for form values.
fn py_int(v: &Json) -> FrappeResult<i64> {
    match v {
        Json::Number(n) => n.as_i64().ok_or_else(|| {
            FrappeError::new(
                ExcType::ValueError,
                format!("invalid literal for int() with base 10: '{n}'"),
            )
        }),
        Json::Bool(b) => Ok(i64::from(*b)),
        Json::String(s) => karat_core::pystr::py_int_str(s).ok_or_else(|| {
            FrappeError::new(
                ExcType::ValueError,
                format!("invalid literal for int() with base 10: '{s}'"),
            )
        }),
        Json::Null => Err(FrappeError::new(
            ExcType::TypeError,
            "int() argument must be a string, a bytes-like object or a real number, not 'NoneType'",
        )),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                json_type(other)
            ),
        )),
    }
}

fn json_type(v: &Json) -> &'static str {
    match v {
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
        _ => "str",
    }
}

/// `User.has_desk_access()` (`core/doctype/user/user.py` 473-483).
async fn has_desk_access(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select count(*) as `n` from `tabRole` where `desk_access` = 1 and `name` in \
         (select `role` from `tabHas Role` where `parent` = ? and `parenttype` = 'User' and `parentfield` = 'roles')",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("n"))
        .is_some_and(|v| karat_doc::num::cint(v) > 0))
}

async fn system_settings(ctx: &mut Ctx) -> FrappeResult<Arc<karat_core::SingleDoc>> {
    Ok(karat_db::singles::get(&ctx.site, &mut ctx.db, "System Settings").await?)
}

/// `frappe/handler.py:upload_file()` (132-241). `None` = the chunks are not complete yet (`return` without a value).
pub async fn upload_file(ctx: &mut Ctx) -> FrappeResult<Option<Json>> {
    let ignore_permissions;
    let mut desk_user = true;
    if ctx.is_guest() {
        let ss = system_settings(ctx).await?;
        if !ss.truthy("allow_guests_to_upload_files") {
            return Err(FrappeError::new(ExcType::PermissionError, ""));
        }
        ignore_permissions = true;
        if let Some(allowed) = ss
            .get_str("allowed_doctypes_for_guest_uploads")
            .filter(|s| !s.is_empty())
        {
            let target = form_str(ctx, "doctype").unwrap_or_default();
            let docs: Vec<&str> = allowed
                .lines()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .collect();
            if !docs.is_empty() && !docs.contains(&target.as_str()) {
                let shown = form(ctx, "doctype").map_or_else(
                    || "None".to_owned(),
                    |v| match v {
                        Json::String(s) => s,
                        other => other.to_string(),
                    },
                );
                return Err(ctx.throw(
                    ExcType::PermissionError,
                    format!("Guests are not allowed to upload files for {shown} Doctype"),
                ));
            }
        }
    } else {
        ignore_permissions = false;
        let user = ctx.user.clone();
        desk_user = has_desk_access(ctx, &user).await?;
    }
    let mut is_private = ctx
        .form_dict
        .get("is_private")
        .cloned()
        .unwrap_or(Json::Null);
    let doctype = form_str(ctx, "doctype");
    let docname = form_str(ctx, "docname");
    let fieldname = ctx
        .form_dict
        .get("fieldname")
        .cloned()
        .unwrap_or(Json::Null);
    let mut file_url = ctx.form_dict.get("file_url").cloned().unwrap_or(Json::Null);
    let folder = form(ctx, "folder").unwrap_or_else(|| Json::String("Home".into()));
    let method = form_str(ctx, "method");
    let mut filename = ctx
        .form_dict
        .get("file_name")
        .cloned()
        .unwrap_or(Json::Null);
    let mut content: Option<Vec<u8>> = None;

    if let Some(library) = form_str(ctx, "library_file_name") {
        karat_perm::has_permission_or_throw(
            ctx,
            karat_perm::HasPerm::new("File", "read").name(&library),
        )
        .await?;
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `is_private`, `file_url`, `file_name` from `tabFile` where `name` = ? limit 1",
            &[Value::Str(library)],
        )
        .await?;
        let Some(row) = rows.into_iter().next() else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'NoneType' object has no attribute 'is_private'",
            ));
        };
        let j = |k: &str| row.get(k).map(Value::to_json).unwrap_or(Json::Null);
        is_private = j("is_private");
        file_url = j("file_url");
        filename = j("file_name");
    }
    if !ignore_permissions {
        ops::check_write_permission(ctx, doctype.as_deref(), docname.as_deref()).await?;
    }
    let file = ctx
        .ext
        .get::<RequestFiles>()
        .and_then(|f| f.get("file").cloned());
    if let Some(file) = file {
        filename = Json::String(file.filename.clone());
        let (offset, current, total) = if ctx
            .form_dict
            .get("chunk_index")
            .is_some_and(|v| !v.is_null())
        {
            let current = py_int(ctx.form_dict.get("chunk_index").unwrap_or(&Json::Null))?;
            let total = py_int(
                ctx.form_dict
                    .get("total_chunk_count")
                    .unwrap_or(&Json::Null),
            )?;
            let offset = py_int(
                ctx.form_dict
                    .get("chunk_byte_offset")
                    .unwrap_or(&Json::Null),
            )?;
            (offset, current, total)
        } else {
            (0, 0, 1)
        };
        let sf = SiteFiles::of(ctx)?;
        let temp = sf.files_path(
            &[&format!(
                ".temp-{}",
                store::get_safe_file_name(&file.filename)
            )],
            karat_core::pystr::truthy(&is_private),
        );
        let real = sf.real(&temp);
        let total_size = form(ctx, "total_file_size").unwrap_or(Json::from(0));
        let content_type = mime::guess_mimetype(&file.filename);
        let is_image = matches!(&content_type, Ok(Some(t)) if t.starts_with("image/"));
        let max = ops::get_max_file_size(ctx).await?;
        let Ok(offset) = u64::try_from(offset) else {
            // `f.seek(offset)`.
            return Err(FrappeError::new(
                ExcType::OSError,
                "[Errno 22] Invalid argument",
            ));
        };
        let max = upload_limit(max, is_image, current > 0, offset);
        let (path, chunk) = (real.clone(), file.bytes.clone());
        let size = karat_http::tasks::blocking(move || {
            write_chunk(&path, current > 0, offset, &chunk, max)
        })
        .await?
        .map_err(|e| store::io_error(&temp, &e))?;
        let Some(size) = size else {
            return Err(ops::max_file_size_error(ctx, max).await);
        };
        let total_size = py_int(&total_size)?;
        if size < total_size || current != total - 1 {
            return Ok(None);
        }
        let path = real.clone();
        let bytes = karat_http::tasks::blocking(move || take_upload(&path, max))
            .await?
            .map_err(|e| store::io_error(&temp, &e))?;
        let Some(mut bytes) = bytes else {
            return Err(ops::max_file_size_error(ctx, max).await);
        };
        let content_type = content_type?;
        if let Some(t) = content_type
            .as_deref()
            .filter(|t| t.starts_with("image/") && form(ctx, "optimize").is_some())
        {
            let dim = |k: &str, d: f64| -> FrappeResult<f64> {
                match form(ctx, k) {
                    #[allow(clippy::cast_precision_loss)]
                    Some(v) => Ok(py_int(&v)? as f64),
                    None => Ok(d),
                }
            };
            let (mw, mh) = (dim("max_width", 1024.0)?, dim("max_height", 768.0)?);
            let input = Arc::new(bytes);
            let optimized = karat_doc::file::image::optimize(Arc::clone(&input), t, mw, mh).await?;
            bytes = match optimized {
                Ok(Some(b)) => b,
                Ok(None) => Arc::unwrap_or_clone(input),
                Err(e) => {
                    ctx.msgprint(karat_core::MsgPrint::new(format!(
                        "Failed to optimize image: {e}"
                    )))?;
                    Arc::unwrap_or_clone(input)
                }
            };
        }
        content = Some(bytes);
    }
    if content.is_some() && (ctx.is_guest() || !desk_user) {
        let name = match &filename {
            Json::String(s) => s.clone(),
            _ => String::new(),
        };
        let typ = mime::guess_mimetype(&name)?;
        if !typ
            .as_deref()
            .is_some_and(|t| ALLOWED_MIMETYPES.contains(&t))
        {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "You can only upload JPG, PNG, GIF, PDF, TXT, CSV or Microsoft documents.",
            ));
        }
    }
    if let Some(m) = method {
        // STUB S-HTTP-02: `upload_file(method=...)` calls another whitelisted method that reads
        // `frappe.local.uploaded_file` (an upload method of an app/feature that is not ported yet).
        return Err(ctx.not_implemented(format!("upload_file method {m}")));
    }
    let mut values: IndexMap<String, Value> = IndexMap::new();
    let pj = |v: Option<String>| v.map_or(Value::Null, Value::Str);
    values.insert("attached_to_doctype".into(), pj(doctype));
    values.insert("attached_to_name".into(), pj(docname));
    values.insert(
        "attached_to_field".into(),
        karat_doc::pyval::from_json(&fieldname),
    );
    values.insert("folder".into(), karat_doc::pyval::from_json(&folder));
    values.insert("file_name".into(), karat_doc::pyval::from_json(&filename));
    values.insert("file_url".into(), karat_doc::pyval::from_json(&file_url));
    values.insert(
        "is_private".into(),
        Value::Int(karat_core::pystr::cint(&is_private)),
    );
    let mut st = DocState::from_values(ctx, "File", values).await?;
    st.flags.file.content = content.map(FileContent::Bytes);
    st.flags.ignore_permissions = ignore_permissions;
    karat_doc::lifecycle::save(ctx, &mut st).await?;
    let out = karat_doc::as_dict(&st.doc, &st.metas, karat_doc::AsDict { no_nulls: true })?;
    Ok(Some(Json::Object(out)))
}

/// Size limit of one upload. A first chunk at `offset` > 0 fills the start of the file with zeros, so it does not get
/// the allowance for image files.
fn upload_limit(max: i64, is_image: bool, append: bool, offset: u64) -> i64 {
    if is_image && (append || offset == 0) {
        max.max(UPLOAD_IMAGE_BYTES)
    } else {
        max
    }
}

/// `open(temp, "ab" if current_chunk > 0 else "wb")`, `seek(offset)`, `write`, then `f.tell()`. The final size is
/// computed before writing: `None` = above `max`, and the temporary file is discarded.
fn write_chunk(
    path: &std::path::Path,
    append: bool,
    offset: u64,
    bytes: &[u8],
    max: i64,
) -> std::io::Result<Option<i64>> {
    use std::io::{Seek, SeekFrom, Write};
    let start = if append {
        std::fs::metadata(path).map_or(0, |m| m.len())
    } else {
        offset
    };
    let end = i64::try_from(start.saturating_add(bytes.len() as u64)).unwrap_or(i64::MAX);
    if end > max {
        discard(path)?;
        return Ok(None);
    }
    let mut f = if append {
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?
    } else {
        std::fs::File::create(path)?
    };
    if !append {
        f.seek(SeekFrom::Start(offset))?;
    }
    f.write_all(bytes)?;
    Ok(Some(
        i64::try_from(f.stream_position()?).unwrap_or(i64::MAX),
    ))
}

/// Read, then delete the temporary file. `None` = larger than `max` (concurrent chunks for the same name).
fn take_upload(path: &std::path::Path, max: i64) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let max = u64::try_from(max).unwrap_or(0);
    let mut out = Vec::new();
    std::fs::File::open(path)?
        .take(max.saturating_add(1))
        .read_to_end(&mut out)?;
    std::fs::remove_file(path)?;
    Ok((out.len() as u64 <= max).then_some(out))
}

/// Delete the temporary file if it exists.
fn discard(path: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn upload_file_v1(ctx: &mut Ctx, _args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(upload_file(ctx))
}

fn upload_file_v2(ctx: &mut Ctx, _args: ApiArgs) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(upload_file(ctx))
}

/// `frappe/core/api/file.py:get_max_file_size` (allow_guest).
fn get_max_file_size(ctx: &mut Ctx, _args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move { Ok(Some(Json::from(ops::get_max_file_size(ctx).await?))) })
}

/// `frappe/integrations/doctype/google_settings/google_settings.py:get_file_picker_settings` (28-40): preflight of
/// Desk's FileUploader for every logged-in user. `frappe.get_cached_doc("Google Settings")`: without `enable` and
/// `google_drive_picker_enabled` -> `{}`.
fn get_file_picker_settings(ctx: &mut Ctx, _args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let gs = karat_db::singles::get(&ctx.site, &mut ctx.db, "Google Settings").await?;
        let mut out = serde_json::Map::new();
        if gs.truthy("enable") && gs.truthy("google_drive_picker_enabled") {
            let s = |k: &str| {
                gs.get_str(k)
                    .map_or(Json::Null, |v| Json::String(v.to_owned()))
            };
            out.insert("enabled".into(), Json::Bool(true));
            out.insert("appId".into(), s("app_id"));
            out.insert("clientId".into(), s("client_id"));
        }
        Ok(Some(Json::Object(out)))
    })
}

/// `frappe/desk/form/utils.py:remove_attach`: `frappe.delete_doc("File", form_dict.fid)` (`delete` permission on File,
/// default `ignore_missing`; an empty `fid` deletes nothing).
fn remove_attach(ctx: &mut Ctx, _args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let fid = ctx.form_dict.get("fid").cloned().unwrap_or(Json::Null);
        let name = match &fid {
            Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
            other => karat_doc::pyval::from_json(other),
        };
        karat_doc::delete::delete_doc(
            ctx,
            "File",
            &name,
            &karat_doc::delete::DeleteOpts::default(),
        )
        .await?;
        Ok(None)
    })
}

const OPT_STR: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
const OPT_STR_INT: ParamType = ParamType::Union(&[Atom::Str, Atom::Int, Atom::None]);
const INT_BOOL: ParamType = ParamType::Union(&[Atom::Int, Atom::Bool]);
const OPT_INT_BOOL: ParamType = ParamType::Union(&[Atom::Int, Atom::Bool, Atom::None]);

/// `frappe/client.py:attach_file` (379-420): `get_lazy_doc(doctype, docname, check_permission=True)`, a new File
/// (`content` = `filedata` text, `decode` = `decode_base64`) is `save()`d with the user's permissions, then if there is
/// a `docfield` the document field is set to `file_url` and the document is `save()`d. Response: File
/// `as_dict(no_nulls=True)`.
fn attach_file(ctx: &mut Ctx, args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let get = |k: &str| args.get(k).cloned().unwrap_or(Json::Null);
        let doctype = get("doctype");
        let docname = get("docname");
        let docfield = get("docfield");
        let dt = doctype.as_str().unwrap_or_default().to_owned();
        let dn = match &docname {
            Json::String(s) => s.clone(),
            Json::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let Some(loaded) = karat_doc::load::get_doc(ctx, &dt, &dn, false).await? else {
            return Err(karat_doc::load::not_found(ctx, &dt, &dn));
        };
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        let mut values = IndexMap::new();
        values.insert(
            "file_name".into(),
            karat_doc::pyval::from_json(&get("filename")),
        );
        values.insert(
            "attached_to_doctype".into(),
            karat_doc::pyval::from_json(&doctype),
        );
        values.insert(
            "attached_to_name".into(),
            karat_doc::pyval::from_json(&docname),
        );
        values.insert(
            "attached_to_field".into(),
            karat_doc::pyval::from_json(&docfield),
        );
        values.insert("folder".into(), karat_doc::pyval::from_json(&get("folder")));
        values.insert(
            "is_private".into(),
            karat_doc::pyval::from_json(&get("is_private")),
        );
        let mut st = DocState::from_values(ctx, "File", values).await?;
        st.flags.file.content = match get("filedata") {
            Json::String(s) => Some(FileContent::Text(s)),
            _ => None,
        };
        st.flags.file.decode = karat_core::pystr::cint(&get("decode_base64")) != 0;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        if let Some(field) = docfield.as_str().filter(|f| !f.is_empty())
            && !dt.is_empty()
        {
            let file_url = st.doc.get("file_url").cloned().unwrap_or(Value::Null);
            let mut doc = DocState::from_loaded(loaded.doc, loaded.metas);
            doc.doc.set(field, file_url);
            karat_doc::lifecycle::save(ctx, &mut doc).await?;
        }
        let out = karat_doc::as_dict(&st.doc, &st.metas, karat_doc::AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(out)))
    })
}

fn file_dict(st: &DocState) -> FrappeResult<Json> {
    let out = karat_doc::as_dict(&st.doc, &st.metas, karat_doc::AsDict { no_nulls: true })?;
    Ok(Json::Object(out))
}

/// `frappe.get_doc("File", name)`.
async fn get_file(ctx: &mut Ctx, name: &str) -> FrappeResult<DocState> {
    let Some(loaded) = karat_doc::load::get_doc(ctx, "File", name, false).await? else {
        return Err(karat_doc::load::not_found(ctx, "File", name));
    };
    Ok(DocState::from_loaded(loaded.doc, loaded.metas))
}

/// `frappe/core/api/file.py:create_new_folder` (109-117): a new `is_folder` File through
/// `insert(ignore_if_duplicate=True)`; a folder that already exists does not fail and the response is the new document.
fn create_new_folder(ctx: &mut Ctx, args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let get = |k: &str| args.get(k).map_or(Value::Null, karat_doc::pyval::from_json);
        let mut values: IndexMap<String, Value> = IndexMap::new();
        values.insert("file_name".into(), get("file_name"));
        values.insert("is_folder".into(), Value::Int(1));
        values.insert("folder".into(), get("folder"));
        let mut st = DocState::from_values(ctx, "File", values).await?;
        karat_doc::lifecycle::insert_with(ctx, &mut st, true).await?;
        Ok(Some(file_dict(&st)?))
    })
}

/// `type(x).__name__` for the `AttributeError` message.
fn py_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `frappe/core/api/file.py:move_file` (120-131): a string `file_list` goes through `json.loads`, `setup_folder_path`
/// for each `file_obj.get("name")` (`write` permission through `save()`), then `save()` of the old and new folders. No
/// `message`.
fn move_file(ctx: &mut Ctx, args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let new_parent = args.str("new_parent").unwrap_or_default().to_owned();
        let old_parent = args.str("old_parent").unwrap_or_default().to_owned();
        let file_list = match args.get("file_list").cloned().unwrap_or(Json::Null) {
            Json::String(s) => karat_meta::user_settings::json_loads_stdlib(&s)?,
            other => other,
        };
        // `for file_obj in file_list`: a dict is iterated per key, a string per character.
        let items: Vec<Json> = match file_list {
            Json::Array(a) => a,
            Json::Object(m) => m.into_iter().map(|(k, _)| Json::String(k)).collect(),
            Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not iterable", py_type_name(&other)),
                ));
            }
        };
        for item in items {
            let Json::Object(obj) = &item else {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'get'", py_type_name(&item)),
                ));
            };
            let name = obj
                .get("name")
                .map_or(Value::Null, karat_doc::pyval::from_json);
            ops::setup_folder_path(ctx, &name, &new_parent).await?;
        }
        for parent in [&old_parent, &new_parent] {
            let mut st = get_file(ctx, parent).await?;
            karat_doc::lifecycle::save(ctx, &mut st).await?;
        }
        Ok(None)
    })
}

/// `frappe/core/api/file.py:unzip_file` (9-13, `methods=["POST"]`): `frappe.get_doc("File", name).unzip()`.
fn unzip_file(ctx: &mut Ctx, args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default().to_owned();
        let mut st = get_file(ctx, &name).await?;
        let files = karat_doc::file::zip::unzip(ctx, &mut st).await?;
        let out = files
            .iter()
            .map(file_dict)
            .collect::<FrappeResult<Vec<_>>>()?;
        Ok(Some(Json::Array(out)))
    })
}

/// `frappe/core/api/file.py:zip_files` (134-139): `frappe.response["filename"]` is set before `File.zip_files`, so its
/// error (e.g. a File that does not exist) still carries the key `filename`; success -> a `download` response
/// `files.zip`.
fn zip_files(ctx: &mut Ctx, args: Args) -> karat_core::BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let files = karat_core::json::parse_json(args.get("files").unwrap_or(&Json::Null))?;
        ctx.response
            .insert("filename".into(), Json::String("files.zip".into()));
        let items: Vec<Json> = match files {
            Json::Array(a) => a,
            Json::Object(m) => m.into_iter().map(|(k, _)| Json::String(k)).collect(),
            Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not iterable", py_type_name(&other)),
                ));
            }
        };
        let content = karat_doc::file::zip::zip_files(ctx, &items).await?;
        let mimetype = mime::guess_type("files.zip")?
            .0
            .unwrap_or_else(|| "application/unknown".to_owned());
        karat_http::response::set_response_type(
            ctx,
            karat_http::response::ResponseType::Download(karat_http::response::Download {
                filename: "files.zip".into(),
                content: content.into(),
                mimetype,
                display_content_as: None,
            }),
        );
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.handler.upload_file", upload_file_v1)
            .allow_guest()
            .methods(&["POST"]),
    );
    reg.alias("upload_file", "frappe.handler.upload_file");
    reg.method(
        MethodSpec::new("frappe.core.api.file.get_max_file_size", get_max_file_size).allow_guest(),
    );
    reg.api_endpoint(Endpoint::V2UploadFile, upload_file_v2);
    reg.method(MethodSpec::new(
        "frappe.integrations.doctype.google_settings.google_settings.get_file_picker_settings",
        get_file_picker_settings,
    ));
    reg.method(
        MethodSpec::new("frappe.desk.form.utils.remove_attach", remove_attach)
            .methods(&["DELETE", "POST"]),
    );
    reg.method(
        MethodSpec::new("frappe.core.api.file.create_new_folder", create_new_folder).params(&[
            Param::required("file_name", ParamType::Str),
            Param::required("folder", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.core.api.file.move_file", move_file).params(&[
            // `list[File | dict] | str`: a JSON value is never a `File`, so it is not validated here.
            Param::required("file_list", ParamType::Any),
            Param::required("new_parent", ParamType::Str),
            Param::required("old_parent", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.core.api.file.unzip_file", unzip_file)
            .methods(&["POST"])
            .params(&[Param::required("name", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new("frappe.core.api.file.zip_files", zip_files)
            .params(&[Param::required("files", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new("frappe.client.attach_file", attach_file)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::optional("filename", OPT_STR),
                Param::optional("filedata", OPT_STR),
                Param::optional("doctype", OPT_STR),
                Param::optional("docname", OPT_STR_INT),
                Param::optional("folder", OPT_STR),
                Param::optional("decode_base64", INT_BOOL),
                Param::optional("is_private", OPT_INT_BOOL),
                Param::optional("docfield", OPT_STR),
            ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_upload_limits() {
        assert_eq!(upload_limit(10, true, false, 0), UPLOAD_IMAGE_BYTES);
        assert_eq!(upload_limit(10, true, true, 5), UPLOAD_IMAGE_BYTES);
        assert_eq!(upload_limit(10, true, false, 5), 10);
        assert_eq!(upload_limit(10, false, false, 0), 10);
        assert_eq!(upload_limit(i64::MAX, true, false, 0), i64::MAX);
    }

    /// The final size of the temporary file is checked before writing, for a write at `offset` and for a continuation
    /// chunk.
    #[test]
    fn chunk_over_limit_is_not_written() {
        let dir = std::env::temp_dir().join(format!("karat-k2-chunk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".temp-a.txt");
        // Exactly at the limit.
        assert_eq!(write_chunk(&path, false, 6, b"abcd", 10).unwrap(), Some(10));
        assert_eq!(
            take_upload(&path, 10).unwrap().unwrap(),
            b"\0\0\0\0\0\0abcd"
        );
        assert!(!path.exists());
        // One byte above it, also for an offset whose sum overflows.
        for offset in [7, u64::MAX] {
            assert_eq!(
                write_chunk(&path, false, offset, b"abcd", 10).unwrap(),
                None
            );
            assert!(!path.exists());
        }
        // Continuation: `offset` is not used, the file length counts; rejected means that the file is discarded.
        assert_eq!(
            write_chunk(&path, false, 0, b"abcdef", 10).unwrap(),
            Some(6)
        );
        assert_eq!(write_chunk(&path, true, 0, b"ghij", 10).unwrap(), Some(10));
        assert_eq!(write_chunk(&path, true, 0, b"k", 10).unwrap(), None);
        assert!(!path.exists());
        // A file that is already larger than the limit is not read whole.
        std::fs::write(&path, b"0123456789x").unwrap();
        assert_eq!(take_upload(&path, 10).unwrap(), None);
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }
}
