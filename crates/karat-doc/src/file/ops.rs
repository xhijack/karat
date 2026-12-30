//! Bodies of the `File` methods (`core/doctype/file/file.py`); line numbers are in the documentation of each
//! function.

use super::content::{self, FileContent};
use super::store::{self, SiteFiles};
use super::{mime, perm};
use crate::DocState;
use crate::pyval;
use karat_core::after_commit::{AfterCommit, AfterRollback, FsUndo, Job};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use std::sync::Arc;

/// `URL_PREFIXES` (44).
pub const URL_PREFIXES: [&str; 3] = ["http://", "https://", "/api/method/"];
/// `frappe.db.VARCHAR_LEN`.
const VARCHAR_LEN: usize = 140;

fn sget(st: &DocState, f: &str) -> String {
    st.doc.get(f).map(pyval::cstr).unwrap_or_default()
}

fn tget(st: &DocState, f: &str) -> bool {
    st.doc.get(f).is_some_and(pyval::truthy)
}

fn set(st: &mut DocState, f: &str, v: Value) {
    st.doc.set(f, v);
}

fn starts_with_any(s: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| s.starts_with(p))
}

fn throw(ctx: &mut Ctx, exc: ExcType, msg: impl Into<String>) -> FrappeError {
    ctx.throw(exc, msg)
}

fn throw_titled(ctx: &mut Ctx, msg: impl Into<String>, title: &str) -> FrappeError {
    ctx.throw_with(
        MsgPrint::new(msg)
            .title(title)
            .raise(ExcType::ValidationError)
            .indicator("red"),
    )
}

fn invalid_url(ctx: &mut Ctx) -> FrappeError {
    throw_titled(
        ctx,
        "The File URL you've entered is incorrect",
        "Invalid File URL",
    )
}

/// `File.__init__` (80-87): `content`/`decode` from the document keys when the caller has not set them yet
/// (upload).
pub fn init_state(st: &mut DocState) {
    if st.flags.file.init {
        return;
    }
    st.flags.file.init = true;
    if st.flags.file.content.is_none()
        && let Some(v) = st.doc.get("content").filter(|v| pyval::truthy(v))
    {
        st.flags.file.content = Some(FileContent::Text(pyval::cstr(v)));
    }
    if !st.flags.file.decode {
        st.flags.file.decode = tget(st, "decode");
    }
}

/// `is_remote_file` (89-92).
pub fn is_remote_file(st: &DocState) -> bool {
    let url = sget(st, "file_url");
    if !url.is_empty() {
        return starts_with_any(&url, &URL_PREFIXES);
    }
    let flags = &st.flags.file;
    flags.source.is_none() && flags.content.as_ref().is_none_or(FileContent::is_empty)
}

/// `autoname` (94-103): folder -> `folder/file_name` (or `file_name` for Home), otherwise
/// `frappe.generate_hash(length=10)`. Called by `naming::set_new_name_with_autoname` at the upstream position
/// (after Document Naming Rule, only when the name is still empty; K-M5-45 b); `validate_name` is done by the
/// general naming afterwards.
pub fn autoname(st: &mut DocState) -> FrappeResult<()> {
    let name = if tget(st, "is_folder") {
        if tget(st, "folder") {
            store::py_join(&[&sget(st, "folder"), &sget(st, "file_name")])
        } else {
            sget(st, "file_name")
        }
    } else {
        karat_core::random::generate_hash(10).map_err(FrappeError::internal)?
    };
    set(st, "name", Value::Str(name));
    Ok(())
}

/// `urllib.parse.unquote` (UTF-8, `errors="replace"`).
pub fn unquote(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(c: u8) -> Option<u8> {
    char::from(c)
        .to_digit(16)
        .and_then(|d| u8::try_from(d).ok())
}

/// `before_insert` (105-146).
pub async fn before_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "attached_to_doctype") && !tget(st, "attached_to_name") {
        set(st, "attached_to_doctype", Value::Null);
        set(st, "attached_to_field", Value::Null);
    }
    let url = if tget(st, "file_url") {
        unquote(&sget(st, "file_url"))
    } else {
        String::new()
    };
    set(st, "file_url", Value::Str(url));
    normalize_file_url(ctx, st)?;
    set_folder_name(ctx, st).await?;
    set_is_private(st);
    set_file_name(ctx, st)?;
    validate_attachment_limit(ctx, st).await?;
    set_file_type(st)?;
    validate_file_extension(ctx, st).await?;
    validate_private_file_access(ctx, st).await?;
    if tget(st, "is_folder") {
        if tget(st, "file_url") {
            return Err(throw(
                ctx,
                ExcType::ValidationError,
                "A folder cannot have a File URL",
            ));
        }
        return Ok(());
    }
    if st.flags.file.copy_from_existing_file {
        if !tget(st, "file_url") {
            return Err(throw(
                ctx,
                ExcType::MandatoryError,
                "File URL is required when copying an existing attachment.",
            ));
        }
        return Ok(());
    }
    if is_remote_file(st) {
        set(st, "content_hash", Value::Null);
        validate_remote_file(ctx, st);
    } else {
        let content = load_content(ctx, st).await?;
        save_file(ctx, st, Some(content), SaveFileOpts::default()).await?;
        st.flags.file.new_file = true;
    }
    if !is_remote_file(st) {
        validate_duplicate_entry(ctx, st).await?;
    }
    Ok(())
}

/// `get_site_url_prefix` (280-283).
fn site_url_prefix(ctx: &Ctx, file_url: &str) -> String {
    let site_url = karat_core::urls::get_url(ctx, None);
    if file_url.starts_with(&format!("{site_url}/")) {
        site_url
    } else {
        String::new()
    }
}

