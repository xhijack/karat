//! Response envelope and error bodies. Port of `frappe/utils/response.py` (`build_response`, `as_json`, `as_csv`,
//! `as_txt`, `as_raw`, `as_pdf`, `as_binary`, `as_page`, `redirect`, `_make_logs_v1`, `_make_logs_v2`,
//! `report_error`, `is_traceback_allowed`), `frappe/__init__.py:respond_as_web_page`, and `frappe/app.py`
//! (`handle_exception`, `process_response`).
//!
//! Response types other than JSON (M4-D1): the handler sets a [`ResponseType`] through [`set_response_type`]
//! (counterpart of `frappe.response.type = "..."`), then the pipeline builds the response inside the `try` block of
//! `application`, before `sync_database`, like `handler.handle`/`api.handle`, which call `build_response("json")`. The
//! type `page` (`as_page`) is rendered by the website renderer (`WebMatch::Any`) with a [`PageRequest`].

use crate::werkzeug;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::json::orjson_dumps;
use karat_core::messages::server_messages;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json};

/// `NO_CACHE_HEADERS` in `app.py`.
pub const NO_CACHE: &str = "no-store,no-cache,must-revalidate,max-age=0";

/// The API version from the path (`api/__init__.py:get_api_version`).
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

/// `is_traceback_allowed()`: System Settings `allow_error_traceback`, not `flags.disable_traceback`, and the
/// user is a System User. Karat has no `_dev_server`.
pub fn is_traceback_allowed(ctx: &Ctx) -> bool {
    ctx.system_settings.truthy("allow_error_traceback")
        && !ctx.flags.disable_traceback
        && ctx.is_system_user()
}

/// The response holds a long list of rows, directly (`data`, `message`) or one level deeper
/// (`message.result`, `message.values`).
pub(crate) fn has_many_rows(response: &Map<String, Json>) -> bool {
    let long = |v: &Json| v.as_array().is_some_and(|a| a.len() >= MANY_ROWS);
    response
        .values()
        .any(|v| long(v) || v.as_object().is_some_and(|m| m.values().any(long)))
}

/// `build_response("json")` -> `as_json()`: drop an empty `docs`, add the logs, encode with orjson.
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
    // B11 (K-G1-1): encode without a deep copy of the response tree; `frappe.response` is given back intact afterwards
    // (S17 profile: the clone was ±13% of the CPU at point T3).
    let many = has_many_rows(&ctx.response);
    let response = Json::Object(std::mem::take(&mut ctx.response));
    let body = in_place(many, || orjson_dumps(&response));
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

