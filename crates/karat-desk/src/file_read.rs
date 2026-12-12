//! Baca dan sajikan berkas (FR-API-6, M4-D9, tahap S11):
//!
//! - hook `has_permission` File (`core/doctype/file/file.py:has_permission`, port S10 di
//!   [`karat_doc::file::perm::has_permission`]) didaftarkan ke `karat_sdk::perm_hooks`; PQC File di
//!   `karat_perm::hooks::file`;
//! - `/private/files/**`: `utils/response.py:download_private_file` (294-307) dengan
//!   `core/doctype/file/utils.py:find_file_by_url` (485-499), `File.is_downloadable` (1017),
//!   `core/doctype/access_log/access_log.py:make_access_log` (lewat `Document.deferred_insert`), lalu
//!   `send_private_file` ([`karat_http::files`], X-Accel nginx);
//! - `frappe.handler.download_file` (`handler.py:262-279`, alias `download_file`; override
//!   `frappe.utils.file_manager.download_file` dan `frappe.core.doctype.file.file.download_file` dari manifest);
//! - `frappe/core/api/file.py`: `get_attached_images` (16-38), `get_files_in_folder` (41-60),
//!   `get_files_by_search_text` (63-80) di atas `frappe.get_list("File")` ber-PQC File.
//!
//! Beda dari upstream (keamanan, DEV-42, K-W3-1; teks asal `docs/m4/handoff-s11.md`): `find_file_by_url` membandingkan
//! `file_url` lewat collation MariaDB `utf8mb4_unicode_ci` (tanpa peka huruf, spasi akhir diabaikan), lalu
//! `send_private_file` menyajikan path **request**, bukan `file_url` File yang lolos izin. Di oracle, user yang
//! memiliki File `/private/files/A.txt` dapat mengunduh `/private/files/a.txt` milik user lain (diamati 12 Des 2026).
//! Karat tetap memakai File pertama yang lolos izin untuk `Content-Type` dan Access Log seperti upstream, tetapi
//! hanya menyajikan berkas disk bila ada File yang lolos izin dengan `file_url` persis sama dengan path request;
//! selain itu nginx menjawab 404 seperti berkas yang tidak ada (yang memang terjadi di oracle untuk varian huruf
//! berkas milik sendiri).

use crate::client::frappe_get_list;
use crate::deferred_insert;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_doc::DocState;
use karat_doc::file::{FileContent, mime, ops, perm};
use karat_doc::serialize::{ValidDict, get_valid_dict};
use karat_http::files::{self, FORBIDDEN_DESCRIPTION, PRIVATE_FILES_PREFIX};
use karat_http::registry::{Args, Atom, MethodResult, MethodSpec, Param, ParamType};
use karat_http::response::{Download, ResponseType, set_response_type};
use karat_http::{Registry, WebMatch};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};

/// Daftarkan hook izin File, route `/private/files/`, dan method baca berkas.
pub fn register(reg: &mut Registry) {
    karat_sdk::perm_hooks::register_has_permission(
        karat_perm::hooks::file::FILE_HAS_PERMISSION,
        file_has_permission,
    );
    reg.web(
        WebMatch::Prefix(PRIVATE_FILES_PREFIX.to_owned()),
        download_private_file,
    );
    reg.method(
        MethodSpec::new("frappe.handler.download_file", download_file)
            .allow_guest()
            .params(&[Param::required("file_url", ParamType::Str)]),
    );
    reg.alias("download_file", "frappe.handler.download_file");
    reg.method(
        MethodSpec::new(
            "frappe.core.api.file.get_attached_images",
            get_attached_images,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required(
                "names",
                ParamType::Union(&[Atom::ListOf(&[Atom::Str]), Atom::Str]),
            ),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.core.api.file.get_files_in_folder",
            get_files_in_folder,
        )
        .params(&[
            Param::required("folder", ParamType::Str),
            Param::with_default("start", ParamType::Int),
            Param::with_default("page_length", ParamType::Int),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.core.api.file.get_files_by_search_text",
            get_files_by_search_text,
        )
        .params(&[Param::required("text", ParamType::Str)]),
    );
}

/// Hook `frappe.core.doctype.file.file.has_permission(doc, ptype, user)` untuk `karat_sdk::perm_hooks`.
fn file_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a karat_core::Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = (!user.is_empty()).then_some(user);
        perm::has_permission(ctx, doc, ptype, user).await
    })
}