/// `normalize_file_url` (252-278).
fn normalize_file_url(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let file_url = sget(st, "file_url");
    if file_url.is_empty() {
        return Ok(());
    }
    let site_url = site_url_prefix(ctx, &file_url);
    let url = &file_url[site_url.len()..];
    if site_url.is_empty() && is_remote_file(st) {
        return Ok(());
    }
    if url.split('/').any(|p| p == "..") {
        return Err(invalid_url(ctx));
    }
    for prefix in ["/private/files/", "/files/"] {
        let Some(rest) = url.strip_prefix(prefix) else {
            continue;
        };
        let norm = store::normpath(&format!("/{}", rest.trim_start_matches('/')));
        let name = norm.trim_start_matches('/');
        if name.is_empty() || name == "." {
            return Err(invalid_url(ctx));
        }
        let new = format!("{site_url}{prefix}{name}");
        set(st, "file_url", Value::Str(new));
        return Ok(());
    }
    Ok(())
}

/// `frappe.db.get_value("File", {"is_attachments_folder": 1})`.
async fn attachments_folder(ctx: &mut Ctx) -> FrappeResult<Value> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabFile` where `is_attachments_folder` = 1 order by `creation` desc limit 1",
        &[],
    )
    .await?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| r.get("name").cloned())
        .unwrap_or(Value::Null))
}

/// `set_folder_name` (517-526).
async fn set_folder_name(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "folder") {
        return Ok(());
    }
    if tget(st, "attached_to_doctype") {
        let folder = attachments_folder(ctx).await?;
        set(st, "folder", folder);
    } else if !tget(st, "is_home_folder") {
        set(st, "folder", Value::from("Home"));
    }
    Ok(())
}

/// `set_is_private` (1042-1047).
fn set_is_private(st: &mut DocState) {
    if tget(st, "is_private") {
        return;
    }
    if tget(st, "file_url") {
        let private = sget(st, "file_url").starts_with("/private");
        set(st, "is_private", Value::Int(i64::from(private)));
    }
}

/// `set_file_name` (601-611).
fn set_file_name(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let has_name = tget(st, "file_name");
    if !has_name && !tget(st, "file_url") {
        return Err(throw(
            ctx,
            ExcType::MandatoryError,
            "Fields `file_name` or `file_url` must be set for File",
        ));
    }
    if !has_name {
        let url = sget(st, "file_url");
        let last = url.rsplit('/').next().unwrap_or("");
        let base = last.split('?').next().unwrap_or("");
        let (stem, ext) = mime::splitext(base);
        let keep = VARCHAR_LEN.saturating_sub(ext.chars().count());
        let name: String = stem
            .chars()
            .take(keep)
            .chain(ext.chars().take(VARCHAR_LEN))
            .collect();
        set(st, "file_name", Value::Str(name));
    } else {
        let name = sget(st, "file_name").replace('/', "");
        set(st, "file_name", Value::Str(name));
    }
    Ok(())
}

/// `validate_attachment_limit` (483-509).
async fn validate_attachment_limit(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !(tget(st, "attached_to_doctype") && tget(st, "attached_to_name")) {
        return Ok(());
    }
    let (dt, dn) = (
        sget(st, "attached_to_doctype"),
        sget(st, "attached_to_name"),
    );
    let meta = karat_meta::get_meta(ctx, &dt).await?;
    let limit = karat_core::meta::value_cint(meta.get("max_attachments"));
    if limit <= 0 {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabFile` where `attached_to_doctype` = ? and `attached_to_name` = ? limit ?",
        &[
            Value::Str(dt.clone()),
            Value::Str(dn.clone()),
            Value::Int(limit + 1),
        ],
    )
    .await?;
    if i64::try_from(rows.len()).unwrap_or(i64::MAX) >= limit {
        return Err(ctx.throw_with(
            MsgPrint::new(format!(
                "Maximum Attachment Limit of <strong>{limit}</strong> has been reached for {dt} {dn}."
            ))
            .title("Attachment Limit Reached")
            .raise(ExcType::AttachmentLimitReached)
            .indicator("red"),
        ));
    }
    Ok(())
}

/// `set_file_type` (528-537).
fn set_file_type(st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "is_folder") {
        return Ok(());
    }
    let Some(typ) = mime::guess_mimetype(&sget(st, "file_name"))? else {
        return Ok(());
    };
    let ext = mime::guess_extension(&typ)?;
    let v = match ext {
        Some(e) => Value::Str(e.trim_start_matches('.').to_uppercase()),
        None => Value::Null,
    };
    set(st, "file_type", v);
    Ok(())
}

/// `frappe.get_system_settings(key)` as text.
async fn system_setting(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<String>> {
    let s = karat_db::singles::get(&ctx.site, &mut ctx.db, "System Settings").await?;
    Ok(s.get_str(key).map(str::to_owned))
}

async fn system_setting_int(ctx: &mut Ctx, key: &str) -> FrappeResult<i64> {
    let s = karat_db::singles::get(&ctx.site, &mut ctx.db, "System Settings").await?;
    Ok(s.get_int(key))
}

/// `validate_file_extension` (549-563): only for a request (always present in Karat).
async fn validate_file_extension(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "is_folder") {
        return Ok(());
    }
    let Some(allowed) = system_setting(ctx, "allowed_file_extensions")
        .await?
        .filter(|s| !s.is_empty())
    else {
        return Ok(());
    };
    let name = sget(st, "file_name");
    let ext = mime::splitext(&name)
        .1
        .trim_start_matches('.')
        .to_uppercase();
    if !py_splitlines(&allowed).any(|l| l == ext) {
        return Err(throw(
            ctx,
            ExcType::FileTypeNotAllowed,
            format!("File type of {ext} is not allowed"),
        ));
    }
    Ok(())
}

