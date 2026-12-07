//! Amplop respons dan body error. Port `frappe/utils/response.py` (`build_response`, `as_json`,
//! `_make_logs_v1`, `_make_logs_v2`, `report_error`, `is_traceback_allowed`) dan `frappe/app.py`
//! (`handle_exception`, `process_response`).

use crate::werkzeug;
use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use karat_core::json::orjson_dumps;
use karat_core::messages::server_messages;
use karat_core::{Ctx, ExcType, FrappeError};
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
    let body = orjson_dumps(&Json::Object(ctx.response.clone()));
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

/// Halaman error HTML untuk cabang non-JSON `handle_exception` (`ErrorPage`, `handle_session_stopped`).
// STUB S-HTTP-04: halaman `ErrorPage` website belum di-port; body HTML minimal, status sama.
pub fn error_page(status: u16, err: &FrappeError) -> Response {
    let (title, message) = if err.exc == ExcType::SessionStopped {
        (
            "Updating",
            "The system is being updated. Please refresh again after a few moments.",
        )
    } else {
        match status {
            401 => (
                "Session Expired",
                "Your session has expired, please login again to continue.",
            ),
            403 => (
                "Not Permitted",
                "You do not have enough permissions to complete the action",
            ),
            404 => (
                "Not Found",
                "The resource you are looking for is not available",
            ),
            _ => ("Server Error", "Uncaught Exception"),
        }
    };
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut res = werkzeug::response(code, title, message);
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
    // STUB S-HTTP-13: `allow_cors`, `X-Frappe-Request-Id` (`monitor`), `enable_frappe_logger`, dan
    // `read_from_replica` dari config site diabaikan. `rate_limit` (header `X-RateLimit-*` dan 429) tidak pernah
    // sampai ke sini: `pipeline::run` menjawabnya D-4.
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
}
