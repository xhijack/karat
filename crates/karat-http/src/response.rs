//! Amplop respons dan body error. Port `frappe/utils/response.py` (`build_response`, `as_json`, `as_csv`,
//! `as_txt`, `as_raw`, `as_pdf`, `as_binary`, `as_page`, `redirect`, `_make_logs_v1`, `_make_logs_v2`,
//! `report_error`, `is_traceback_allowed`), `frappe/__init__.py:respond_as_web_page`, dan `frappe/app.py`
//! (`handle_exception`, `process_response`).
//!
//! Tipe respons selain JSON (M4-D1): handler memasang [`ResponseType`] lewat [`set_response_type`] (padanan
//! `frappe.response.type = "..."`), lalu pipeline membangun respons di dalam blok `try` `application`, sebelum
//! `sync_database`, seperti `handler.handle`/`api.handle` yang memanggil `build_response("json")`. Tipe `page`
//! (`as_page`) dirender renderer website (`WebMatch::Any`) dengan [`PageRequest`].

use crate::werkzeug;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use karat_core::json::orjson_dumps;
use karat_core::messages::server_messages;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json};

/// `NO_CACHE_HEADERS` di `app.py`.
pub const NO_CACHE: &str = "no-store,no-cache,must-revalidate,max-age=0";

/// Versi API dari path (`api/__init__.py:get_api_version`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiVersion {
    V1,
    V2,
}

pub fn api_version(path: &str) -> ApiVersion {
    if path.starts_with("/api/v2") {
        ApiVersion::V2
    } else {
        ApiVersion::V1
    }
}

/// `is_traceback_allowed()`: System Settings `allow_error_traceback`, bukan `flags.disable_traceback`, dan
/// user System User. Karat tidak punya `_dev_server`.
pub fn is_traceback_allowed(ctx: &Ctx) -> bool {
    ctx.system_settings.truthy("allow_error_traceback")
        && !ctx.flags.disable_traceback
        && ctx.is_system_user()
}

/// `build_response("json")` -> `as_json()`: buang `docs` kosong, tambah log, encode orjson.
pub fn build_json(ctx: &mut Ctx) -> Response {
    if ctx
        .response
        .get("docs")
        .is_some_and(|d| !karat_core::pystr::truthy(d))
    {
        ctx.response.shift_remove("docs");
    }
    match api_version(&ctx.request.path) {
        ApiVersion::V1 => make_logs_v1(ctx),
        ApiVersion::V2 => make_logs_v2(ctx),
    }
    let status = ctx.http_status_code.take().unwrap_or(200);
    // B11 (K-G1-1): encode tanpa salinan dalam seluruh pohon respons; `frappe.response` dikembalikan utuh sesudahnya
    // (profil S17: clone ±13% CPU titik T3).
    let response = Json::Object(std::mem::take(&mut ctx.response));
    let body = orjson_dumps(&response);
    if let Json::Object(m) = response {
        ctx.response = m;
    }
    let mut res = Response::new(Body::from(body));
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    res
}

/// STUB S-MISC-05: `_()` untuk pesan respons (`msgprint`/`throw`, judul, label dan opsi) = identitas; katalog
/// `.mo` app dan `tabTranslation` tidak dibaca, jadi bahasa selain `en` mendapat teks bahasa Inggris (SPEC: sampai
/// M7 Desk jalan dalam bahasa Inggris). Dicatat WARN supaya selisihnya terlihat (temuan review DOC-5).
fn warn_untranslated(ctx: &Ctx) {
    if !ctx.message_log.is_empty() && ctx.lang != "en" {
        tracing::warn!(
            lang = %ctx.lang,
            "terjemahan pesan respons belum ada (S-MISC-05), teks bahasa Inggris"
        );
    }
}

fn make_logs_v1(ctx: &mut Ctx) {
    warn_untranslated(ctx);
    let allowed = is_traceback_allowed(ctx);
    if !ctx.error_log.is_empty() && allowed {
        let exc: Vec<Json> = ctx.error_log.iter().cloned().map(Json::String).collect();
        ctx.response
            .insert("exc".into(), Json::String(orjson_dumps(&Json::Array(exc))));
    }
    if !ctx.message_log.is_empty() {
        let sm = server_messages(&ctx.message_log);
        ctx.response
            .insert("_server_messages".into(), Json::String(sm));
    }
    if !ctx.debug_log.is_empty() && allowed {
        let dbg: Vec<Json> = ctx.debug_log.iter().cloned().map(Json::String).collect();
        ctx.response.insert(
            "_debug_messages".into(),
            Json::String(orjson_dumps(&Json::Array(dbg))),
        );
    }
    if let Some(msg) = ctx.flags.error_message.clone() {
        ctx.response
            .insert("_error_message".into(), Json::String(msg));
    }
}