/// `str(x)` Python untuk nilai `form_dict`/argumen.
fn py_str(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

/// File yang ditemukan `find_file_by_url`.
struct Found {
    /// Dokumen File pertama yang lolos `is_downloadable` (urutan `frappe.get_all`).
    st: DocState,
    /// Ada File yang lolos izin dengan `file_url` persis sama dengan path yang dicari (lihat dok modul).
    exact: bool,
}

/// `find_file_by_url(path, name)`: `frappe.get_all("File", filters={"file_url": path[, "name": name]},
/// fields="*")`, lalu File pertama yang `is_downloadable()` (`has_permission(self, "read")`).
async fn find_file_by_url(
    ctx: &mut Ctx,
    path: &str,
    name: Option<&str>,
) -> FrappeResult<Option<Found>> {
    let mut filters = Map::new();
    filters.insert("file_url".into(), Json::String(path.to_owned()));
    if let Some(n) = name {
        filters.insert("name".into(), Json::String(n.to_owned()));
    }
    let args = ExecuteArgs::new()
        .set("filters", Json::Object(filters))
        .set("fields", json!("*"));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "File", args).await?;
    let mut found: Option<Found> = None;
    for row in rows {
        let st = DocState::from_values(ctx, "File", row).await?;
        if !perm::has_permission(ctx, &st.doc, "read", None).await? {
            continue;
        }
        let exact = matches!(st.doc.get("file_url"), Some(Value::Str(u)) if u == path);
        match &mut found {
            None => {
                found = Some(Found { st, exact });
                if exact {
                    break;
                }
            }
            Some(f) if exact => {
                f.exact = true;
                break;
            }
            Some(_) => {}
        }
    }
    Ok(found)
}

