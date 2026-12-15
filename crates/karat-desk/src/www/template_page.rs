//! Port sempit `website/page_renderers/template_page.py:TemplatePage` (U3, M4-D7): halaman frappe `404`, `error`,
//! `message`, `logout`, dan `me` (juga `/profile` lewat `website_route_rules`), beserta turunannya
//! `NotFoundPage`, `NotPermittedPage`, dan `ErrorPage`.
//!
//! Urutan `TemplatePage.get_html` diikuti: `init_context` (`get_website_settings`, `conf.website_context`),
//! `update_context` (`set_page_properties`, `build_version`, properti modul `no_cache`, `get_context` modul
//! `www/<halaman>.py` yang di-port per halaman, `developer_mode`, `http_status_code`), `load_colocated_files`,
//! `set_properties_from_source` (`extract_title`), `post_process_context` (`set_user_info`, `MetaTags` termasuk
//! Website Route Meta, `base_template_path`, awalan judul, hook `update_website_context`, `set_missing_values`),
//! render, lalu `update_toc`. HTML tidak pernah di-cache (DEV-32): `X-From-Cache` selalu `False`, header
//! `Cache-Control` `cache_html` tetap dikirim bila `can_cache(context.no_cache)`.

use super::env::WwwEnv;
use super::login::metatags;
use super::page::Page;
use super::settings::{self, truthy};
use super::{Prefetch, RenderVars, add_csrf_token, template_context_with};
use axum::http::{HeaderValue, StatusCode, header};
use karat_core::apps::AppFiles;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_http::response::web_local;
use karat_sdk::hooks::Hooks;
use serde_json::{Map, Value as Json, json};

/// `cache_html`: header untuk halaman yang boleh di-cache.
pub const CACHE_HEADERS: &str = "private,max-age=300,stale-while-revalidate=10800";

/// Halaman www frappe yang di-port (U3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ported {
    /// `www/404.html` + `404.py`.
    NotFound,
    /// `www/error.html` + `error.py`.
    Error,
    /// `www/message.html` + `message.py`.
    Message,
    /// `www/logout.html` + `logout.py`.
    Logout,
    /// `www/me.html` + `me.py`.
    Me,
    /// `www/update-password.html` + `update_password.py` (M5 S18, S-WWW-12 bagian (a)).
    UpdatePassword,
}

impl Ported {
    pub fn from_endpoint(endpoint: &str) -> Option<Self> {
        Some(match endpoint {
            "404" => Self::NotFound,
            "error" => Self::Error,
            "message" => Self::Message,
            "logout" => Self::Logout,
            "me" => Self::Me,
            "update-password" => Self::UpdatePassword,
            _ => return None,
        })
    }

    pub fn endpoint(self) -> &'static str {
        match self {
            Self::NotFound => "404",
            Self::Error => "error",
            Self::Message => "message",
            Self::Logout => "logout",
            Self::Me => "me",
            Self::UpdatePassword => "update-password",
        }
    }

    /// `template_path` frappe (`set_standard_path`).
    pub fn template(self) -> String {
        format!("www/{}.html", self.endpoint())
    }

    /// Atribut modul `no_cache = 1` (`set_pymodule_properties`); `404.py` tidak punya.
    fn module_no_cache(self) -> bool {
        !matches!(self, Self::NotFound)
    }
}

/// Berkas hasil `TemplatePage.set_template_path` untuk path asal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateFile {
    pub app: String,
    /// `template_path`, relatif ke paket app (mis. `www/me.html`).
    pub template_path: String,
    /// `name`: nama berkas tanpa ekstensi.
    pub name: String,
    /// `basename` relatif ke paket app, tanpa ekstensi (mis. `www/me`).
    pub basename: String,
}