fn make_logs_v2(ctx: &mut Ctx) {
    warn_untranslated(ctx);
    if !ctx.message_log.is_empty() {
        let msgs: Vec<Json> = ctx.message_log.iter().map(|m| m.to_json()).collect();
        ctx.response.insert("messages".into(), Json::Array(msgs));
    }
    if !ctx.debug_log.is_empty() && is_traceback_allowed(ctx) {
        let dbg: Vec<Json> = ctx
            .debug_log
            .iter()
            .map(|m| {
                let mut o = Map::new();
                o.insert("message".into(), Json::String(m.clone()));
                Json::Object(o)
            })
            .collect();
        ctx.response.insert("debug".into(), Json::Array(dbg));
    }
}

/// `utils/response.py:report_error(status_code)`.
pub fn report_error(ctx: &mut Ctx, err: &FrappeError, status: u16) -> Response {
    let allow_traceback =
        is_traceback_allowed(ctx) && (status != 404 || ctx.site.config.truthy("logging"));
    match api_version(&ctx.request.path) {
        ApiVersion::V1 => {
            if allow_traceback {
                // DEV-1: tanpa traceback Python; `exc` memuat baris exception saja.
                ctx.error_log.push(err.to_string());
                ctx.response
                    .insert("exception".into(), Json::String(err.exception_line()));
            }
            ctx.response
                .insert("exc_type".into(), Json::String(err.exc.name().to_owned()));
        }
        ApiVersion::V2 => {
            let mut error_log = Map::new();
            error_log.insert("type".into(), Json::String(err.exc.name().to_owned()));
            if allow_traceback {
                error_log.insert("exception".into(), Json::String(err.to_string()));
            }
            // `_link_error_with_message_log`: pesan pertama dengan `__frappe_exc_id` sama pindah ke error.
            // Exception tanpa `frappe.throw` (`getattr(exc, "__frappe_exc_id", None)` = None) menautkan pesan
            // pertama yang juga tanpa id (`None == None`, docs/m2/api.md 2.4).
            if let Some(pos) = ctx
                .message_log
                .iter()
                .position(|m| m.exc_id.as_deref() == err.exc_id.as_deref())
            {
                let msg = ctx.message_log.remove(pos);
                if let Json::Object(fields) = msg.to_json() {
                    for (k, v) in fields {
                        error_log.insert(k, v);
                    }
                }
                error_log.shift_remove("raise_exception");
                error_log.shift_remove("__frappe_exc_id");
            }
            ctx.response
                .insert("errors".into(), Json::Array(vec![Json::Object(error_log)]));
        }
    }
    let mut res = build_json(ctx);
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    res
}

/// `respond_as_json` di `app.py:handle_exception`.
pub fn respond_as_json(ctx: &Ctx) -> bool {
    let accept = ctx.request.header("accept").unwrap_or("");
    (!accept.is_empty() && (ctx.request.is_ajax() || accept.contains("application/json")))
        || (ctx.request.path.starts_with("/api/") && !accept.starts_with("text"))
}

/// Halaman HTML minimal 501 untuk D-4 di cabang non-JSON `handle_exception` (D-4 dari endpoint atau renderer
/// website, juga D-4 yang terjadi saat merender halaman error `ErrorPage`/`message`): pesan `Karat M1: <fitur>`
/// tetap terlihat (bukan halaman upstream).
pub fn not_implemented_page(err: &FrappeError) -> Response {
    let code = StatusCode::NOT_IMPLEMENTED;
    let mut res = werkzeug::response(code, "Not Implemented", &err.message);
    *res.status_mut() = code;
    res
}