/// `make_access_log(doctype, document, file_type)`: `frappe.get_doc({...})` Access Log lalu `deferred_insert()`
/// (`set_user_and_timestamp`, `get_valid_dict(convert_dates_to_str=True, ignore_virtual=True)`, `RPUSH` antrean
/// `insert_queue_for_Access Log`; ke DB oleh job `save_to_db` M5: registri S-MISC-04, guard di `deferred_insert`).
async fn make_access_log(
    ctx: &mut Ctx,
    doctype: &str,
    document: &str,
    file_type: &str,
) -> FrappeResult<()> {
    let mut values = indexmap::IndexMap::new();
    values.insert("doctype".into(), Value::from("Access Log"));
    values.insert("user".into(), Value::from(ctx.user.as_str()));
    values.insert("export_from".into(), Value::from(doctype));
    values.insert("reference_document".into(), Value::from(document));
    values.insert("file_type".into(), Value::from(file_type));
    for k in ["report_name", "page", "method", "filters", "columns"] {
        values.insert(k.into(), Value::Null);
    }
    let mut st = DocState::from_values(ctx, "Access Log", values).await?;
    // `Document.deferred_insert`: `set_user_and_timestamp()`, `creation = creation or modified`,
    // `owner = owner or modified_by`.
    let now = karat_doc::defaults::now_str(ctx)?;
    st.doc.set("modified", Value::Str(now.clone()));
    st.doc.set("modified_by", Value::from(ctx.user.as_str()));
    st.doc.set("creation", Value::Str(now));
    st.doc.set("owner", Value::from(ctx.user.as_str()));
    let dict = get_valid_dict(
        &st.doc,
        st.meta(),
        ValidDict {
            convert_dates_to_str: true,
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )?;
    let record: Map<String, Json> = dict.into_iter().map(|(k, v)| (k, v.to_json())).collect();
    deferred_insert::deferred_insert(ctx, "Access Log", &Json::Object(record)).await
}

/// `os.path.splitext(path)[-1][1:]`.
fn ext_without_dot(path: &str) -> &str {
    files::splitext_ext(path).get(1..).unwrap_or("")
}

/// `download_private_file(path)` (route `/private/files/`, semua method).
fn download_private_file(
    ctx: &mut Ctx,
) -> BoxFuture<'_, Result<axum::response::Response, FrappeError>> {
    Box::pin(async move {
        let path = ctx.request.path.clone();
        if ctx.user == "Guest" {
            return Ok(files::forbidden(FORBIDDEN_DESCRIPTION));
        }
        let fid = ctx
            .form_dict
            .get("fid")
            .filter(|v| karat_core::pystr::truthy(v))
            .map(py_str);
        let Some(found) = find_file_by_url(ctx, &path, fid.as_deref()).await? else {
            return Ok(files::forbidden(FORBIDDEN_DESCRIPTION));
        };
        let name = found
            .st
            .doc
            .get("name")
            .map(karat_doc::pyval::cstr)
            .unwrap_or_default();
        make_access_log(ctx, "File", &name, ext_without_dot(&path)).await?;
        // `path.split("/private", 1)[1]`.
        let rest = path.split_once("/private").map_or("", |(_, r)| r);
        let private_path = ctx
            .site
            .config
            .str("private_path")
            .unwrap_or("private")
            .to_owned();
        // `filename = filename or os.path.basename(path)` dengan `filename=file.file_name`.
        let file_name = found
            .st
            .doc
            .get("file_name")
            .filter(|v| karat_doc::pyval::truthy(v))
            .map(karat_doc::pyval::cstr);
        let joined = format!("{private_path}/{}", rest.trim_matches('/'));
        let filename =
            file_name.unwrap_or_else(|| joined.rsplit('/').next().unwrap_or("").to_owned());
        let mimetype = mime::guess_type(&filename)?.0;
        Ok(files::send_private_file(
            &private_path,
            rest,
            &filename,
            mimetype.as_deref(),
            found.exact,
        ))
    })
}

/// `handler.py:download_file(file_url)`.
fn download_file(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let file_url = args.str("file_url").unwrap_or_default().to_owned();
        let Some(mut found) = find_file_by_url(ctx, &file_url, None).await? else {
            // `raise frappe.PermissionError` (tanpa pesan).
            return Err(FrappeError::new(ExcType::PermissionError, ""));
        };
        // `os.path.basename(file_url)`.
        let filename = file_url.rsplit('/').next().unwrap_or("").to_owned();
        ctx.response
            .insert("filename".into(), Json::String(filename.clone()));
        let content = match ops::get_content(ctx, &mut found.st).await? {
            FileContent::Bytes(b) => b,
            FileContent::Text(t) => t.into_bytes(),
        };
        let mimetype = mime::guess_type(&filename)?
            .0
            .unwrap_or_else(|| "application/unknown".to_owned());
        set_response_type(
            ctx,
            ResponseType::Download(Download {
                filename,
                content: content.into(),
                mimetype,
                display_content_as: None,
            }),
        );
        Ok(None)
    })
}

/// `core/api/file.py:get_attached_images(doctype, names)`.
fn get_attached_images(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let names = match args.get("names") {
            // `json.loads(names)`.
            Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s)?,
            Some(v) => v.clone(),
            None => Json::Null,
        };
        let mut kwargs = Map::new();
        kwargs.insert(
            "filters".into(),
            json!({
                "attached_to_doctype": doctype,
                "attached_to_name": ["in", names],
                "is_folder": 0,
            }),
        );
        kwargs.insert(
            "fields".into(),
            json!(["file_url", "attached_to_name as docname"]),
        );
        let rows = frappe_get_list(ctx, "File", kwargs).await?.to_json();
        let mut out = Map::new();
        for row in rows.as_array().map_or(&[][..], Vec::as_slice) {
            let docname = row.get("docname").map_or_else(|| "None".to_owned(), py_str);
            let url = row.get("file_url").cloned().unwrap_or(Json::Null);
            match out.get_mut(&docname) {
                Some(Json::Array(list)) => list.push(url),
                _ => {
                    out.insert(docname, Json::Array(vec![url]));
                }
            }
        }
        Ok(Some(Json::Object(out)))
    })
}