/// STUB S-MISC-05: `_()` for response messages (`msgprint`/`throw`, titles, labels, and options) = identity; the apps'
/// `.mo` catalogues and `tabTranslation` are not read, so languages other than `en` get English text (SPEC: until
/// M7 Desk runs in English). Logged as WARN so that the difference is visible (review finding DOC-5).
fn warn_untranslated(ctx: &Ctx) {
    if !ctx.message_log.is_empty() && ctx.lang != "en" {
        tracing::warn!(
            lang = %ctx.lang,
            "no translation of response messages yet (S-MISC-05), English text"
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
                // DEV-1: no Python traceback; `exc` holds only the exception line.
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
            // `_link_error_with_message_log`: the first message with the same `__frappe_exc_id` moves to the error.
            // An exception without `frappe.throw` (`getattr(exc, "__frappe_exc_id", None)` = None) links the first
            // message that has no id either (`None == None`, docs/m2/api.md 2.4).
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

/// `respond_as_json` in `app.py:handle_exception`.
pub fn respond_as_json(ctx: &Ctx) -> bool {
    let accept = ctx.request.header("accept").unwrap_or("");
    (!accept.is_empty() && (ctx.request.is_ajax() || accept.contains("application/json")))
        || (ctx.request.path.starts_with("/api/") && !accept.starts_with("text"))
}

/// A minimal 501 HTML page for D-4 in the non-JSON branch of `handle_exception` (a D-4 from an endpoint or the website
/// renderer, also a D-4 that occurs while the `ErrorPage`/`message` error page is rendered): the message
/// `Karat M1: <feature>` stays visible (not an upstream page).
pub fn not_implemented_page(err: &FrappeError) -> Response {
    let code = StatusCode::NOT_IMPLEMENTED;
    let mut res = werkzeug::response(code, "Not Implemented", &err.message);
    *res.status_mut() = code;
    res
}

/// `app.py:process_response`: default Cache-Control, `WWW-Authenticate` for 401/403, the handler's custom
/// headers, then flush the cookies (unless Cache-Control is `public`).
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
    // STUB S-HTTP-13: the header `X-Frappe-Request-Id` is never written: `pipeline::before_request` answers with D-4
    // if `monitor` is truthy. CORS: `cors::set_cors_headers` after this function.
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
    // `response.headers.update(frappe.local.response_headers)`: overwrites existing values.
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
// Response types other than JSON (`build_response(response_type)`, M4-D1).

/// A `frappe.response.type` other than `json` with its content (`utils/response.py:build_response`,
/// `response_type_map`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseType {
    /// `type = "csv"` (`as_csv`, e.g. `utils/csvutils.py:build_csv_response`).
    Csv(TextFile),
    /// `type = "txt"` (`as_txt`).
    Txt(TextFile),
    /// `type = "download"` (`as_raw`, e.g. `handler.py:download_file`).
    Download(Download),
    /// `type = "pdf"` (`as_pdf`).
    Pdf(Binary),
    /// `type = "page"` (`as_page`, `frappe.respond_as_web_page`).
    Page(WebPage),
    /// `type = "redirect"` (`werkzeug.utils.redirect(frappe.response.location)`).
    Redirect(Redirect),
    /// `type = "binary"` (`as_binary`).
    Binary(Binary),
    /// A method or endpoint returns a finished `werkzeug.Response` (`handler.handle`/`api.handle`:
    /// `isinstance(data, Response)`), e.g. `download_private_file`.
    Raw(Raw),
}

/// The content of `as_csv`/`as_txt`: `frappe.response["doctype"]` (the file name without extension) and `["result"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile {
    pub doctype: String,
    pub result: String,
}

/// The content of `as_binary`/`as_pdf`: `frappe.response["filename"]` and `["filecontent"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binary {
    pub filename: String,
    pub content: Bytes,
}

/// The content of `as_raw` (`type = "download"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub filename: String,
    pub content: Bytes,
    /// `frappe.response.get("content_type") or mimetypes.guess_type(filename)[0] or "application/unknown"`: computed by
    /// the caller (the Python `mimetypes` table belongs to the code that serves files). `charset=utf-8` is added like
    /// `werkzeug.utils.get_content_type`.
    pub mimetype: String,
    /// `frappe.response.get("display_content_as", "attachment")`.
    pub display_content_as: Option<String>,
}

/// `werkzeug.utils.redirect(location)`: 302 with the HTML body "Redirecting...".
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

/// A finished response (status, headers, body). Not `axum::response::Response` because `ctx.ext` requires `Sync`.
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

/// `frappe.response.type = ...`: set the response type of this request (the last one wins, like a dict key).
pub fn set_response_type(ctx: &mut Ctx, rt: ResponseType) {
    ctx.ext.insert(rt);
}

/// Take the response type set by the handler (called by the pipeline once per request).
pub fn take_response_type(ctx: &mut Ctx) -> Option<ResponseType> {
    ctx.ext.remove::<ResponseType>()
}

/// A render request for the website renderer (`WebMatch::Any`): replaces `frappe.local.request.path` as the
/// argument of `website/serve.py:get_response(path, http_status_code)` (`as_page`), or `ErrorPage(...).render()`
/// from `app.py:handle_exception`. The pipeline puts it in `ctx.ext` before it calls the renderer; the renderer
/// takes it ([`take_page_request`]) and, if there is none, renders the request path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRequest {
    /// `get_response(route, http_status_code)`.
    Route {
        route: String,
        http_status_code: Option<u16>,
    },
    /// `ErrorPage(http_status_code=..., title=..., message=...).render()` (`app.py:handle_exception`, without
    /// `exception`, so without `command`).
    Error {
        http_status_code: u16,
        title: String,
        message: String,
        /// The traceback text for the "Show Error" block (`frappe.get_traceback()`; DEV-1: the exception line).
        traceback: String,
    },
}