/// `app.py:process_response`: Cache-Control default, `WWW-Authenticate` untuk 401/403, header kustom
/// handler, lalu flush cookie (kecuali Cache-Control `public`).
pub fn process_response(
    ctx: Option<&Ctx>,
    res: &mut Response,
    oauth_resource_metadata: bool,
    now_utc: time::OffsetDateTime,
) {
    let headers = res.headers_mut();
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
    }
    let Some(ctx) = ctx else {
        return;
    };
    // `response.headers.update(frappe.local.rate_limiter.headers())` (`conf.rate_limit`, M5 S8).
    if let Some(limiter) = ctx.ext.get::<crate::rate_limiter::RateLimiter>() {
        for (name, value) in limiter.headers(now_utc) {
            res.headers_mut().insert(name, value);
        }
    }
    // STUB S-HTTP-13: header `X-Frappe-Request-Id` tidak pernah ditulis: `pipeline::before_request` menjawab D-4
    // bila `monitor` truthy. CORS: `cors::set_cors_headers` sesudah fungsi ini.
    let status = res.status().as_u16();
    if (status == 401 || status == 403)
        && oauth_resource_metadata
        && let Some(netloc) = ctx.request.netloc()
        && let Ok(v) = HeaderValue::from_str(&format!(
            "Bearer resource_metadata=\"{}://{netloc}/.well-known/oauth-protected-resource\"",
            ctx.request.scheme
        ))
    {
        res.headers_mut()
            .insert(HeaderName::from_static("www-authenticate"), v);
    }
    // `response.headers.update(frappe.local.response_headers)`: menimpa nilai yang sudah ada.
    for name in ctx.response_headers.keys() {
        let values: Vec<HeaderValue> = ctx.response_headers.get_all(name).iter().cloned().collect();
        res.headers_mut().remove(name);
        for v in values {
            res.headers_mut().append(name.clone(), v);
        }
    }
    let public = res
        .headers()
        .get_all(header::CACHE_CONTROL)
        .iter()
        .any(|v| v.to_str().is_ok_and(|s| s.contains("public")));
    if !public {
        for cookie in ctx.cookies.header_values(now_utc) {
            if let Ok(v) = HeaderValue::from_str(&cookie) {
                res.headers_mut().append(header::SET_COOKIE, v);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Tipe respons selain JSON (`build_response(response_type)`, M4-D1).

/// `frappe.response.type` selain `json` beserta isinya (`utils/response.py:build_response`, `response_type_map`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseType {
    /// `type = "csv"` (`as_csv`, mis. `utils/csvutils.py:build_csv_response`).
    Csv(TextFile),
    /// `type = "txt"` (`as_txt`).
    Txt(TextFile),
    /// `type = "download"` (`as_raw`, mis. `handler.py:download_file`).
    Download(Download),
    /// `type = "pdf"` (`as_pdf`).
    Pdf(Binary),
    /// `type = "page"` (`as_page`, `frappe.respond_as_web_page`).
    Page(WebPage),
    /// `type = "redirect"` (`werkzeug.utils.redirect(frappe.response.location)`).
    Redirect(Redirect),
    /// `type = "binary"` (`as_binary`).
    Binary(Binary),
    /// Method atau endpoint mengembalikan `werkzeug.Response` jadi (`handler.handle`/`api.handle`:
    /// `isinstance(data, Response)`), mis. `download_private_file`.
    Raw(Raw),
}

/// Isi `as_csv`/`as_txt`: `frappe.response["doctype"]` (nama berkas tanpa ekstensi) dan `["result"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile {
    pub doctype: String,
    pub result: String,
}

/// Isi `as_binary`/`as_pdf`: `frappe.response["filename"]` dan `["filecontent"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binary {
    pub filename: String,
    pub content: Bytes,
}

/// Isi `as_raw` (`type = "download"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub filename: String,
    pub content: Bytes,
    /// `frappe.response.get("content_type") or mimetypes.guess_type(filename)[0] or "application/unknown"`:
    /// dihitung pemanggil (tabel `mimetypes` Python milik penyaji berkas). `charset=utf-8` ditambahkan seperti
    /// `werkzeug.utils.get_content_type`.
    pub mimetype: String,
    /// `frappe.response.get("display_content_as", "attachment")`.
    pub display_content_as: Option<String>,
}

/// `werkzeug.utils.redirect(location)`: 302 dengan body HTML "Redirecting...".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub location: String,
}

/// `as_page`: `frappe.website.serve.get_response(frappe.response["route"],
/// http_status_code=frappe.response.get("http_status_code"))`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPage {
    pub route: String,
    pub http_status_code: Option<u16>,
}

/// Respons jadi (status, header, body). Bukan `axum::response::Response` karena `ctx.ext` mensyaratkan `Sync`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raw {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Raw {
    pub fn into_response(self) -> Response {
        let mut res = Response::new(Body::from(self.body));
        *res.status_mut() = self.status;
        *res.headers_mut() = self.headers;
        res
    }
}

/// `frappe.response.type = ...`: pasang tipe respons request ini (yang terakhir menang, seperti key dict).
pub fn set_response_type(ctx: &mut Ctx, rt: ResponseType) {
    ctx.ext.insert(rt);
}

/// Ambil tipe respons yang dipasang handler (dipanggil pipeline sekali per request).
pub fn take_response_type(ctx: &mut Ctx) -> Option<ResponseType> {
    ctx.ext.remove::<ResponseType>()
}

/// Permintaan render untuk renderer website (`WebMatch::Any`): pengganti `frappe.local.request.path` sebagai
/// argumen `website/serve.py:get_response(path, http_status_code)` (`as_page`), atau `ErrorPage(...).render()`
/// dari `app.py:handle_exception`. Dipasang pipeline di `ctx.ext` sebelum memanggil renderer; renderer
/// mengambilnya ([`take_page_request`]) dan, bila tidak ada, merender path request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRequest {
    /// `get_response(route, http_status_code)`.
    Route {
        route: String,
        http_status_code: Option<u16>,
    },
    /// `ErrorPage(http_status_code=..., title=..., message=...).render()` (`app.py:handle_exception`, tanpa
    /// `exception`, jadi tanpa `command`).
    Error {
        http_status_code: u16,
        title: String,
        message: String,
        /// Teks traceback untuk blok "Show Error" (`frappe.get_traceback()`; DEV-1: baris exception).
        traceback: String,
    },
}