impl TemplateFile {
    /// `can_render`: `template_path` tidak berakhiran sufiks loader Python (`importlib.machinery.all_suffixes()`).
    pub fn is_python(&self) -> bool {
        const PY_LOADER_SUFFIXES: [&str; 4] = [".py", ".pyc", ".so", ".pyd"];
        PY_LOADER_SUFFIXES
            .iter()
            .any(|s| self.template_path.ends_with(s))
    }
}

/// `website/utils.py:is_binary_file`: 1024 byte pertama memuat byte di luar `textchars`.
pub fn is_binary(content: &[u8]) -> bool {
    content
        .iter()
        .take(1024)
        .any(|&b| matches!(b, 0..=6 | 0x0B | 0x0E..=0x1A | 0x1C..=0x1F | 0x7F))
}

/// `get_start_folders()` (tanpa `flags.web_pages_folders`).
pub const START_FOLDERS: [&str; 2] = ["www", "templates/pages"];

/// `TemplatePage.set_template_path` atas app terpasang dari belakang.
pub fn find_template_in(
    files: &AppFiles,
    installed: &[String],
    path: &str,
) -> Option<TemplateFile> {
    for app in installed.iter().rev() {
        for dir in START_FOLDERS {
            for suffix in ["", ".html", ".md", "/index.html", "/index.md"] {
                let rel = format!("{dir}/{path}{suffix}");
                if !files.exists(app, &rel) || files.is_dir(app, &rel) {
                    continue;
                }
                let binary = match files.read(app, &rel) {
                    Ok(Some(bytes)) => is_binary(&bytes),
                    _ => continue,
                };
                if binary {
                    continue;
                }
                let file_name = rel.rsplit('/').next().unwrap_or(&rel);
                let stem = |s: &str| match s.rfind('.') {
                    Some(i) if i > 0 => s[..i].to_owned(),
                    _ => s.to_owned(),
                };
                let name = stem(file_name);
                let dir_part = rel.rsplit_once('/').map_or("", |(d, _)| d);
                let basename = if dir_part.is_empty() {
                    name.clone()
                } else {
                    format!("{dir_part}/{name}")
                };
                return Some(TemplateFile {
                    app: app.clone(),
                    template_path: rel,
                    name,
                    basename,
                });
            }
        }
    }
    None
}

/// Direktori proses dan app terpasang site request ini.
pub async fn app_files(ctx: &mut Ctx) -> FrappeResult<(AppFiles, std::sync::Arc<Vec<String>>)> {
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(FrappeError::internal("ServerPaths tidak ada di ctx.ext"));
    };
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    Ok((paths.apps.clone(), installed))
}

/// `TemplatePage.set_template_path(path)`.
pub async fn find_template(ctx: &mut Ctx, path: &str) -> FrappeResult<Option<TemplateFile>> {
    let (files, installed) = app_files(ctx).await?;
    Ok(find_template_in(&files, &installed, path))
}

/// Masukan `ErrorPage.init_context`: `http_status_code`, `title`, `message`, `command`, dan teks traceback yang
/// dibaca `error.py:get_context` (`frappe.get_traceback()`; DEV-1: baris exception, bukan traceback Python).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorInit {
    pub http_status_code: u16,
    pub title: Option<String>,
    pub message: Option<String>,
    pub command: Option<String>,
    pub traceback: String,
}

/// Atribut `title`, `message`, dan `command` exception `SessionBootFailed` (`www/desk.py:
/// get_session_boot_failed_error`) yang tidak dibawa `FrappeError`: dipasang di `ctx.ext` oleh
/// [`super::desk::session_boot`] dan dibaca `ErrorPage` untuk exception itu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExceptionAttrs {
    pub title: Option<String>,
    pub message: Option<String>,
    pub command: Option<String>,
}

/// Instans renderer: `BaseRenderer.path` (setelah `set_standard_path`), berkas path asal (`name`, `basename`),
/// halaman yang dirender, status, dan masukan `ErrorPage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatePage {
    pub path: String,
    pub file: Option<TemplateFile>,
    pub page: Ported,
    pub http_status_code: u16,
    pub error: Option<ErrorInit>,
}