/// `str.splitlines()`: `\r\n` is one separator, no empty element after the last separator.
fn py_splitlines(s: &str) -> impl Iterator<Item = &str> {
    let is_break = |c: char| {
        matches!(
            c,
            '\n' | '\r'
                | '\x0b'
                | '\x0c'
                | '\x1c'
                | '\x1d'
                | '\x1e'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        )
    };
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if is_break(c) {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r'
                && let Some(&(j, '\n')) = chars.peek()
            {
                chars.next();
                end = j + 1;
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out.into_iter()
}

/// `validate_private_file_access` (285-313).
pub async fn validate_private_file_access(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let file_url = sget(st, "file_url");
    if file_url.is_empty() {
        return Ok(());
    }
    let prefix = site_url_prefix(ctx, &file_url);
    let mut q = "select `name`, `owner` from `tabFile` where `file_url` = ? and `is_private` = 1"
        .to_owned();
    let mut params = vec![Value::Str(file_url[prefix.len()..].to_owned())];
    if !st.is_new() {
        q.push_str(" and `name` != ?");
        params.push(st.doc.get("name").cloned().unwrap_or(Value::Null));
    }
    let rows = karat_db::sql(&mut ctx.db, &q, &params).await?;
    if rows.is_empty() || ctx.user == "Administrator" {
        return Ok(());
    }
    for row in rows {
        let owner = row.get("owner").map(pyval::cstr).unwrap_or_default();
        if ctx.user == owner {
            return Ok(());
        }
        let name = row.get("name").map(pyval::cstr).unwrap_or_default();
        if let Some(loaded) = crate::load::get_doc(ctx, "File", &name, false).await?
            && perm::has_permission(ctx, &loaded.doc, "read", None).await?
        {
            return Ok(());
        }
    }
    Err(throw(
        ctx,
        ExcType::PermissionError,
        "You do not have permission to access this file",
    ))
}

/// `validate_remote_file` (511-515).
fn validate_remote_file(ctx: &Ctx, st: &mut DocState) {
    let site_url = karat_core::urls::get_url(ctx, None);
    let url = sget(st, "file_url");
    if !url.is_empty() && url.contains("/files/") && url.starts_with(&site_url) {
        let rest = url.split_once(site_url.as_str()).map(|x| x.1).unwrap_or("");
        set(st, "file_url", Value::Str(rest.to_owned()));
    }
}

/// `get_full_path` (842-875), Python-style paths.
pub fn get_full_path(ctx: &mut Ctx, sf: &SiteFiles, st: &DocState) -> FrappeResult<String> {
    full_path_of(ctx, sf, &st.doc)
}

/// [`get_full_path`] for any File document.
pub fn full_path_of(ctx: &mut Ctx, sf: &SiteFiles, doc: &Document) -> FrappeResult<String> {
    let get = |f: &str| doc.get(f).filter(|v| pyval::truthy(v)).map(pyval::cstr);
    let file_url = get("file_url");
    let is_private = get("is_private").is_some();
    let mut file_path = file_url
        .clone()
        .or_else(|| get("file_name"))
        .unwrap_or_default();
    let site_url = karat_core::urls::get_url(ctx, None);
    if file_path.contains("/files/") && file_path.starts_with(&site_url) {
        file_path = file_path
            .split_once(site_url.as_str())
            .map(|x| x.1.to_owned())
            .unwrap_or_default();
    }
    if !file_path.contains('/') {
        file_path = if is_private {
            format!("/private/files/{file_path}")
        } else {
            format!("/files/{file_path}")
        };
    }
    if let Some(rest) = file_path.strip_prefix("/private/files/") {
        let parts: Vec<&str> = rest.split('/').collect();
        file_path = sf.files_path(&parts, true);
    } else if let Some(rest) = file_path.strip_prefix("/files/") {
        let parts: Vec<&str> = rest.split('/').collect();
        file_path = sf.files_path(&parts, false);
    } else if starts_with_any(&file_path, &URL_PREFIXES) {
    } else if file_url.is_none() {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            format!("There is some problem with the file url: {file_path}"),
        ));
    }
    if !sf.is_safe_path(&file_path) {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            format!("Cannot access file path {file_path}"),
        ));
    }
    match doc.get("file_name") {
        Some(Value::Str(n)) if n.contains('/') => {
            return Err(throw(
                ctx,
                ExcType::ValidationError,
                "File name cannot have /",
            ));
        }
        Some(Value::Str(_)) => {}
        _ => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "argument of type 'NoneType' is not iterable",
            ));
        }
    }
    Ok(file_path)
}

/// `validate_file_path` (369-382).
fn validate_file_path(ctx: &mut Ctx, sf: &SiteFiles, st: &DocState) -> FrappeResult<()> {
    if is_remote_file(st) {
        return Ok(());
    }
    let url = sget(st, "file_url");
    if !url.is_empty() && url.split('/').any(|p| p == "..") {
        return Err(invalid_url(ctx));
    }
    let base = sf.realpath(&sf.files_path(&[], tget(st, "is_private")));
    let full = get_full_path(ctx, sf, st)?;
    let file = sf.realpath(&full);
    if !store::commonpath_is(&base.to_string_lossy(), &file.to_string_lossy()) {
        return Err(invalid_url(ctx));
    }
    Ok(())
}

/// `validate_file_url` (384-393).
fn validate_file_url(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let url = sget(st, "file_url");
    if is_remote_file(st) || url.is_empty() {
        return Ok(());
    }
    if !(url.starts_with("/files/") || url.starts_with("/private/files/")) {
        return Err(ctx.throw_with(
            MsgPrint::new("URL must start with http:// or https://")
                .title("Invalid URL")
                .raise(ExcType::ValidationError)
                .indicator("red"),
        ));
    }
    Ok(())
}

/// `get_content` (804-840), contents owned by the caller.
pub async fn get_content(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<FileContent> {
    Ok(Arc::unwrap_or_clone(load_content(ctx, st).await?))
}

/// `get_content` (804-840) without copying the contents: `self.content` and `self._content` are one object, as in
/// Python.
pub(crate) async fn load_content(
    ctx: &mut Ctx,
    st: &mut DocState,
) -> FrappeResult<Arc<FileContent>> {
    if tget(st, "is_folder") {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            "Cannot get file contents of a Folder",
        ));
    }
    let sf = SiteFiles::of(ctx)?;
    validate_file_path(ctx, &sf, st)?;
    if let Some(c) = st.flags.file.content.take_if(|c| !c.is_empty()) {
        st.flags.file.source = Some(Arc::new(c));
    }
    if let Some(mut loaded) = st.flags.file.source.clone() {
        if st.flags.file.decode {
            loaded = Arc::new(FileContent::Bytes(content::decode_file_content(&loaded)?));
            st.flags.file.decode = false;
        }
        st.flags.file.loaded = Some(Arc::clone(&loaded));
        return Ok(loaded);
    }
    if tget(st, "file_url") {
        validate_file_url(ctx, st)?;
    }
    let path = get_full_path(ctx, &sf, st)?;
    let bytes = sf.read(&path).map_err(|e| store::io_error(&path, &e))?;
    let loaded = Arc::new(content::from_disk(bytes));
    st.flags.file.loaded = Some(Arc::clone(&loaded));
    Ok(loaded)
}