/// Nilai int argumen ber-default (`start: int = 0`, `page_length: int = 20`).
fn int_arg(args: &Args, name: &str, default: i64) -> i64 {
    args.int(name).unwrap_or(default)
}

/// `core/api/file.py:get_files_in_folder(folder, start=0, page_length=20)`.
fn get_files_in_folder(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let folder = args.str("folder").unwrap_or_default().to_owned();
        let start = int_arg(&args, "start", 0);
        let page_length = int_arg(&args, "page_length", 20);
        let fields = ["name", "file_name", "file_url", "is_folder", "modified"];
        // `frappe.db.get_value("File", "Home/Attachments", fields, as_dict=1)` (tanpa izin).
        let attachment_folder = {
            let args = ExecuteArgs::new()
                .set("filters", json!({"name": "Home/Attachments"}))
                .set("fields", json!(fields))
                .set("limit_page_length", json!(1));
            karat_db::query::run_list(&mut CtxEnv::new(ctx), "File", args)
                .await?
                .into_iter()
                .next()
                .map(|r| {
                    Json::Object(
                        r.into_iter()
                            .map(|(k, v)| (k, v.to_json()))
                            .collect::<Map<String, Json>>(),
                    )
                })
                .unwrap_or(Json::Null)
        };
        // `frappe.get_list("File", {"folder": folder}, [fields], start=start, page_length=page_length + 1)`:
        // posisional `fields`, `filters` (ditukar `DatabaseQuery.execute` karena dict).
        let mut kwargs = Map::new();
        kwargs.insert("fields".into(), json!({"folder": folder}));
        kwargs.insert("filters".into(), json!(fields));
        kwargs.insert("start".into(), json!(start));
        kwargs.insert("page_length".into(), json!(page_length.saturating_add(1)));
        let files = frappe_get_list(ctx, "File", kwargs).await?.to_json();
        let mut files = match files {
            Json::Array(a) => a,
            other => vec![other],
        };
        if folder == "Home" && !files.contains(&attachment_folder) {
            files.insert(0, attachment_folder);
        }
        let n = usize::try_from(page_length.max(0)).unwrap_or(usize::MAX);
        let has_more = i64::try_from(files.len()).unwrap_or(i64::MAX) > page_length;
        // `files[:page_length]` (slice Python: indeks negatif dihitung dari belakang).
        let take = if page_length < 0 {
            files
                .len()
                .saturating_sub(usize::try_from(page_length.unsigned_abs()).unwrap_or(usize::MAX))
        } else {
            n.min(files.len())
        };
        files.truncate(take);
        Ok(Some(json!({"files": files, "has_more": has_more})))
    })
}