/// `TemplatePage(endpoint, http_status_code)` untuk halaman yang di-port.
pub async fn template_page(
    ctx: &mut Ctx,
    page: Ported,
    http_status_code: Option<u16>,
) -> FrappeResult<TemplatePage> {
    let file = find_template(ctx, page.endpoint()).await?;
    Ok(TemplatePage {
        path: page.endpoint().to_owned(),
        file,
        page,
        http_status_code: http_status_code.unwrap_or(200),
        error: None,
    })
}

/// `NotFoundPage(path, http_status_code).render()`: path `404`, status bawaan 404. Cache `website_404` dan
/// `website_page` tidak ditulis (DEV-32).
pub async fn not_found(ctx: &mut Ctx, http_status_code: Option<u16>) -> FrappeResult<Page> {
    let page = template_page(ctx, Ported::NotFound, Some(http_status_code.unwrap_or(404))).await?;
    render(ctx, page).await
}

/// `NotPermittedPage(path, http_status_code, exception).render()`: `frappe.local.message` = `cstr(exception)`,
/// judul "Not Permitted", konteks respons (`indicator_color` red, tombol Login ke `/login?redirect-to=<quote_plus(
/// request.path)>` atau `/login` untuk `/desk*`, `fullpage`), lalu `set_standard_path("message")`: `name` dan
/// `basename` tetap milik path asal, status selalu 403.
pub async fn not_permitted(ctx: &mut Ctx, path: &str, message: &str) -> FrappeResult<Page> {
    let path = super::strip_path(path).to_owned();
    let file = find_template(ctx, &path).await?;
    let request_path = ctx.request.path.clone();
    let action = if request_path.starts_with("/desk/") || request_path == "/desk" {
        "/login".to_owned()
    } else {
        format!(
            "/login?redirect-to={}",
            super::urlparse::quote_plus(&request_path)
        )
    };
    karat_http::response::update_web_local(ctx, |local| {
        local.message = Some(message.to_owned());
        local.message_title = Some("Not Permitted".into());
        let mut c = Map::new();
        c.insert("indicator_color".into(), json!("red"));
        c.insert("primary_action".into(), json!(action));
        c.insert("primary_label".into(), json!("Login"));
        c.insert("fullpage".into(), json!(true));
        local.context = Some(c);
    });
    render(
        ctx,
        TemplatePage {
            path: "message".into(),
            file,
            page: Ported::Message,
            http_status_code: 403,
            error: None,
        },
    )
    .await
}

/// `ErrorPage(http_status_code, exception, title, message).render()`.
pub async fn error_page(ctx: &mut Ctx, init: ErrorInit) -> FrappeResult<Page> {
    let file = find_template(ctx, "error").await?;
    let status = init.http_status_code;
    render(
        ctx,
        TemplatePage {
            path: "error".into(),
            file,
            page: Ported::Error,
            http_status_code: status,
            error: Some(init),
        },
    )
    .await
}

/// `ErrorPage(exception=e)` dari `website/serve.py:handle_exception`: status, judul, pesan, dan `command` dari
/// atribut exception.
pub fn error_init_from(ctx: &Ctx, err: &FrappeError) -> ErrorInit {
    let attrs = if err.exc == ExcType::SessionBootFailed {
        ctx.ext.get::<ExceptionAttrs>().cloned().unwrap_or_default()
    } else {
        ExceptionAttrs::default()
    };
    ErrorInit {
        http_status_code: err.http_status_code(),
        title: attrs.title,
        message: attrs.message,
        command: attrs.command,
        traceback: err.to_string(),
    }
}