/// `save_file` options (895-901).
#[derive(Debug, Clone, Copy, Default)]
pub struct SaveFileOpts {
    pub decode: bool,
    pub ignore_existing_file_check: bool,
    pub overwrite: bool,
}

/// `exists_on_disk` (801-802).
fn exists_on_disk(ctx: &mut Ctx, sf: &SiteFiles, doc: &Document) -> FrappeResult<bool> {
    let p = full_path_of(ctx, sf, doc)?;
    Ok(sf.exists(&p))
}

/// `save_file` (895-975).
pub async fn save_file(
    ctx: &mut Ctx,
    st: &mut DocState,
    content: Option<Arc<FileContent>>,
    opts: SaveFileOpts,
) -> FrappeResult<()> {
    if is_remote_file(st) {
        return Ok(());
    }
    if !st.flags.file.new_file {
        st.flags.file.original_content = Some(load_content(ctx, st).await?);
    }
    if let Some(c) = content.filter(|c| !c.is_empty()) {
        st.flags.file.content = None;
        st.flags.file.source = Some(c);
        st.flags.file.decode = opts.decode;
        load_content(ctx, st).await?;
    }
    let Some(mut loaded) = st.flags.file.loaded.clone().filter(|c| !c.is_empty()) else {
        return Ok(());
    };
    let is_private = tget(st, "is_private");
    set(st, "is_private", Value::Int(i64::from(is_private)));
    let content_type = mime::guess_mimetype(&sget(st, "file_name"))?;
    if content_type.as_deref() == Some("image/jpeg")
        && system_setting_int(ctx, "strip_exif_metadata_from_uploaded_images").await? != 0
    {
        // Decoding/encoding images is CPU-heavy: in a blocking thread so that the async worker is not held up (review
        // G2 C-1).
        if let Some(stripped) = super::image::strip_exif(Arc::clone(&loaded)).await? {
            loaded = Arc::new(FileContent::Bytes(stripped));
            st.flags.file.loaded = Some(Arc::clone(&loaded));
        }
    }
    let file_size = check_max_file_size(ctx, st, &loaded).await?;
    set(st, "file_size", Value::Int(file_size));
    let c = Arc::clone(&loaded);
    let hash = karat_http::tasks::blocking(move || content::content_hash(&c)).await?;
    set(st, "content_hash", Value::Str(hash.clone()));
    let sf = SiteFiles::of(ctx)?;
    let mut file_exists = false;
    if !opts.ignore_existing_file_check && !opts.overwrite {
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `file_url`, `name` from `tabFile` where `content_hash` = ? and `is_private` = ? \
             order by `creation` desc limit 1",
            &[Value::Str(hash.clone()), Value::Int(i64::from(is_private))],
        )
        .await?;
        if let Some(dup) = rows.into_iter().next() {
            let dup_name = dup.get("name").map(pyval::cstr).unwrap_or_default();
            let dup_url = dup.get("file_url").cloned().unwrap_or(Value::Null);
            if let Some(dup_doc) = crate::load::get_doc(ctx, "File", &dup_name, false).await?
                && exists_on_disk(ctx, &sf, &dup_doc.doc)?
            {
                if exists_on_disk(ctx, &sf, &st.doc)? {
                    if !tget(st, "file_url") {
                        set(st, "file_url", dup_url);
                    }
                } else {
                    set(st, "file_url", dup_url);
                }
                file_exists = true;
            }
        }
    }
    if file_exists {
        return Ok(());
    }
    let in_place = opts.overwrite && tget(st, "file_url") && {
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `name` from `tabFile` where `file_url` = ? and `name` != ? limit 1",
            &[
                Value::Str(sget(st, "file_url")),
                st.doc.get("name").cloned().unwrap_or(Value::Null),
            ],
        )
        .await?;
        rows.is_empty()
    };
    if !in_place {
        st.flags.file.original_content = None;
        let suffix: String = {
            let n = hash.chars().count();
            hash.chars().skip(n.saturating_sub(6)).collect()
        };
        let name = sf.generate_file_name(&sget(st, "file_name"), Some(&suffix), is_private)?;
        set(st, "file_name", Value::Str(name));
    }
    if in_place {
        return write_file(ctx, &sf, st).await;
    }
    // `save_file_on_filesystem` (977-986).
    let safe = store::get_safe_file_name(&sget(st, "file_name"));
    let url = if is_private {
        format!("/private/files/{safe}")
    } else {
        format!("/files/{safe}")
    };
    set(st, "file_url", Value::Str(url));
    write_file(ctx, &sf, st).await
}

/// `write_file` (877-893) + registration of `on_rollback`.
async fn write_file(ctx: &mut Ctx, sf: &SiteFiles, st: &mut DocState) -> FrappeResult<()> {
    if is_remote_file(st) {
        return Ok(());
    }
    let path = get_full_path(ctx, sf, st)?;
    let empty = || Arc::new(FileContent::Bytes(Vec::new()));
    let loaded = st.flags.file.loaded.clone().unwrap_or_else(empty);
    check_content(ctx, st, &loaded).await?;
    let (files, target) = (sf.clone(), path.clone());
    karat_http::tasks::blocking(move || files.write(&target, loaded.as_bytes())).await??;
    // `frappe.db.after_rollback.add(self.on_rollback)`: the flags at rollback time decide the branch (328-360). The
    // old contents are kept only for a rewrite in place (`original_content` is dropped for a new name).
    let undo = match st.flags.file.original_content.as_ref() {
        Some(orig) if !st.flags.file.new_file && !orig.is_empty() => FsUndo::Restore {
            path: sf.real(&path),
            bytes: orig.to_bytes(),
        },
        _ => FsUndo::Remove(sf.real(&path)),
    };
    ctx.db.after_rollback(AfterRollback::Fs(undo));
    Ok(())
}