pub fn take_page_request(ctx: &mut Ctx) -> Option<PageRequest> {
    ctx.ext.remove::<PageRequest>()
}

/// `frappe.local` yang dibaca halaman pesan (`www/message.py:get_context`) dan
/// `BaseTemplatePage.set_missing_values`: `message_title`, `message`, `message_success`, `no_cache`, dan
/// `frappe.local.response["context"]`. Diisi [`respond_as_web_page`] dan `NotPermittedPage.render`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WebLocal {
    /// `frappe.local.message_title`.
    pub message_title: Option<String>,
    /// `frappe.local.message` (`hasattr(frappe.local, "message")`).
    pub message: Option<String>,
    /// `frappe.local.message_success`.
    pub message_success: Option<Json>,
    /// `frappe.local.no_cache`.
    pub no_cache: bool,
    /// `frappe.local.response["context"]`.
    pub context: Option<Map<String, Json>>,
    /// `frappe.local.path` (diisi `path_resolver.py:resolve_path`), dibaca `set_missing_values` sebagai
    /// `pathname`.
    pub path: Option<String>,
}

/// Ubah `frappe.local` website request ini (dibuat bila belum ada).
pub fn update_web_local(ctx: &mut Ctx, f: impl FnOnce(&mut WebLocal)) {
    let mut local = ctx.ext.remove::<WebLocal>().unwrap_or_default();
    f(&mut local);
    ctx.ext.insert(local);
}

/// `frappe.local` website request ini, bila sudah diisi.
pub fn web_local(ctx: &Ctx) -> Option<&WebLocal> {
    ctx.ext.get::<WebLocal>()
}

/// Argumen opsional `frappe.respond_as_web_page(title, html, success=None, http_status_code=None,
/// context=None, indicator_color=None, primary_action="/", primary_label=None, fullpage=False, width=None,
/// template="message")`.
#[derive(Debug, Clone, PartialEq)]
pub struct WebPageOpts {
    pub success: Option<bool>,
    pub http_status_code: Option<u16>,
    pub context: Option<Map<String, Json>>,
    pub indicator_color: Option<String>,
    pub primary_action: Option<String>,
    pub primary_label: Option<String>,
    pub fullpage: bool,
    pub width: Option<Json>,
    pub template: String,
}

impl Default for WebPageOpts {
    fn default() -> Self {
        Self {
            success: None,
            http_status_code: None,
            context: None,
            indicator_color: None,
            primary_action: Some("/".into()),
            primary_label: None,
            fullpage: false,
            width: None,
            template: "message".into(),
        }
    }
}

/// `frappe/__init__.py:respond_as_web_page`: isi `frappe.local` dan `frappe.response` supaya respons dibangun
/// sebagai halaman (`type = "page"`, `route = template`). Tidak menulis respons sendiri.
pub fn respond_as_web_page(ctx: &mut Ctx, title: &str, html: &str, opts: WebPageOpts) {
    let indicator_color = opts.indicator_color.clone().unwrap_or_else(|| {
        if opts.success.unwrap_or(false) {
            "green".into()
        } else if opts.http_status_code.is_some_and(|s| s > 300) {
            "red".into()
        } else {
            "blue".into()
        }
    });
    let mut context = opts.context.clone().unwrap_or_default();
    context.insert("indicator_color".into(), Json::String(indicator_color));
    context.insert(
        "primary_label".into(),
        opts.primary_label.clone().map_or(Json::Null, Json::String),
    );
    context.insert(
        "primary_action".into(),
        opts.primary_action.clone().map_or(Json::Null, Json::String),
    );
    context.insert(
        "error_code".into(),
        opts.http_status_code.map_or(Json::Null, Json::from),
    );
    context.insert("fullpage".into(), Json::Bool(opts.fullpage));
    if let Some(w) = opts.width.clone().filter(karat_core::pystr::truthy) {
        context.insert("card_width".into(), w);
    }
    update_web_local(ctx, |local| {
        local.message_title = Some(title.to_owned());
        local.message = Some(html.to_owned());
        local.no_cache = true;
        local.context = Some(context);
    });
    set_response_type(
        ctx,
        ResponseType::Page(WebPage {
            route: opts.template,
            http_status_code: opts.http_status_code,
        }),
    );
}