/// `website/utils.py:can_cache(no_cache)` tanpa `flags.force_website_cache`.
pub fn can_cache(ctx: &Ctx, no_cache: bool) -> bool {
    let conf = &ctx.site.config;
    if conf.truthy("disable_website_cache") || conf.truthy("developer_mode") {
        return false;
    }
    if web_local(ctx).is_some_and(|l| l.no_cache) {
        return false;
    }
    if !ctx.request.query.is_empty() {
        return false;
    }
    !no_cache
}

/// `utils/__init__.py:strip_html_tags` (`HTML_TAGS_PATTERN = re.compile(r"\<[^>]*\>")`).
pub fn strip_html_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// `website/utils.py:extract_title(source, path)`: komentar `<!-- title: ... -->`, `<h1>`, atau nama dari path.
pub fn extract_title(source: &str, path: &str) -> FrappeResult<String> {
    if source.contains("<!-- title:") || source.contains("<h1>") {
        // Template frappe yang di-port tidak memakai keduanya; template lain tidak sampai ke sini.
        return Err(FrappeError::internal(
            "extract_title: komentar title/<h1> tidak di-port",
        ));
    }
    // os.path.basename(path.rsplit(".")[0].rstrip("/")).replace("_", " ").replace("-", " ").title()
    let head = path.split('.').next().unwrap_or(path).trim_end_matches('/');
    let base = head.rsplit('/').next().unwrap_or(head);
    Ok(py_title(&base.replace(['_', '-'], " ")))
}

/// `str.title()`: huruf pertama setiap rangkaian huruf menjadi kapital, sisanya kecil.
pub fn py_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_cased = false;
    for c in s.chars() {
        if c.is_alphabetic() {
            if prev_cased {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            prev_cased = true;
        } else {
            out.push(c);
            prev_cased = false;
        }
    }
    out
}