/// `check_content` (565-569). Scanning a PDF (including decoding object streams up to pypdf's limits, K-G3-1) is
/// CPU-heavy: in a blocking thread so that the async worker is not held up.
async fn check_content(
    ctx: &mut Ctx,
    st: &DocState,
    content: &Arc<FileContent>,
) -> FrappeResult<()> {
    if sget(st, "file_type") != "PDF" || content.is_empty() {
        return Ok(());
    }
    let c = Arc::clone(content);
    let has_js =
        karat_http::tasks::blocking(move || super::pdf::pdf_contains_js(c.as_bytes())).await?;
    if has_js? {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            "This PDF cannot be uploaded as it contains unsafe content.",
        ));
    }
    Ok(())
}

/// `core/api/file.py:get_max_file_size` (84-90).
pub async fn get_max_file_size(ctx: &mut Ctx) -> FrappeResult<i64> {
    let ss = system_setting_int(ctx, "max_file_size").await?;
    let v = ss.saturating_mul(1024 * 1024);
    if v != 0 {
        return Ok(v);
    }
    let conf = ctx
        .site
        .config
        .get("max_file_size")
        .map(karat_core::pystr::cint)
        .unwrap_or(0);
    Ok(if conf != 0 { conf } else { 25 * 1024 * 1024 })
}

/// `check_max_file_size` (988-1000).
async fn check_max_file_size(
    ctx: &mut Ctx,
    st: &DocState,
    loaded: &FileContent,
) -> FrappeResult<i64> {
    let max = get_max_file_size(ctx).await?;
    let size = i64::try_from(loaded.py_len()).unwrap_or(i64::MAX);
    if !st.flags.file.skip_file_size_check && size > max {
        return Err(max_file_size_error(ctx, max).await);
    }
    Ok(size)
}

/// The `MaxFileSizeReachedError` of `check_max_file_size` for a limit of `max` bytes.
pub async fn max_file_size_error(ctx: &mut Ctx, max: i64) -> FrappeError {
    #[allow(clippy::cast_precision_loss)]
    let mb = karat_core::pyrepr::py_float_repr(max as f64 / 1_048_576.0);
    let mut msg = format!("File size exceeded the maximum allowed size of {mb} MB");
    // `frappe.has_permission` without `throw`: its denial writes no message.
    let perm = karat_perm::HasPerm::new("System Settings", "write").quiet();
    match karat_perm::has_permission(ctx, perm).await {
        Ok(true) => msg.push_str(".<br>You can increase the limit from System Settings."),
        Ok(false) => {}
        Err(e) => return e,
    }
    throw(ctx, ExcType::MaxFileSizeReachedError, msg)
}

/// `validate_duplicate_entry` (571-599).
async fn validate_duplicate_entry(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.flags.file.ignore_duplicate_entry_error || tget(st, "is_folder") {
        return Ok(());
    }
    let sf = SiteFiles::of(ctx)?;
    if !tget(st, "content_hash") {
        generate_content_hash(ctx, &sf, st)?;
    }
    let mut q =
        "select `name`, `file_url` from `tabFile` where `content_hash` = ? and `is_private` = ?"
            .to_owned();
    let mut params = vec![
        st.doc.get("content_hash").cloned().unwrap_or(Value::Null),
        Value::Int(i64::from(tget(st, "is_private"))),
    ];
    if tget(st, "name") {
        q.push_str(" and `name` != ?");
        params.push(st.doc.get("name").cloned().unwrap_or(Value::Null));
    }
    if tget(st, "attached_to_doctype") && tget(st, "attached_to_name") {
        q.push_str(" and `attached_to_doctype` = ? and `attached_to_name` = ?");
        params.push(Value::Str(sget(st, "attached_to_doctype")));
        params.push(Value::Str(sget(st, "attached_to_name")));
    }
    q.push_str(" order by `creation` desc limit 1");
    let rows = karat_db::sql(&mut ctx.db, &q, &params).await?;
    if let Some(dup) = rows.into_iter().next() {
        let name = dup.get("name").map(pyval::cstr).unwrap_or_default();
        if let Some(d) = crate::load::get_doc(ctx, "File", &name, false).await?
            && exists_on_disk(ctx, &sf, &d.doc)?
        {
            let url = dup.get("file_url").cloned().unwrap_or(Value::Null);
            set(st, "file_url", url);
        }
    }
    Ok(())
}

/// `generate_content_hash` (613-622).
fn generate_content_hash(ctx: &mut Ctx, sf: &SiteFiles, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "content_hash") || !tget(st, "file_url") || is_remote_file(st) {
        return Ok(());
    }
    let url = sget(st, "file_url");
    let name = url.rsplit('/').next().unwrap_or("").to_owned();
    let path = sf.files_path(&[&name], tget(st, "is_private"));
    match sf.read(&path) {
        Ok(bytes) => {
            set(st, "content_hash", Value::Str(content::md5_hex(&bytes)));
            Ok(())
        }
        Err(_) => Err(throw(
            ctx,
            ExcType::ValidationError,
            format!("File {path} does not exist"),
        )),
    }
}

/// `before_validate` -> `validate_attachment_change` (175-221).
pub async fn validate_attachment_change(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let Some(before) = st.doc_before_save.clone() else {
        return Ok(());
    };
    if st.flags.ignore_permissions {
        return Ok(());
    }
    let cstr = |d: &Document, f: &str| d.get(f).map(pyval::cstr).unwrap_or_default();
    let moved = ["attached_to_doctype", "attached_to_name"]
        .iter()
        .any(|f| cstr(&st.doc, f) != cstr(&before, f));
    if moved {
        karat_perm::check_permission(ctx, &before, "write").await?;
    }
    let url_changed = !pyval::py_eq(
        st.doc.get("file_url").unwrap_or(&Value::Null),
        before.get("file_url").unwrap_or(&Value::Null),
    );
    if moved || url_changed {
        validate_protected_file(ctx, &before).await?;
    }
    Ok(())
}