/// `werkzeug.utils.get_content_type(mimetype, "utf-8")`.
pub fn content_type_for(mimetype: &str) -> String {
    const CHARSET_MIMETYPES: [&str; 6] = [
        "application/ecmascript",
        "application/javascript",
        "application/sql",
        "application/xml",
        "application/xml-dtd",
        "application/xml-external-parsed-entity",
    ];
    if mimetype.starts_with("text/")
        || CHARSET_MIMETYPES.contains(&mimetype)
        || mimetype.ends_with("+xml")
    {
        format!("{mimetype}; charset=utf-8")
    } else {
        mimetype.to_owned()
    }
}

/// `werkzeug.http.quote_header_value(value)` (3.1, `allow_token=True`).
pub fn quote_header_value(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".into();
    }
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    if value.chars().all(token) {
        return value.to_owned();
    }
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Hasil `bytes.decode("unicode-escape", "ignore")` yang tidak bisa di-port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedEscape;

/// `s.encode("utf-8").decode("unicode-escape", "ignore")` (CPython `_PyUnicode_DecodeUnicodeEscapeInternal`):
/// byte >= 0x80 menjadi karakter latin-1 (mojibake untuk nama non-ASCII, files.md J12), escape `\n`, `\xhh`,
/// `\ooo`, `\uXXXX`, `\UXXXXXXXX` diterjemahkan, escape rusak dibuang mulai backslash sampai sebelum karakter
/// pertama yang tidak sah. `\N{...}` butuh basis data nama Unicode: [`UnsupportedEscape`].
pub fn unicode_escape_decode(s: &str) -> Result<String, UnsupportedEscape> {
    let b = s.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c != b'\\' {
            out.push(char::from(c));
            i += 1;
            continue;
        }
        i += 1;
        let Some(&e) = b.get(i) else {
            // "\\ at end of string": dibuang.
            break;
        };
        i += 1;
        match e {
            b'\n' => {}
            b'\\' => out.push('\\'),
            b'\'' => out.push('\''),
            b'"' => out.push('"'),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b't' => out.push('\t'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b'v' => out.push('\u{b}'),
            b'a' => out.push('\u{7}'),
            b'0'..=b'7' => {
                let mut v = u32::from(e - b'0');
                for _ in 0..2 {
                    match b.get(i) {
                        Some(&d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            i += 1;
                        }
                        _ => break,
                    }
                }
                if let Some(ch) = char::from_u32(v) {
                    out.push(ch);
                }
            }
            b'x' | b'u' | b'U' => {
                let count = match e {
                    b'x' => 2,
                    b'u' => 4,
                    _ => 8,
                };
                let mut v: u32 = 0;
                let mut ok = true;
                for _ in 0..count {
                    match b.get(i).and_then(|d| char::from(*d).to_digit(16)) {
                        Some(d) => {
                            v = v.wrapping_mul(16).wrapping_add(d);
                            i += 1;
                        }
                        None => {
                            ok = false;
                            break;
                        }
                    }
                }
                // Escape rusak atau di luar rentang Unicode: dibuang (errors="ignore").
                if ok && let Some(ch) = char::from_u32(v) {
                    out.push(ch);
                }
            }
            b'N' => {
                // `\N{name}`: nama tak dikenal dibuang (errors="ignore"); nama yang mungkin sah butuh basis data
                // nama Unicode CPython.
                if b.get(i) != Some(&b'{') {
                    continue;
                }
                let start = i + 1;
                match b[start..].iter().position(|&c| c == b'}') {
                    // Tanpa `}`: escape tidak lengkap sampai akhir string, sisanya dibuang.
                    None => break,
                    // `\N{}`: dibuang sampai sebelum `}`.
                    Some(0) => i = start,
                    Some(_) => return Err(UnsupportedEscape),
                }
            }
            other => {
                out.push('\\');
                out.push(char::from(other));
            }
        }
    }
    Ok(out)
}

/// Kegagalan membangun `Content-Disposition`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispositionError {
    /// `\N{name}` dengan nama yang mungkin sah ([`UnsupportedEscape`]).
    NamedEscape,
    /// `\r`/`\n` di nilai: `ValueError` werkzeug (`_str_header_value`).
    Newline,
    /// Karakter > U+00FF: gunicorn gagal meng-encode header latin-1 (500 polos).
    NotLatin1,
    /// Byte yang ditolak `http` (karakter kontrol): gunicorn menolak header (500 polos).
    Invalid,
}

/// Nilai `response.headers.add("Content-Disposition", kind, filename=filename.encode("utf-8")
/// .decode("unicode-escape", "ignore"))` (`werkzeug.http.dump_options_header`), ditulis gunicorn sebagai latin-1.
pub fn content_disposition_value(
    kind: &str,
    filename: &str,
) -> Result<HeaderValue, DispositionError> {
    let decoded = unicode_escape_decode(filename)
        .map_err(|UnsupportedEscape| DispositionError::NamedEscape)?;
    let value = format!("{kind}; filename={}", quote_header_value(&decoded));
    if value.contains(['\r', '\n']) {
        return Err(DispositionError::Newline);
    }
    let bytes = value
        .chars()
        .map(|ch| u8::try_from(u32::from(ch)))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| DispositionError::NotLatin1)?;
    HeaderValue::from_bytes(&bytes).map_err(|_| DispositionError::Invalid)
}

