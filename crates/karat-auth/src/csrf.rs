//! CSRF (FR-AUTH-1): port `auth.py:HTTPRequest.validate_csrf_token`, `is_allowed_referrer`, dan
//! `sessions.py:get_csrf_token`/`generate_csrf_token`.
//!
//! Token disimpan di `sessiondata.csrf_token` dan dibuat malas oleh halaman `/desk` (tahap www/boot memanggil
//! [`get_or_create_csrf_token`]). Sesi tanpa token (Guest, atau login yang belum membuka `/desk`) tidak
//! diperiksa. Hanya `POST`, `PUT`, `DELETE`, `PATCH` yang diperiksa; `QUERY` aman.

use crate::session::{self, Session};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::pipeline::UNSAFE_HTTP_METHODS;
use serde_json::Value as Json;

/// `HTTPRequest.validate_csrf_token`. Gagal: `flags.disable_traceback`, lalu `throw("Invalid Request",
/// CSRFTokenError)` (400).
pub fn validate_csrf_token(ctx: &mut Ctx) -> FrappeResult<()> {
    if !UNSAFE_HTTP_METHODS.contains(&ctx.request.method.as_str()) {
        return Ok(());
    }
    if ctx.site.config.truthy("ignore_csrf") {
        return Ok(());
    }
    let Some(saved) = ctx
        .ext
        .get::<Session>()
        .and_then(|s| s.data.get("csrf_token"))
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
    else {
        return Ok(());
    };
    // `get_request_header(...) or form_dict.pop("csrf_token", None)`: pop hanya bila header kosong.
    let token = match ctx
        .request
        .header("x-frappe-csrf-token")
        .filter(|h| !h.is_empty())
    {
        Some(h) => Some(Json::String(h.to_owned())),
        None => ctx.form_dict.shift_remove("csrf_token"),
    };
    if token.as_ref() == Some(&saved) {
        return Ok(());
    }
    if is_allowed_referrer(ctx) {
        return Ok(());
    }
    ctx.flags.disable_traceback = true;
    Err(ctx.throw(ExcType::CSRFTokenError, "Invalid Request"))
}

/// `HTTPRequest.is_allowed_referrer`: netloc `Referer` sama dengan netloc salah satu `allowed_referrers`
/// (site config), atau `Origin` termasuk di dalamnya.
fn is_allowed_referrer(ctx: &Ctx) -> bool {
    let Some(allowed) = ctx.site.config.get("allowed_referrers") else {
        return false;
    };
    let referrer = ctx.request.header("referer").filter(|s| !s.is_empty());
    let origin = ctx.request.header("origin").filter(|s| !s.is_empty());
    allowed_referrer(allowed, referrer, origin)
}

/// Bagian murni `is_allowed_referrer`. List string dibandingkan per elemen; string tunggal mengikuti semantik
/// Python (iterasi per karakter untuk Referer, `in` substring untuk Origin).
pub fn allowed_referrer(allowed: &Json, referrer: Option<&str>, origin: Option<&str>) -> bool {
    let entries: Vec<String> = match allowed {
        Json::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        Json::String(s) => s.chars().map(String::from).collect(),
        _ => Vec::new(),
    };
    if let Some(r) = referrer {
        let netloc = urlparse_netloc(r);
        if entries.iter().any(|a| urlparse_netloc(a) == netloc) {
            return true;
        }
    }
    match (origin, allowed) {
        (Some(o), Json::String(s)) => s.contains(o),
        (Some(o), _) => entries.iter().any(|a| a == o),
        (None, _) => false,
    }
}

/// `urllib.parse.urlparse(url).netloc`: bagian setelah `//` sampai `/`, `?`, atau `#` (skema opsional).
pub fn urlparse_netloc(url: &str) -> &str {
    let rest = match url.split_once(':') {
        Some((scheme, rest))
            if scheme
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) =>
        {
            rest
        }
        _ => url,
    };
    let Some(after) = rest.strip_prefix("//") else {
        return "";
    };
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    &after[..end]
}

/// `frappe.local.session.data.csrf_token` tanpa membuat token baru (dipakai halaman website:
/// `base_template_page.py:add_csrf_token` menulis `"None"` bila kosong).
pub fn csrf_token(ctx: &Ctx) -> Option<String> {
    ctx.ext
        .get::<Session>()
        .and_then(Session::csrf_token)
        .map(str::to_owned)
}

/// `sessions.py:get_csrf_token`: token sesi, dibuat (`generate_hash()`) bila belum ada lalu disimpan lewat
/// `Session.update(force=True)` (tulis `tabSessions`, `tabUser.last_active`, commit transaksi request,
/// cache). Untuk Guest token dibuat tetapi tidak disimpan, sama dengan upstream.
pub async fn get_or_create_csrf_token(ctx: &mut Ctx) -> FrappeResult<String> {
    if let Some(token) = csrf_token(ctx) {
        return Ok(token);
    }
    let token = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    let Some(s) = ctx.ext.get_mut::<Session>() else {
        return Err(FrappeError::internal(
            "get_csrf_token dipanggil sebelum sesi dibuat",
        ));
    };
    s.data
        .insert("csrf_token".into(), Json::String(token.clone()));
    session::update(ctx, true).await?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn netloc_seperti_urlparse() {
        assert_eq!(
            urlparse_netloc("http://oracle.localhost:8020/desk?x=1"),
            "oracle.localhost:8020"
        );
        assert_eq!(urlparse_netloc("https://a.b#frag"), "a.b");
        assert_eq!(urlparse_netloc("//host/path"), "host");
        assert_eq!(urlparse_netloc("example.com"), "");
        assert_eq!(urlparse_netloc("example.com:8000"), "");
    }

    #[test]
    fn referrer_dan_origin() {
        let allowed = json!(["https://app.example.com", "http://x.test:81"]);
        assert!(allowed_referrer(
            &allowed,
            Some("https://app.example.com/desk"),
            None
        ));
        assert!(allowed_referrer(
            &allowed,
            Some("http://app.example.com/other"),
            None
        ));
        assert!(!allowed_referrer(
            &allowed,
            Some("https://evil.test/"),
            None
        ));
        assert!(allowed_referrer(&allowed, None, Some("http://x.test:81")));
        assert!(!allowed_referrer(&allowed, None, Some("http://x.test")));
        assert!(!allowed_referrer(
            &json!([]),
            Some("http://a/"),
            Some("http://a")
        ));
        // String tunggal: Origin dicek sebagai substring (`in` Python).
        assert!(allowed_referrer(
            &json!("http://a.test,http://b.test"),
            None,
            Some("http://b.test")
        ));
    }
}