/// `validate` (179-205).
pub async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "is_folder") {
        if tget(st, "file_url") {
            return Err(throw(
                ctx,
                ExcType::ValidationError,
                "A folder cannot have a File URL",
            ));
        }
        return Ok(());
    }
    if is_remote_file(st) {
        set(st, "content_hash", Value::Null);
    }
    validate_attachment_references(ctx, st).await?;
    enforce_public_file_restrictions(ctx, st).await?;
    let changed = |st: &DocState, f: &str| {
        st.doc_before_save.as_ref().is_some_and(|b| {
            !pyval::py_eq(
                st.doc.get(f).unwrap_or(&Value::Null),
                b.get(f).unwrap_or(&Value::Null),
            )
        })
    };
    if !st.is_new() && changed(st, "file_url") {
        let url = if tget(st, "file_url") {
            unquote(&sget(st, "file_url"))
        } else {
            String::new()
        };
        set(st, "file_url", Value::Str(url));
        normalize_file_url(ctx, st)?;
        validate_private_file_access(ctx, st).await?;
    }
    if !st.is_new() && changed(st, "is_private") {
        super::private::handle_is_private_changed(ctx, st).await?;
    }
    let sf = SiteFiles::of(ctx)?;
    validate_file_path(ctx, &sf, st)?;
    validate_file_url(ctx, st)?;
    validate_file_on_disk(ctx, &sf, st)?;
    if let Some(v) = ctx
        .form_dict
        .get("file_size")
        .filter(|v| karat_core::pystr::truthy(v))
    {
        let v = pyval::from_json(v);
        set(st, "file_size", v);
    }
    Ok(())
}

/// `SPECIAL_CHAR_PATTERN.search(attached_to_field)` (frappe/database/schema.py:9,
/// `re.compile(r"[\W]", re.UNICODE)`) in `File.validate_attachment_references`: Python's `\w`
/// ([`crate::validators::is_py_word`], table from the oracle), not `char::is_alphanumeric`, which also accepts
/// combining marks Mn/Mc and part of So (review G2 C-8).
fn special_char_in_fieldname(field: &str) -> bool {
    field.chars().any(|c| !crate::validators::is_py_word(c))
}

/// `validate_attachment_references` (223-241).
async fn validate_attachment_references(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !tget(st, "attached_to_doctype") {
        return Ok(());
    }
    let name_ok = matches!(
        st.doc.get("attached_to_name"),
        Some(Value::Str(s)) if !s.is_empty()
    ) || matches!(st.doc.get("attached_to_name"), Some(Value::Int(i)) if *i != 0);
    if !name_ok {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            "Attached To Name must be a string or an integer",
        ));
    }
    let field = sget(st, "attached_to_field");
    if special_char_in_fieldname(&field) {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            "The fieldname you've specified in Attached To Field is invalid",
        ));
    }
    if st.flags.ignore_permissions {
        return Ok(());
    }
    check_write_permission(
        ctx,
        Some(&sget(st, "attached_to_doctype")),
        Some(&sget(st, "attached_to_name")),
    )
    .await
}

/// `frappe/handler.py:check_write_permission(doctype, name)` (244-259).
pub async fn check_write_permission(
    ctx: &mut Ctx,
    doctype: Option<&str>,
    name: Option<&str>,
) -> FrappeResult<()> {
    let Some(doctype) = doctype.filter(|d| !d.is_empty()) else {
        return Ok(());
    };
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        karat_perm::has_permission_or_throw(ctx, karat_perm::HasPerm::new(doctype, "write"))
            .await?;
        return Ok(());
    };
    let found = match crate::load::get_doc(ctx, doctype, name, false).await {
        Ok(found) => found,
        Err(mut e) if e.exc.is_a(ExcType::DoesNotExistError) => {
            ctx.absorb_pending_message(&mut e);
            // The DocType does not exist: `get_meta` fails (its message stays in message_log), then `frappe.new_doc`
            // -> `get_controller` -> ImportError of module Core (`modules/utils.py:load_doctype_module`).
            return Err(crate::non_str_doctype(ctx, &serde_json::Value::from(doctype)).await);
        }
        Err(e) => return Err(e),
    };
    match found {
        Some(loaded) => karat_perm::check_permission(ctx, &loaded.doc, "write").await,
        None => {
            // `frappe.new_doc(doctype).check_permission("write")`.
            ctx.clear_last_message();
            let meta = karat_meta::get_meta(ctx, doctype).await?;
            let template = crate::defaults::new_doc_template(ctx, &meta).await?;
            let mut fresh = Document::new(meta.name.clone());
            for (k, v) in template {
                fresh.set(k, v);
            }
            karat_perm::check_permission(ctx, &fresh, "write").await
        }
    }
}

/// `enforce_public_file_restrictions` (243-250): `try: frappe.only_for("System Manager") except PermissionError:
/// frappe.throw(_("Only System Managers can make this file public."))`. `PermissionError` in `file.py` is
/// Python's built-in `PermissionError` (`OSError`; that module does not import `frappe.PermissionError`), so the
/// `frappe.PermissionError` from `only_for` is not caught: 403 without `_server_messages`, and that message never
/// appears (OE, M5 S9 `write/file/settings_reset`). An upstream bug that is visible from outside, replicated.
async fn enforce_public_file_restrictions(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if tget(st, "is_private")
        || system_setting_int(ctx, "only_allow_system_managers_to_upload_public_files").await? == 0
    {
        return Ok(());
    }
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await
}

/// `validate_file_on_disk` (539-547).
fn validate_file_on_disk(ctx: &mut Ctx, sf: &SiteFiles, st: &DocState) -> FrappeResult<()> {
    let full = get_full_path(ctx, sf, st)?;
    if starts_with_any(&full, &URL_PREFIXES) {
        return Ok(());
    }
    if !sf.exists(&full) {
        let url = sget(st, "file_url");
        return Err(throw(
            ctx,
            ExcType::OSError,
            format!("File {url} does not exist"),
        ));
    }
    Ok(())
}