pub fn take_page_request(ctx: &mut Ctx) -> Option<PageRequest> {
    ctx.ext.remove::<PageRequest>()
}

/// The `frappe.local` read by the message page (`www/message.py:get_context`) and
/// `BaseTemplatePage.set_missing_values`: `message_title`, `message`, `message_success`, `no_cache`, and
/// `frappe.local.response["context"]`. Filled by [`respond_as_web_page`] and `NotPermittedPage.render`.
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
    /// `frappe.local.path` (set by `path_resolver.py:resolve_path`), read by `set_missing_values` as
    /// `pathname`.
    pub path: Option<String>,
}

/// Change the website `frappe.local` of this request (created if it does not exist yet).
pub fn update_web_local(ctx: &mut Ctx, f: impl FnOnce(&mut WebLocal)) {
    let mut local = ctx.ext.remove::<WebLocal>().unwrap_or_default();
    f(&mut local);
    ctx.ext.insert(local);
}

/// The website `frappe.local` of this request, if it was set.
pub fn web_local(ctx: &Ctx) -> Option<&WebLocal> {
    ctx.ext.get::<WebLocal>()
}

/// The optional arguments of `frappe.respond_as_web_page(title, html, success=None, http_status_code=None,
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

/// `frappe/__init__.py:respond_as_web_page`: fill `frappe.local` and `frappe.response` so that the response is built
/// as a page (`type = "page"`, `route = template`). Does not write a response itself.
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

/// A result of `bytes.decode("unicode-escape", "ignore")` that cannot be ported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedEscape;

/// `s.encode("utf-8").decode("unicode-escape", "ignore")` (CPython `_PyUnicode_DecodeUnicodeEscapeInternal`):
/// bytes >= 0x80 become latin-1 characters (mojibake for non-ASCII names, files.md J12), the escapes `\n`, `\xhh`,
/// `\ooo`, `\uXXXX`, `\UXXXXXXXX` are translated, a broken escape is dropped from the backslash up to, but not
/// including, the first invalid character. `\N{...}` needs the Unicode name database: [`UnsupportedEscape`].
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
            // "\\ at end of string": dropped.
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
                // A broken escape or one outside the Unicode range: dropped (errors="ignore").
                if ok && let Some(ch) = char::from_u32(v) {
                    out.push(ch);
                }
            }
            b'N' => {
                // `\N{name}`: an unknown name is dropped (errors="ignore"); a name that may be valid needs CPython's
                // Unicode name database.
                if b.get(i) != Some(&b'{') {
                    continue;
                }
                let start = i + 1;
                match b[start..].iter().position(|&c| c == b'}') {
                    // Without `}`: an incomplete escape up to the end of the string, the rest is dropped.
                    None => break,
                    // `\N{}`: dropped up to the `}`.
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

/// Failure to build `Content-Disposition`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispositionError {
    /// `\N{name}` with a name that may be valid ([`UnsupportedEscape`]).
    NamedEscape,
    /// `\r`/`\n` in the value: werkzeug `ValueError` (`_str_header_value`).
    Newline,
    /// A character > U+00FF: gunicorn fails to encode the latin-1 header (plain 500).
    NotLatin1,
    /// A byte that `http` rejects (control character): gunicorn rejects the header (plain 500).
    Invalid,
}

/// The value of `response.headers.add("Content-Disposition", kind, filename=filename.encode("utf-8")
/// .decode("unicode-escape", "ignore"))` (`werkzeug.http.dump_options_header`), written by gunicorn as latin-1.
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

/// [`content_disposition_value`] with its failure as the request error.
pub fn content_disposition(ctx: &mut Ctx, kind: &str, filename: &str) -> FrappeResult<HeaderValue> {
    content_disposition_value(kind, filename).map_err(|e| match e {
        // STUB S-HTTP-23: `\N{name}` in a file name (the CPython Unicode name database `unicodedata`).
        DispositionError::NamedEscape => {
            ctx.not_implemented("\\N{...} escape in the Content-Disposition file name")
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
            "Content-Disposition header contains a control character",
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

/// A path that is safe in `Location`, without netloc normalisation: counterpart of `werkzeug.urls.iri_to_uri` for URLs
/// whose host is already lowercase and ASCII (path, query, and fragment are quoted with werkzeug's safe set).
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

/// Build the response for types other than `page` (which needs the website renderer, see the pipeline).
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
                FrappeError::uncaught(ExcType::Exception, format!("invalid Location: {e}"))
            })?;
            res.headers_mut().insert(header::LOCATION, loc);
            res
        }
        ResponseType::Raw(raw) => raw.into_response(),
        ResponseType::Page(_) => {
            // The pipeline renders the page type through the website renderer before it calls this function.
            return Err(FrappeError::internal(
                "build_typed: type page must be rendered by the website renderer",
            ));
        }
    })
}