/// `core/api/file.py:get_files_by_search_text(text)`.
fn get_files_by_search_text(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let text = args.str("text").unwrap_or_default();
        if text.is_empty() {
            return Ok(Some(json!([])));
        }
        let text = format!("%{}%", text.to_lowercase());
        let mut kwargs = Map::new();
        kwargs.insert(
            "fields".into(),
            json!(["name", "file_name", "file_url", "is_folder", "modified"]),
        );
        kwargs.insert("filters".into(), json!({"is_folder": false}));
        kwargs.insert(
            "or_filters".into(),
            json!({
                "file_name": ["like", text],
                "file_url": text,
                "name": ["like", text],
            }),
        );
        kwargs.insert("order_by".into(), json!("creation desc"));
        kwargs.insert("limit".into(), json!(20));
        Ok(Some(frappe_get_list(ctx, "File", kwargs).await?.to_json()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ekstensi_access_log() {
        assert_eq!(ext_without_dot("/private/files/a.txt"), "txt");
        assert_eq!(ext_without_dot("/private/files/a.tar.GZ"), "GZ");
        assert_eq!(ext_without_dot("/private/files/.hidden"), "");
        assert_eq!(ext_without_dot("/private/files/noext"), "");
        assert_eq!(ext_without_dot("/private/files/a."), "");
    }

    #[test]
    fn str_python() {
        assert_eq!(py_str(&json!("abc")), "abc");
        assert_eq!(py_str(&json!(12)), "12");
        assert_eq!(py_str(&json!(true)), "True");
        assert_eq!(py_str(&Json::Null), "None");
    }

    #[test]
    fn route_dan_method_terdaftar() {
        let mut reg = Registry::new();
        register(&mut reg);
        assert!(reg.web_handler("/private/files/x.txt").is_some());
        for m in [
            "frappe.handler.download_file",
            "download_file",
            "frappe.core.api.file.get_attached_images",
            "frappe.core.api.file.get_files_in_folder",
            "frappe.core.api.file.get_files_by_search_text",
        ] {
            assert!(reg.get(m).is_some(), "{m}");
        }
        assert!(
            karat_sdk::perm_hooks::has_permission_hook(
                karat_perm::hooks::file::FILE_HAS_PERMISSION
            )
            .is_some()
        );
    }

    /// Ctx DB pribadi (`KARAT_TEST_SITES`, site `karat.localhost` dari snapshot) sebagai `user`.
    async fn db_ctx(user: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/private/files/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user(user, Some("System User".into()));
        Some(ctx)
    }

    /// DEV-42 (keamanan, K-W3-1): `find_file_by_url` mencocokkan `file_url` lewat collation MariaDB tanpa
    /// peka huruf seperti upstream, tetapi `exact` hanya benar bila File yang lolos izin punya `file_url` persis sama.
    /// File sintetis di transaksi yang di-rollback: berkas privat `user_perm` dan varian hurufnya milik
    /// `user_limited`.
    #[tokio::test]
    async fn varian_huruf_file_url_tidak_membuka_berkas_user_lain_db() {
        let Some(mut ctx) = db_ctx("user_limited@example.com").await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        for (name, owner, url) in [
            (
                "s11-case-perm",
                "user_perm@example.com",
                "/private/files/s11-case.txt",
            ),
            (
                "s11-case-limited",
                "user_limited@example.com",
                "/private/files/S11-CASE.txt",
            ),
        ] {
            karat_db::sql(
                &mut ctx.db,
                "INSERT INTO `tabFile` (`name`, `creation`, `modified`, `owner`, `is_private`, `file_name`, \
                 `file_url`, `folder`) VALUES (?, NOW(6), NOW(6), ?, 1, ?, ?, 'Home')",
                &[
                    Value::from(name),
                    Value::from(owner),
                    Value::from(url.trim_start_matches("/private/files/")),
                    Value::from(url),
                ],
            )
            .await
            .unwrap();
        }
        // Upstream: File milik user_limited lolos izin untuk path berkas user_perm.
        let found = find_file_by_url(&mut ctx, "/private/files/s11-case.txt", None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            found
                .st
                .doc
                .get("name")
                .map(karat_doc::pyval::cstr)
                .as_deref(),
            Some("s11-case-limited")
        );
        assert!(!found.exact, "berkas disk user lain tidak boleh disajikan");
        // Path persis milik sendiri: disajikan.
        let own = find_file_by_url(&mut ctx, "/private/files/S11-CASE.txt", None)
            .await
            .unwrap()
            .unwrap();
        assert!(own.exact);
        // Spasi akhir (PAD SPACE) cocok di DB tetapi tidak persis.
        let pad = find_file_by_url(&mut ctx, "/private/files/S11-CASE.txt ", None)
            .await
            .unwrap()
            .unwrap();
        assert!(!pad.exact);
        // fid lain: tidak ada File yang lolos.
        assert!(
            find_file_by_url(
                &mut ctx,
                "/private/files/s11-case.txt",
                Some("s11-case-perm")
            )
            .await
            .unwrap()
            .is_none()
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