/// [`content_disposition_value`] dengan kegagalan sebagai error request.
pub fn content_disposition(ctx: &mut Ctx, kind: &str, filename: &str) -> FrappeResult<HeaderValue> {
    content_disposition_value(kind, filename).map_err(|e| match e {
        // STUB S-HTTP-23: `\N{name}` di nama berkas (basis data nama Unicode CPython `unicodedata`).
        DispositionError::NamedEscape => {
            ctx.not_implemented("escape \\N{...} di nama berkas Content-Disposition")
        }
        DispositionError::Newline => FrappeError::new(
            ExcType::ValueError,
            "Header values must not contain newline characters.",
        ),
        DispositionError::NotLatin1 => FrappeError::uncaught(
            ExcType::Exception,
            "'latin-1' codec can't encode character in header Content-Disposition",
        ),
        DispositionError::Invalid => FrappeError::uncaught(
            ExcType::Exception,
            "header Content-Disposition memuat karakter kontrol",
        ),
    })
}

fn file_response(mimetype: &str, disposition: HeaderValue, content: Bytes) -> Response {
    let mut res = Response::new(Body::from(content));
    if let Ok(ct) = HeaderValue::from_str(&content_type_for(mimetype)) {
        res.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    res.headers_mut()
        .insert(header::CONTENT_DISPOSITION, disposition);
    res
}

/// Path yang aman di `Location` tanpa normalisasi netloc: padanan `werkzeug.urls.iri_to_uri` untuk URL yang
/// host-nya sudah huruf kecil dan ASCII (path, query, dan fragment di-quote dengan himpunan aman werkzeug).
pub fn location_uri(location: &str) -> String {
    fn quote(s: &str, safe: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            let c = char::from(b);
            if b.is_ascii_alphanumeric()
                || matches!(c, '_' | '.' | '-' | '~')
                || (b.is_ascii() && safe.contains(c))
            {
                out.push(c);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }
    let (rest, fragment) = match location.split_once('#') {
        Some((r, f)) => (r, Some(f)),
        None => (location, None),
    };
    let (path, query) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    let mut out = quote(path, "%!$&'()*+,/:;=@");
    if let Some(q) = query {
        out.push('?');
        out.push_str(&quote(q, "%!$&'()*+,/:;=?@"));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(&quote(f, "%!#$&'()*+,/:;=?@"));
    }
    out
}

/// Bangun respons untuk tipe selain `page` (yang butuh renderer website, lihat pipeline).
pub fn build_typed(ctx: &mut Ctx, rt: ResponseType) -> FrappeResult<Response> {
    Ok(match rt {
        ResponseType::Csv(f) => {
            let cd = content_disposition(ctx, "attachment", &format!("{}.csv", f.doctype))?;
            file_response("text/csv", cd, Bytes::from(f.result))
        }
        ResponseType::Txt(f) => {
            let cd = content_disposition(ctx, "attachment", &format!("{}.txt", f.doctype))?;
            file_response("text", cd, Bytes::from(f.result))
        }
        ResponseType::Download(d) => {
            let kind = d.display_content_as.as_deref().unwrap_or("attachment");
            let cd = content_disposition(ctx, kind, &d.filename)?;
            file_response(&d.mimetype, cd, d.content)
        }
        ResponseType::Pdf(b) => {
            let cd = content_disposition(ctx, "inline", &b.filename)?;
            file_response("application/pdf", cd, b.content)
        }
        ResponseType::Binary(b) => {
            let cd = content_disposition(ctx, "attachment", &b.filename)?;
            file_response("application/octet-stream", cd, b.content)
        }
        ResponseType::Redirect(r) => {
            let html = werkzeug::escape(&r.location);
            let body = format!(
                "<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>\n<h1>Redirecting...</h1>\n<p>You should be redirected automatically to the target URL: <a href=\"{html}\">{html}</a>. If not, click the link.\n"
            );
            let mut res = Response::new(Body::from(body));
            *res.status_mut() = StatusCode::FOUND;
            res.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            let loc = HeaderValue::from_str(&location_uri(&r.location)).map_err(|e| {
                FrappeError::uncaught(ExcType::Exception, format!("Location tidak sah: {e}"))
            })?;
            res.headers_mut().insert(header::LOCATION, loc);
            res
        }
        ResponseType::Raw(raw) => raw.into_response(),
        ResponseType::Page(_) => {
            // Pipeline merender tipe page lewat renderer website sebelum memanggil fungsi ini.
            return Err(FrappeError::internal(
                "build_typed: tipe page harus dirender renderer website",
            ));
        }
    })
}

/// Respons kosong OPTIONS (`werkzeug.Response()`).
pub fn options_response() -> Response {
    let mut res = Response::new(Body::empty());
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    res
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::{MsgPrint, RequestHead};
    use std::sync::Arc;

    fn ctx(path: &str) -> Ctx {
        // Pool lazy tidak pernah tersambung dalam uji ini.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        Ctx::new(
            site,
            RequestHead::for_test("GET", path, &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        )
    }

    async fn body(res: Response) -> Json {
        let bytes = http_body_util::BodyExt::collect(res.into_body())
            .await
            .unwrap()
            .to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// `_link_error_with_message_log`: exception tanpa `__frappe_exc_id` menautkan pesan pertama tanpa id
    /// (`None == None`, docs/m2/api.md 2.4); pesan ber-id tetap di `messages`.
    #[tokio::test]
    async fn v2_link_none_sama_dengan_none() {
        let mut c = ctx("/api/v2/document/Nope");
        c.message_log.push(
            MsgPrint::new("thrown")
                .raise(ExcType::ValidationError)
                .build(),
        );
        c.message_log
            .push(MsgPrint::new("does not have doctype access").build());
        let err = FrappeError::new(ExcType::PermissionError, "");
        let b = body(report_error(&mut c, &err, 403)).await;
        assert_eq!(b["errors"][0]["type"], "PermissionError");
        assert_eq!(b["errors"][0]["message"], "does not have doctype access");
        assert_eq!(b["messages"].as_array().map(Vec::len), Some(1));
        assert_eq!(b["messages"][0]["message"], "thrown");
    }

    /// Error dari `frappe.throw` menautkan pesannya sendiri (id sama) dan membuang `raise_exception`.
    #[tokio::test]
    async fn v2_link_exc_id() {
        let mut c = ctx("/api/v2/method/nope");
        let inner = c.throw(ExcType::AppNotInstalledError, "App nope is not installed");
        let outer = c.throw(
            ExcType::ValidationError,
            format!("Failed to get method nope with {}", inner.message),
        );
        let b = body(report_error(&mut c, &outer, 417)).await;
        assert_eq!(
            b["errors"][0]["message"],
            "Failed to get method nope with App nope is not installed"
        );
        assert!(b["errors"][0].get("raise_exception").is_none());
        assert!(b["errors"][0].get("__frappe_exc_id").is_none());
        assert_eq!(b["messages"][0]["message"], "App nope is not installed");
        assert_eq!(b["messages"][0]["raise_exception"], 1);
    }

    /// `bytes.decode("unicode-escape", "ignore")` CPython (nilai dari oracle, Python 3.14).
    #[test]
    fn unicode_escape_seperti_cpython() {
        assert_eq!(unicode_escape_decode("a.csv").unwrap(), "a.csv");
        // Byte UTF-8 non-ASCII menjadi karakter latin-1 (mojibake, files.md J12).
        assert_eq!(unicode_escape_decode("é").unwrap(), "\u{c3}\u{a9}");
        assert_eq!(unicode_escape_decode("a\\tb").unwrap(), "a\tb");
        assert_eq!(
            unicode_escape_decode("\\x41\\u00e9\\U0001F600").unwrap(),
            "Aé\u{1F600}"
        );
        assert_eq!(unicode_escape_decode("\\101\\0").unwrap(), "A\0");
        // Escape rusak dibuang mulai backslash sampai sebelum karakter pertama yang tidak sah.
        assert_eq!(unicode_escape_decode("a\\xZb").unwrap(), "aZb");
        assert_eq!(unicode_escape_decode("a\\u12").unwrap(), "a");
        assert_eq!(unicode_escape_decode("\\U00110000x").unwrap(), "x");
        assert_eq!(unicode_escape_decode("a\\").unwrap(), "a");
        // Escape tak dikenal dipertahankan.
        assert_eq!(unicode_escape_decode("\\q").unwrap(), "\\q");
        // `\N`: tanpa `{` dibuang, `{}` dibuang sampai sebelum `}`, tanpa `}` sisanya dibuang, nama: tidak di-port.
        assert_eq!(unicode_escape_decode("a\\Nb").unwrap(), "ab");
        assert_eq!(unicode_escape_decode("a\\N{}b").unwrap(), "a}b");
        assert_eq!(unicode_escape_decode("a\\N{BULLET").unwrap(), "a");
        assert_eq!(
            unicode_escape_decode("a\\N{BULLET}"),
            Err(UnsupportedEscape)
        );
    }

    #[test]
    fn content_disposition_seperti_werkzeug() {
        let v = |k: &str, f: &str| content_disposition_value(k, f).map(|h| h.as_bytes().to_vec());
        assert_eq!(
            v("attachment", "Report.csv").unwrap(),
            b"attachment; filename=Report.csv"
        );
        assert_eq!(
            v("attachment", "KT Simple.csv").unwrap(),
            b"attachment; filename=\"KT Simple.csv\""
        );
        assert_eq!(v("inline", "").unwrap(), b"inline; filename=\"\"");
        assert_eq!(
            v("attachment", "a\"b\\\\c").unwrap(),
            b"attachment; filename=\"a\\\"b\\\\c\""
        );
        // `é` UTF-8 -> dua karakter latin-1 -> dua byte header.
        assert_eq!(
            v("attachment", "é.txt").unwrap(),
            b"attachment; filename=\"\xc3\xa9.txt\""
        );
        assert_eq!(v("attachment", "a\\nb"), Err(DispositionError::Newline));
        assert_eq!(v("attachment", "\\u0100"), Err(DispositionError::NotLatin1));
        assert_eq!(v("attachment", "a\\x01"), Err(DispositionError::Invalid));
        assert_eq!(
            v("attachment", "\\N{BULLET}"),
            Err(DispositionError::NamedEscape)
        );
    }

    #[test]
    fn quote_header_value_token() {
        assert_eq!(quote_header_value("abc.csv"), "abc.csv");
        assert_eq!(quote_header_value("a b"), "\"a b\"");
        assert_eq!(quote_header_value(""), "\"\"");
        assert_eq!(quote_header_value("a;b"), "\"a;b\"");
    }

    #[test]
    fn content_type_charset() {
        assert_eq!(content_type_for("text/csv"), "text/csv; charset=utf-8");
        assert_eq!(content_type_for("text"), "text");
        assert_eq!(content_type_for("application/json"), "application/json");
        assert_eq!(
            content_type_for("application/javascript"),
            "application/javascript; charset=utf-8"
        );
        assert_eq!(
            content_type_for("image/svg+xml"),
            "image/svg+xml; charset=utf-8"
        );
        assert_eq!(content_type_for("application/pdf"), "application/pdf");
    }

    /// `respond_as_web_page`: warna indikator (`success` -> green, status > 300 -> red, selain itu blue), kunci
    /// konteks, `frappe.local`, dan tipe `page` dengan route = template.
    #[tokio::test]
    async fn respond_as_web_page_konteks() {
        let mut c = ctx("/api/method/web_logout");
        respond_as_web_page(
            &mut c,
            "Logged Out",
            "You have been successfully logged out",
            WebPageOpts {
                indicator_color: Some("green".into()),
                ..WebPageOpts::default()
            },
        );
        let local = web_local(&c).cloned().unwrap();
        assert_eq!(local.message_title.as_deref(), Some("Logged Out"));
        assert!(local.no_cache);
        let cx = local.context.unwrap();
        assert_eq!(cx["indicator_color"], "green");
        assert_eq!(cx["primary_action"], "/");
        assert_eq!(cx["primary_label"], Json::Null);
        assert_eq!(cx["error_code"], Json::Null);
        assert_eq!(cx["fullpage"], false);
        assert!(!cx.contains_key("card_width"));
        assert_eq!(
            take_response_type(&mut c),
            Some(ResponseType::Page(WebPage {
                route: "message".into(),
                http_status_code: None
            }))
        );

        let color = |success: Option<bool>, status: Option<u16>| {
            let mut c = ctx("/");
            respond_as_web_page(
                &mut c,
                "t",
                "m",
                WebPageOpts {
                    success,
                    http_status_code: status,
                    width: Some(Json::from(0)),
                    ..WebPageOpts::default()
                },
            );
            let cx = web_local(&c).cloned().unwrap().context.unwrap();
            assert!(!cx.contains_key("card_width"));
            cx["indicator_color"].clone()
        };
        assert_eq!(color(Some(true), Some(404)), "green");
        assert_eq!(color(None, Some(404)), "red");
        assert_eq!(color(None, Some(300)), "blue");
        assert_eq!(color(Some(false), None), "blue");
    }

    #[tokio::test]
    async fn redirect_werkzeug() {
        let mut c = ctx("/api/method/x");
        let res = build_typed(
            &mut c,
            ResponseType::Redirect(Redirect {
                location: "/desk?a=b c&x=<y>".into(),
            }),
        )
        .unwrap();
        assert_eq!(res.status(), StatusCode::FOUND);
        assert_eq!(res.headers()["location"], "/desk?a=b%20c&x=%3Cy%3E");
        let body = http_body_util::BodyExt::collect(res.into_body())
            .await
            .unwrap()
            .to_bytes();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains("<a href=\"/desk?a=b c&amp;x=&lt;y&gt;\">"));
    }

    #[test]
    fn location_uri_path_query_fragment() {
        assert_eq!(location_uri("/app/kt simple"), "/app/kt%20simple");
        assert_eq!(location_uri("/a?b=%20&c=d#e f"), "/a?b=%20&c=d#e%20f");
        assert_eq!(location_uri("http://h/é"), "http://h/%C3%A9");
    }
}