/// `after_insert` (148-150) -> `create_attachment_record` (1024-1032).
pub async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "is_folder") {
        return Ok(());
    }
    let icon = if tget(st, "is_private") {
        " <i class=\"fa fa-lock text-warning\"></i>"
    } else {
        ""
    };
    let url = sget(st, "file_url");
    let file_url = if url.is_empty() {
        sget(st, "file_name")
    } else {
        karat_core::urls::quote(&url, "/:")
    };
    let name = sget(st, "file_name");
    let file_name = crate::validators::escape_html(if name.is_empty() { &url } else { &name });
    let text = format!("<a href='{file_url}' target='_blank'>{file_name}</a>{icon}");
    add_comment_in_reference_doc(
        ctx,
        st,
        crate::comment::AttachmentComment::Attachment,
        &text,
    )
    .await
}

/// `add_comment_in_reference_doc` (1034-1040).
async fn add_comment_in_reference_doc(
    ctx: &mut Ctx,
    st: &DocState,
    kind: crate::comment::AttachmentComment,
    text: &str,
) -> FrappeResult<()> {
    if !(tget(st, "attached_to_doctype") && tget(st, "attached_to_name")) {
        return Ok(());
    }
    crate::comment::add_attachment_comment(
        ctx,
        &sget(st, "attached_to_doctype"),
        &sget(st, "attached_to_name"),
        kind,
        text,
    )
    .await
}

/// `on_trash` (319-326).
pub async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if tget(st, "is_home_folder") || tget(st, "is_attachments_folder") {
        return Err(throw(
            ctx,
            ExcType::ValidationError,
            "Cannot delete Home and Attachments folders",
        ));
    }
    if tget(st, "is_folder") {
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `name` from `tabFile` where `folder` = ? limit 1",
            &[st.doc.get("name").cloned().unwrap_or(Value::Null)],
        )
        .await?;
        if !rows.is_empty() {
            let name = sget(st, "name");
            return Err(throw(
                ctx,
                ExcType::FolderNotEmpty,
                format!("Folder {name} is not empty"),
            ));
        }
    }
    let doc = st.doc.clone();
    validate_protected_file(ctx, &doc).await?;
    ctx.db
        .after_commit(AfterCommit::Job(delete_file_on_disk_job(
            &ctx.user, &st.doc,
        )));
    if !tget(st, "is_folder") {
        let text = sget(st, "file_name");
        add_comment_in_reference_doc(
            ctx,
            st,
            crate::comment::AttachmentComment::AttachmentRemoved,
            &text,
        )
        .await?;
    }
    Ok(())
}

