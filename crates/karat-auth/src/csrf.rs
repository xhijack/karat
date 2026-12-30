//! CSRF (FR-AUTH-1): port of `auth.py:HTTPRequest.validate_csrf_token`, `is_allowed_referrer`, and
//! `sessions.py:get_csrf_token`/`generate_csrf_token`.
//!
//! The token is stored in `sessiondata.csrf_token` and created lazily by the `/desk` page (the www/boot stage calls
//! [`get_or_create_csrf_token`]). A session without a token (Guest, or a login that has not opened `/desk` yet) is not
//! checked. Only `POST`, `PUT`, `DELETE`, `PATCH` are checked; `QUERY` is safe.

use crate::session::{self, Session};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::pipeline::UNSAFE_HTTP_METHODS;
use serde_json::Value as Json;

/// `HTTPRequest.validate_csrf_token`. On failure: `flags.disable_traceback`, then `throw("Invalid Request",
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
    // `get_request_header(...) or form_dict.pop("csrf_token", None)`: pops only if the header is empty.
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

/// `HTTPRequest.is_allowed_referrer`: the netloc of `Referer` equals the netloc of one of the `allowed_referrers`
/// (site config), or `Origin` is one of them.
fn is_allowed_referrer(ctx: &Ctx) -> bool {
    let Some(allowed) = ctx.site.config.get("allowed_referrers") else {
        return false;
    };
    let referrer = ctx.request.header("referer").filter(|s| !s.is_empty());
    let origin = ctx.request.header("origin").filter(|s| !s.is_empty());
    allowed_referrer(allowed, referrer, origin)
}

/// The pure part of `is_allowed_referrer`. A list of strings is compared per element; a single string follows Python
/// semantics (iteration per character for Referer, substring `in` for Origin).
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

/// `urllib.parse.urlparse(url).netloc`: the part after `//` up to `/`, `?`, or `#` (the scheme is optional).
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

/// `frappe.local.session.data.csrf_token` without creating a new token (used by website pages:
/// `base_template_page.py:add_csrf_token` writes `"None"` when it is empty).
pub fn csrf_token(ctx: &Ctx) -> Option<String> {
    ctx.ext
        .get::<Session>()
        .and_then(Session::csrf_token)
        .map(str::to_owned)
}

/// `sessions.py:get_csrf_token`: the session token, created (`generate_hash()`) if there is none yet and then saved
/// through `Session.update(force=True)` (writes `tabSessions`, `tabUser.last_active`, commits the request transaction,
/// cache). For Guest the token is created but not saved, the same as upstream.
pub async fn get_or_create_csrf_token(ctx: &mut Ctx) -> FrappeResult<String> {
    if let Some(token) = csrf_token(ctx) {
        return Ok(token);
    }
    let token = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    let Some(s) = ctx.ext.get_mut::<Session>() else {
        return Err(FrappeError::internal(
            "get_csrf_token was called before the session was created",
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
    fn netloc_like_urlparse() {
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
    fn referrer_and_origin() {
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
        // A single string: Origin is checked as a substring (Python `in`).
        assert!(allowed_referrer(
            &json!("http://a.test,http://b.test"),
            None,
            Some("http://b.test")
        ));
    }
}