/// `MetaTags.set_metatags_from_website_route_meta`: `has_meta_tags(route)` lalu baris `meta_tags` (`Website Meta
/// Tag.get_meta_dict`: `{key: value.replace("\n", " ")}`), menimpa tag bawaan. Route `.js`/`.css` dilewati.
pub async fn website_route_meta(ctx: &mut Ctx, route: &str) -> FrappeResult<Vec<(String, String)>> {
    if route.is_empty() || route.ends_with(".js") || route.ends_with(".css") {
        return Ok(Vec::new());
    }
    let exists = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabWebsite Route Meta` where `name` = ? limit 1",
        &[Value::from(route)],
    )
    .await?;
    if exists.is_empty() {
        return Ok(Vec::new());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `key`, `value` from `tabWebsite Meta Tag` where `parent` = ? and `parenttype` = 'Website Route Meta' and `parentfield` = 'meta_tags' order by `idx`",
        &[Value::from(route)],
    )
    .await?;
    let s = |r: &karat_db::Row, k: &str| match r.get(k) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    };
    Ok(rows
        .iter()
        .map(|r| {
            // `{self.key: ...}`: key None menjadi kunci None, dicetak "None" oleh meta_block.
            let key = s(r, "key").unwrap_or_else(|| "None".into());
            let value = s(r, "value").unwrap_or_default().replace('\n', " ");
            (key, value)
        })
        .collect())
}

/// `MetaTags(path, context).tags` lengkap (dipakai `/login` dan halaman yang di-port).
pub async fn metatags_for(
    ctx: &mut Ctx,
    path: &str,
    context: &Map<String, Json>,
) -> FrappeResult<Map<String, Json>> {
    let mut tags = metatags(context, &ctx.lang);
    for (k, v) in website_route_meta(ctx, path).await? {
        tags.insert(k, Json::String(v));
    }
    Ok(tags.into_iter().collect())
}

/// `utils/user.py:get_fullname_and_avatar(user)` (`frappe.get_cached_value("User", user, [...])`).
async fn fullname_and_avatar(ctx: &mut Ctx, user: &str) -> FrappeResult<(String, Json, Json)> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `first_name`, `last_name`, `user_image`, `name` from `tabUser` where `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    let Some(r) = rows.into_iter().next() else {
        // `first_name, ... = None`.
        return Err(FrappeError::new(
            ExcType::TypeError,
            "cannot unpack non-iterable NoneType object",
        ));
    };
    let s = |k: &str| match r.get(k) {
        Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let fullname = [s("first_name"), s("last_name")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let j = |k: &str| r.get(k).map_or(Json::Null, Value::to_json);
    Ok((fullname, j("user_image"), j("name")))
}

/// `utils/data.py:get_user_info_for_avatar(user_id)`: `{email, image: user_image, name: full_name}`, atau
/// `{email: user_id, image: "", name: user_id}` bila user tidak ada.
pub async fn user_info_for_avatar(ctx: &mut Ctx, user: &str) -> FrappeResult<Json> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `email`, `user_image`, `full_name` from `tabUser` where `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    Ok(match rows.into_iter().next() {
        Some(r) => {
            let j = |k: &str| r.get(k).map_or(Json::Null, Value::to_json);
            json!({"email": j("email"), "image": j("user_image"), "name": j("full_name")})
        }
        None => json!({"email": user, "image": "", "name": user}),
    })
}

/// `frappe.db.get_single_value(doctype, field)` untuk prefetch template (nilai bertipe seperti
/// [`settings::typed`]).
async fn single_value(ctx: &mut Ctx, doctype: &str, field: &str) -> FrappeResult<Json> {
    let doc = karat_db::singles::get(&ctx.site, &mut ctx.db, doctype).await?;
    Ok(settings::typed(&doc, field, &[field]))
}

/// `utils/user.py:is_portal_user()`: Website User yang punya peran salah satu item menu Portal Settings. `True`
/// atau `None`.
async fn is_portal_user(ctx: &mut Ctx) -> FrappeResult<Json> {
    let user_type = karat_auth::session(ctx)
        .and_then(|s| s.data.get("user_type"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `role` from `tabPortal Menu Item` where `parent` = 'Portal Settings' and `parenttype` = 'Portal Settings' and `parentfield` = 'menu' order by `idx`",
        &[],
    )
    .await?;
    let portal_roles: Vec<String> = rows
        .into_iter()
        .filter_map(|r| match r.get("role") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .collect();
    if user_type.as_deref() != Some("Website User") {
        return Ok(Json::Null);
    }
    let user = ctx.user.clone();
    let roles = karat_perm::roles::get_roles(ctx, &user).await?;
    Ok(if roles.iter().any(|r| portal_roles.contains(r)) {
        Json::Bool(true)
    } else {
        Json::Null
    })
}

/// `get_context` modul halaman (`www/<halaman>.py`). Mengembalikan nilai yang di-`update` ke konteks.
async fn module_context(
    ctx: &mut Ctx,
    page: Ported,
    c: &mut Map<String, Json>,
    prefetch: &mut Prefetch,
) -> FrappeResult<()> {
    match page {
        Ported::NotFound => {
            c.insert("http_status_code".into(), json!(404));
        }
        Ported::Logout => {}
        Ported::Error => {
            // `frappe.flags.in_migrate` tidak pernah benar di request HTTP Karat.
            if !c.get("title").is_some_and(truthy) {
                c.insert("title".into(), json!("Server Error"));
            }
            if !c.get("message").is_some_and(truthy) {
                c.insert(
                    "message".into(),
                    json!("There was an error building this page"),
                );
            }
            let traceback = c
                .remove("__karat_traceback")
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let error = if karat_http::response::is_traceback_allowed(ctx) {
                traceback.replace('<', "&lt;").replace('>', "&gt;")
            } else {
                String::new()
            };
            c.insert("error".into(), Json::String(error));
        }
        Ported::Message => {
            let mut m = Map::new();
            let local = web_local(ctx).cloned().unwrap_or_default();
            if let Some(message) = &local.message {
                let header = local.message_title.clone();
                m.insert(
                    "header".into(),
                    header.clone().map_or(Json::Null, Json::String),
                );
                let title = header.as_deref().map(strip_html_tags);
                m.insert("title".into(), title.map_or(Json::Null, Json::String));
                m.insert("message".into(), Json::String(message.clone()));
                if let Some(success) = &local.message_success {
                    m.insert("success".into(), success.clone());
                }
            }
            // `elif frappe.local.form_dict.id`: cache `message_id:<id>` hanya diisi `frappe.redirect_to_message`,
            // yang tidak dipanggil jalur Karat mana pun; cache selalu kosong, jadi cabang itu tidak berbuat apa pun.
            let form = |k: &str| match ctx.form_dict.get(k) {
                Some(Json::String(s)) => Json::String(karat_core::html::clean_html(s)),
                Some(Json::Null) | None => Json::Null,
                Some(other) => other.clone(),
            };
            if !m.get("title").is_some_and(truthy) {
                m.insert("title".into(), form("title"));
            }
            if !m.get("message").is_some_and(truthy) {
                m.insert("message".into(), form("message"));
            }
            for (k, v) in m {
                c.insert(k, v);
            }
        }
        Ported::Me => {
            if ctx.is_guest() {
                return Err(ctx.throw(
                    ExcType::PermissionError,
                    "You need to be logged in to access this page",
                ));
            }
            let user = ctx.user.clone();
            let rows = karat_db::sql(
                &mut ctx.db,
                "select `name`, `full_name` from `tabUser` where `name` = ?",
                &[Value::from(user.as_str())],
            )
            .await?;
            let Some(r) = rows.into_iter().next() else {
                return Err(FrappeError::new(
                    ExcType::DoesNotExistError,
                    format!("User {user} not found"),
                )
                .with_doctype("User"));
            };
            let j = |k: &str| r.get(k).map_or(Json::Null, Value::to_json);
            c.insert(
                "current_user".into(),
                json!({"name": j("name"), "full_name": j("full_name")}),
            );
            c.insert("show_sidebar".into(), json!(false));
            let portal = is_portal_user(ctx).await?;
            c.insert("is_portal_user".into(), portal);
            // Nilai yang dibaca `me.html` lewat `frappe.*` saat render.
            let info = user_info_for_avatar(ctx, &user).await?;
            prefetch.avatars.push((user, info));
            let show = single_value(ctx, "Website Settings", "show_account_deletion_link").await?;
            prefetch.singles.push((
                (
                    "Website Settings".into(),
                    "show_account_deletion_link".into(),
                ),
                show,
            ));
        }
        Ported::UpdatePassword => super::update_password::get_context(ctx, c).await?,
    }
    Ok(())
}

/// Atribut `base_template_map` (`website/router.py:get_base_template`): tanpa hook bernilai None.
fn base_template(ctx: &mut Ctx, hooks: &Hooks) -> FrappeResult<Json> {
    if hooks.get("base_template_map").is_some() {
        // STUB S-WWW-12: hook base_template_map (pola regex app untuk template dasar website).
        return Err(ctx.not_implemented("hook base_template_map"));
    }
    Ok(Json::Null)
}

/// `TemplatePage.render()`: `get_html` lalu `add_csrf_token` dan `build_response`.
pub async fn render(ctx: &mut Ctx, page: TemplatePage) -> FrappeResult<Page> {
    let template_path = page.page.template();
    let www = WwwEnv::for_ctx(ctx).await?;
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let (files, _) = app_files(ctx).await?;

    // init_context.
    let mut c = settings::website_context(ctx, &hooks, &www.manifest, true).await?;
    if let Some(Json::Object(extra)) = ctx.site.config.get("website_context") {
        for (k, v) in extra {
            c.insert(k.clone(), v.clone());
        }
    }
    if let Some(e) = &page.error {
        c.insert("http_status_code".into(), json!(e.http_status_code));
        let opt = |v: &Option<String>| v.clone().map_or(Json::Null, Json::String);
        c.insert("title".into(), opt(&e.title));
        c.insert("message".into(), opt(&e.message));
        c.insert("command".into(), opt(&e.command));
        c.insert(
            "__karat_traceback".into(),
            Json::String(e.traceback.clone()),
        );
    }

    // update_context: set_page_properties.
    let base = match c.get("base_template").filter(|v| truthy(v)) {
        Some(v) => v.clone(),
        None => base_template(ctx, &hooks)?,
    };
    c.insert("base_template".into(), base);
    let name = page.file.as_ref().map_or("", |f| f.name.as_str());
    c.insert("name".into(), json!(name));
    c.insert("path".into(), json!(page.path));
    c.insert("route".into(), json!(page.path));
    c.insert("template".into(), json!(template_path));
    c.insert("build_version".into(), json!(www.manifest.build_version()));
    if page.page.module_no_cache() {
        c.insert("no_cache".into(), json!(1));
    }
    let mut prefetch = Prefetch::default();
    module_context(ctx, page.page, &mut c, &mut prefetch).await?;
    c.insert(
        "developer_mode".into(),
        ctx.site
            .config
            .get("developer_mode")
            .cloned()
            .unwrap_or(Json::Null),
    );
    let mut status = page.http_status_code;
    if let Some(code) = c.get("http_status_code").filter(|v| truthy(v)) {
        status = u16::try_from(karat_core::pystr::cint(code)).unwrap_or(status);
    }
    if page.page == Ported::Error && !c.contains_key("http_status_code") {
        // `/error` dibuka langsung (bukan `ErrorPage`): `http_status_code` tidak ada di konteks dan `jinja.py:
        // get_jenv` memakai `undefined=DebugUndefined`, jadi `error.html` mencetak `{{ http_status_code }}` apa
        // adanya. Hanya variabel ini yang dicetak tanpa nilai di template yang di-port (`env.rs`: undefined lunak).
        c.insert("http_status_code".into(), json!("{{ http_status_code }}"));
    }

    // setup_template_source, load_colocated_files, set_properties_from_source.
    let source = files
        .read_to_string("frappe", &template_path)
        .ok()
        .flatten()
        .ok_or_else(|| FrappeError::internal(format!("template {template_path} tidak ada")))?;
    if let Some(f) = &page.file {
        for (ext, block, key) in [
            ("js", "{% block script %}", "colocated_js"),
            ("css", "{% block style %}", "colocated_css"),
        ] {
            let rel = format!("{}.{ext}", f.basename);
            if files.exists(&f.app, &rel)
                && !source.contains(block)
                && let Ok(Some(content)) = files.read_to_string(&f.app, &rel)
            {
                c.insert(key.into(), Json::String(content));
            }
        }
    }
    if !c.get("title").is_some_and(truthy) {
        c.insert("title".into(), json!(extract_title(&source, &page.path)?));
    }

    // post_process_context: set_user_info (sidebar portal tidak dirender karena show_sidebar palsu).
    let user = ctx.user.clone();
    let (fullname, avatar, name) = fullname_and_avatar(ctx, &user).await?;
    c.insert("fullname".into(), json!(fullname));
    c.insert("user_image".into(), avatar);
    c.insert("user".into(), name);
    if c.get("show_sidebar").is_some_and(truthy) {
        // STUB S-WWW-12: sidebar portal (web_sidebar.html) tidak di-port.
        return Err(ctx.not_implemented("show_sidebar halaman web"));
    }
    let tags = metatags_for(ctx, &page.path, &c).await?;
    c.insert("metatags".into(), Json::Object(tags));
    if !c.get("base_template_path").is_some_and(truthy) {
        let base = hooks
            .strs("base_template")
            .last()
            .map_or("templates/base.html", |s| *s)
            .to_owned();
        c.insert("base_template_path".into(), json!(base));
    }
    if let (Some(prefix), Some(title)) = (
        c.get("title_prefix")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        c.get("title")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    ) && !title.starts_with(&prefix)
    {
        c.insert("title".into(), json!(format!("{prefix} - {title}")));
    }
    if hooks.get("update_website_context").is_some() {
        // STUB S-WWW-05: hook update_website_context.
        return Err(ctx.not_implemented("hook update_website_context"));
    }
    // set_missing_values.
    let local = web_local(ctx).cloned().unwrap_or_default();
    if let Some(extra) = local.context.filter(|m| !m.is_empty()) {
        for (k, v) in extra {
            c.insert(k, v);
        }
    }
    match c.get("url_prefix") {
        None => {
            c.insert("url_prefix".into(), json!(""));
        }
        Some(Json::String(p)) if !p.is_empty() && !p.ends_with('/') => {
            let p = format!("{p}/");
            c.insert("url_prefix".into(), json!(p));
        }
        Some(_) => {}
    }
    c.insert("path".into(), json!(page.path));
    c.insert(
        "pathname".into(),
        local.path.map_or(Json::Null, Json::String),
    );
    c.insert("docs_base_url".into(), json!("/docs"));

    if ctx.lang != "en" {
        // `_()` identitas (registri S-WWW-03, fungsi `_` di env.rs); teks tetap bahasa Inggris.
        tracing::warn!(lang = %ctx.lang, "terjemahan template www belum ada, teks bahasa Inggris");
    }
    let no_cache = c.get("no_cache").is_some_and(truthy);
    let vars = RenderVars::from_ctx(ctx);
    let (html, preload) = www
        .render(&template_path, template_context_with(&vars, &prefetch, &c))
        .map_err(|e| e.into_frappe(ctx))?;
    if html.contains("{index}") || html.contains("{next}") {
        // STUB S-WWW-12: TemplatePage.update_toc (get_toc/get_next_link, daftar isi halaman web).
        return Err(ctx.not_implemented("update_toc"));
    }
    // cache_html: HTML tidak di-cache (DEV-32), header tetap seperti upstream.
    if can_cache(ctx, no_cache) {
        ctx.response_headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(CACHE_HEADERS),
        );
    }
    let html = add_csrf_token(ctx, html);
    let link = preload.link_header(&www.manifest.build_version());
    Ok(Page {
        status: StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
        page_name: page.path,
        mimetype: "text/html".into(),
        body: html,
        link,
        location: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_dari_path() {
        assert_eq!(
            extract_title("{% extends x %}", "logout").unwrap(),
            "Logout"
        );
        assert_eq!(extract_title("", "404").unwrap(), "404");
        assert_eq!(extract_title("", "a/my_page-x").unwrap(), "My Page X");
        assert_eq!(py_title("hello wORLD 2nd"), "Hello World 2Nd");
        assert!(extract_title("<h1>x</h1>", "a").is_err());
    }

    #[test]
    fn strip_html_tags_regex() {
        assert_eq!(strip_html_tags("<b>Not</b> Permitted"), "Not Permitted");
        assert_eq!(strip_html_tags("a < b"), "a < b");
        assert_eq!(strip_html_tags("x<y>z<"), "xz<");
    }

    #[test]
    fn binary_textchars() {
        assert!(!is_binary(b"<html>\n\t\x1b</html>"));
        assert!(is_binary(b"\x89PNG\r\n\x1a\n"));
        assert!(is_binary(b"a\x00b"));
    }

    #[test]
    fn halaman_yang_di_port() {
        assert_eq!(Ported::from_endpoint("me"), Some(Ported::Me));
        assert_eq!(Ported::from_endpoint("profile"), None);
        assert_eq!(Ported::NotFound.template(), "www/404.html");
        assert!(!Ported::NotFound.module_no_cache());
        assert!(Ported::Message.module_no_cache());
    }
}