/// `core/doctype/file/utils.py:setup_folder_path` (42-50): `file.folder = new_parent; file.save()`, then a moved
/// folder goes through `rename_doc` to `<new_parent>/<file_name>` (`get_name_based_on_parent_folder`).
pub async fn setup_folder_path(
    ctx: &mut Ctx,
    filename: &Value,
    new_parent: &str,
) -> FrappeResult<()> {
    let Some(loaded) = crate::load::get_doc_by(ctx, "File", filename, false).await? else {
        let shown = match filename {
            Value::Null => "None".to_owned(),
            v => pyval::cstr(v),
        };
        return Err(crate::load::not_found(ctx, "File", &shown));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    set(&mut st, "folder", Value::from(new_parent));
    crate::lifecycle::save(ctx, &mut st).await?;
    if tget(&st, "is_folder") {
        // STUB S-DOC-12: `rename_doc("File", folder, ...)` of a folder moved by `move_file` (with `File.after_rename`
        // -> `setup_folder_path` of the children); rename does not exist in Karat yet (M7 SPEC.md:82).
        return Err(ctx.not_implemented("move_file folder (rename_doc File)"));
    }
    Ok(())
}

/// `validate_protected_file` (672-707).
pub async fn validate_protected_file(ctx: &mut Ctx, doc: &Document) -> FrappeResult<()> {
    let get = |f: &str| doc.get(f).filter(|v| pyval::truthy(v)).map(pyval::cstr);
    let (Some(dt), Some(dn)) = (get("attached_to_doctype"), get("attached_to_name")) else {
        return Ok(());
    };
    let ref_doc = match crate::load::get_doc(ctx, &dt, &dn, false).await {
        Ok(Some(l)) => l,
        Ok(None) => {
            ctx.clear_last_message();
            return Ok(());
        }
        Err(e) if e.exc == ExcType::DoesNotExistError => return Ok(()),
        Err(e) if matches!(e.exc, ExcType::ImportError | ExcType::ModuleNotFoundError) => {
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let docstatus = ref_doc
        .doc
        .get("docstatus")
        .map(crate::num::cint)
        .unwrap_or(0);
    if docstatus == 0
        || karat_core::meta::value_cint(ref_doc.meta().get("protect_attached_files")) == 0
    {
        return Ok(());
    }
    if docstatus == 2
        && karat_perm::has_permission(
            ctx,
            karat_perm::HasPerm::new(&ref_doc.doc.doctype, "delete").doc(&ref_doc.doc),
        )
        .await?
    {
        return Ok(());
    }
    Err(throw_titled(
        ctx,
        "This file is attached to a protected document and cannot be changed or deleted.",
        "Protected File",
    ))
}

/// `frappe.db.after_commit.add(self._delete_file_on_disk)` (324, 709-724): runs after the commit with a
/// new transaction.
fn delete_file_on_disk_job(user: &str, doc: &Document) -> Job {
    let get = |f: &str| doc.get(f).filter(|v| pyval::truthy(v)).map(pyval::cstr);
    let name = get("name").unwrap_or_default();
    let hash = get("content_hash");
    let file_url = get("file_url").unwrap_or_default();
    let thumb = get("thumbnail_url").unwrap_or_default();
    Job::new(
        "frappe.core.doctype.file.file.File._delete_file_on_disk",
        user,
        move |ctx: &mut Ctx| {
            Box::pin(async move {
                let sf = SiteFiles::of(ctx)?;
                let not_shared = match &hash {
                    Some(h) => karat_db::sql(
                        &mut ctx.db,
                        "select `name` from `tabFile` where `content_hash` = ? and `name` != ? limit 1",
                        &[Value::Str(h.clone()), Value::Str(name.clone())],
                    )
                    .await?
                    .is_empty(),
                    None => false,
                };
                if not_shared {
                    sf.delete_file(ctx, &file_url)?;
                }
                sf.delete_file(ctx, &thumb)
            })
        },
    )
}

/// `validate_file_url_matches_record` (1049-1056): the `file_url` of the document in memory must equal the
/// `file_url` of the File row with the same name in the DB (`frappe.db.get_value("File", self.name, "file_url")`),
/// otherwise PermissionError.
async fn validate_file_url_matches_record(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !tget(st, "file_url") {
        return Ok(());
    }
    let actual = match st.doc.get("name").filter(|v| pyval::truthy(v)) {
        Some(name) => karat_db::sql(
            &mut ctx.db,
            "select `file_url` from `tabFile` where `name` = ? order by `creation` desc limit 1",
            std::slice::from_ref(name),
        )
        .await?
        .into_iter()
        .next()
        .and_then(|r| r.get("file_url").cloned()),
        None => None,
    };
    if actual.as_ref() != st.doc.get("file_url") {
        return Err(throw(
            ctx,
            ExcType::PermissionError,
            "The File URL does not belong to this File record",
        ));
    }
    Ok(())
}

/// `File.optimize_file` (1058-1089, `@frappe.whitelist()`): the controller method that the "Optimize" button of the
/// File form calls (`file.js:24-28` for raster files with `file_size > 0`, `:119-121` `frm.call("optimize_file")` =
/// POST `run_doc_method`; review G4 A-1). Upstream order:
/// `frappe.has_permission("File", "write", self.name, throw=True)`, folder `TypeError`,
/// [`validate_file_url_matches_record`], `mimetypes.guess_type(file_name)`, only local images (built-in
/// `NotImplementedError` 500, not D-4), SVG `TypeError`, `get_content`, `utils/image.py:optimize_image` (failure:
/// `msgprint("Failed to optimize image: ...")`, then the original contents), same contents -> done without a save,
/// otherwise `save_file(content, overwrite=True)`, then `save()`. The result bytes of `optimize_image` differ from
/// PIL (DEV-35).
pub fn optimize_file<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _kwargs: serde_json::Map<String, serde_json::Value>,
) -> karat_core::BoxFuture<'a, FrappeResult<Option<serde_json::Value>>> {
    Box::pin(async move {
        init_state(st);
        let name = sget(st, "name");
        let req = karat_perm::HasPerm::new("File", "write");
        let req = if tget(st, "name") {
            req.name(&name)
        } else {
            req
        };
        karat_perm::has_permission_or_throw(ctx, req).await?;
        if tget(st, "is_folder") {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "Folders cannot be optimized",
            ));
        }
        validate_file_url_matches_record(ctx, st).await?;
        let file_name = match st.doc.get("file_name") {
            None | Some(Value::Null) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "expected str, bytes or os.PathLike object, not NoneType",
                ));
            }
            Some(v) => pyval::cstr(v),
        };
        let Some(content_type) = mime::guess_mimetype(&file_name)? else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'NoneType' object has no attribute 'startswith'",
            ));
        };
        // `content_type.startswith("image/") and self.file_size > 0`.
        let is_local_image = content_type.starts_with("image/") && {
            match st.doc.get("file_size") {
                None | Some(Value::Null) => {
                    return Err(FrappeError::new(
                        ExcType::TypeError,
                        "'>' not supported between instances of 'NoneType' and 'int'",
                    ));
                }
                Some(Value::Int(n)) => *n > 0,
                Some(Value::Float(f)) => *f > 0.0,
                Some(v) => pyval::truthy(v),
            }
        };
        if !is_local_image {
            // Python's built-in `raise NotImplementedError(...)`: a replicated oracle 500 (E-18), not the D-4 501.
            let mut e = FrappeError::new(
                ExcType::NotImplementedError,
                "Only local image files can be optimized",
            );
            e.status_override = Some(500);
            return Err(e);
        }
        if content_type == "image/svg+xml" {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "Optimization of SVG images is not supported",
            ));
        }
        let input = load_content(ctx, st).await?;
        if matches!(*input, FileContent::Text(_)) {
            // `Image.open(io.BytesIO(<str>))` fails inside the `try` of `optimize_image`, the original contents are
            // returned.
            ctx.msgprint(MsgPrint::new(
                "Failed to optimize image: a bytes-like object is required, not 'str'",
            ))?;
            return Ok(None);
        }
        let optimized = match super::image::optimize(input, &content_type, 1024.0, 768.0).await? {
            Ok(Some(b)) => b,
            Ok(None) => return Ok(None),
            Err(e) => {
                ctx.msgprint(MsgPrint::new(format!("Failed to optimize image: {e}")))?;
                return Ok(None);
            }
        };
        save_file(
            ctx,
            st,
            Some(Arc::new(FileContent::Bytes(optimized))),
            SaveFileOpts {
                overwrite: true,
                ..SaveFileOpts::default()
            },
        )
        .await?;
        crate::lifecycle::save(ctx, st).await?;
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    use super::special_char_in_fieldname;

    #[test]
    fn attached_to_field_uses_python_w() {
        // Accepted by Python's `\w` (str.isalnum or `_`).
        for ok in ["", "kt_attach", "notes", "\u{e4}1", "_x9"] {
            assert!(!special_char_in_fieldname(ok), "{ok:?}");
        }
        // Rejected upstream (re `[\W]`), including combining marks that pass `char::is_alphanumeric`:
        // U+093E (Mc), U+0345 (Mn), U+24B6 (So).
        for bad in ["a-b", "a b", "a.b"] {
            assert!(special_char_in_fieldname(bad), "{bad:?}");
        }
        for bad in ["a\u{93e}", "a\u{345}b", "a\u{24b6}"] {
            assert!(special_char_in_fieldname(bad), "{bad:?}");
            // The old predicate (`is_alphanumeric`) accepts it: regression C-8.
            assert!(
                bad.chars().all(|c| c.is_alphanumeric() || c == '_'),
                "{bad:?}"
            );
        }
    }
}