/// The empty OPTIONS response (`werkzeug.Response()`).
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
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn many_rows_direct_or_one_level_down() {
        let rows = |n: usize| json!(vec![0; n]);
        let many = |v: Json| has_many_rows(v.as_object().unwrap());
        let n = MANY_ROWS;
        for v in [
            json!({"data": rows(n)}),
            json!({"docs": [], "message": {"columns": [], "result": rows(n)}}),
        ] {
            assert!(many(v));
        }
        for v in [
            json!({"data": rows(n - 1)}),
            json!({"message": {"result": rows(n - 1)}}),
            json!({"message": {"a": {"b": rows(n)}}}),
            json!({"message": "pong"}),
        ] {
            assert!(!many(v));
        }
    }

    fn ctx(path: &str) -> Ctx {
        // The lazy pool never connects in this test.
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

    /// `_link_error_with_message_log`: an exception without `__frappe_exc_id` links the first message without an id
    /// (`None == None`, docs/m2/api.md 2.4); messages with an id stay in `messages`.
    #[tokio::test]
    async fn v2_link_none_equals_none() {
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

    /// An error from `frappe.throw` links its own message (same id) and drops `raise_exception`.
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

    /// CPython `bytes.decode("unicode-escape", "ignore")` (values from the oracle, Python 3.14).
    #[test]
    fn unicode_escape_matches_cpython() {
        assert_eq!(unicode_escape_decode("a.csv").unwrap(), "a.csv");
        // Non-ASCII UTF-8 bytes become latin-1 characters (mojibake, files.md J12).
        assert_eq!(unicode_escape_decode("é").unwrap(), "\u{c3}\u{a9}");
        assert_eq!(unicode_escape_decode("a\\tb").unwrap(), "a\tb");
        assert_eq!(
            unicode_escape_decode("\\x41\\u00e9\\U0001F600").unwrap(),
            "Aé\u{1F600}"
        );
        assert_eq!(unicode_escape_decode("\\101\\0").unwrap(), "A\0");
        // A broken escape is dropped from the backslash up to, but not including, the first invalid character.
        assert_eq!(unicode_escape_decode("a\\xZb").unwrap(), "aZb");
        assert_eq!(unicode_escape_decode("a\\u12").unwrap(), "a");
        assert_eq!(unicode_escape_decode("\\U00110000x").unwrap(), "x");
        assert_eq!(unicode_escape_decode("a\\").unwrap(), "a");
        // An unknown escape is kept.
        assert_eq!(unicode_escape_decode("\\q").unwrap(), "\\q");
        // `\N`: without `{` it is dropped, `{}` is dropped up to the `}`, without `}` the rest is dropped, a name: not
        // ported.
        assert_eq!(unicode_escape_decode("a\\Nb").unwrap(), "ab");
        assert_eq!(unicode_escape_decode("a\\N{}b").unwrap(), "a}b");
        assert_eq!(unicode_escape_decode("a\\N{BULLET").unwrap(), "a");
        assert_eq!(
            unicode_escape_decode("a\\N{BULLET}"),
            Err(UnsupportedEscape)
        );
    }

    #[test]
    fn content_disposition_matches_werkzeug() {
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
        // UTF-8 `é` -> two latin-1 characters -> two header bytes.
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

    /// `respond_as_web_page`: the indicator colour (`success` -> green, status > 300 -> red, otherwise blue), the
    /// context keys, `frappe.local`, and the type `page` with route = template.
    #[tokio::test]
    async fn respond_as_web_page_context() {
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
