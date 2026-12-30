//! CORS (S-HTTP-13 split up, M4 plan S14): `frappe/app.py:set_cors_headers` (called by `process_response`) and the
//! `before_request` hook `frappe.integrations.oauth2.set_cors_for_privileged_requests`, which sets
//! `frappe.local.allow_cors`.
//!
//! The oracle config has no `allow_cors`, but the `before_request` hook still sets `allow_cors = "*"` for `GET` and
//! `OPTIONS` in `/.well-known/` that carry an `Origin` header, so CORS headers are visible on a default site
//! (`scenarios/www/cors_well_known.yaml`).

use axum::http::{HeaderName, HeaderValue, header};
use axum::response::Response;
use karat_core::{Ctx, FrappeResult};
use serde_json::Value as Json;

/// The `frappe.local.allow_cors` that the `before_request` hook sets (overrides `conf.allow_cors` in
/// [`set_cors_headers`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowCors {
    /// `"*"`: all origins.
    Any,
    /// A list of exact origins (`allowed_public_client_origins` of OAuth Settings, one per line).
    List(Vec<String>),
}

/// The `frappe.integrations.oauth2.ENDPOINTS` that `set_cors_for_privileged_requests` checks (token, revocation,
/// introspection, userinfo).
const OAUTH_ENDPOINTS: [&str; 4] = [
    "/api/method/frappe.integrations.oauth2.get_token",
    "/api/method/frappe.integrations.oauth2.revoke_token",
    "/api/method/frappe.integrations.oauth2.introspect_token",
    "/api/method/frappe.integrations.oauth2.openid_profile",
];

/// The `before_request` hook `oauth2.py:set_cors_for_privileged_requests`: a request with `Origin` (except when
/// `conf.allow_cors == "*"`) to `/.well-known/` (GET/OPTIONS) gets `allow_cors = "*"`; `register_client`
/// (POST/OPTIONS, `enable_dynamic_client_registration`) and the OAuth token endpoints (POST/OPTIONS) get the
/// `allowed_public_client_origins` of OAuth Settings (`_set_allowed_cors`).
pub async fn set_cors_for_privileged_requests(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.site.config.get("allow_cors").and_then(Json::as_str) == Some("*")
        || ctx.request.header("origin").is_none_or(str::is_empty)
    {
        return Ok(());
    }
    let path = ctx.request.path.as_str();
    let method = ctx.request.method.as_str();
    if path.starts_with("/.well-known/") && matches!(method, "GET" | "OPTIONS") {
        ctx.ext.insert(AllowCors::Any);
        return Ok(());
    }
    let post = matches!(method, "POST" | "OPTIONS");
    let register =
        path.starts_with("/api/method/frappe.integrations.oauth2.register_client") && post;
    let token = post && OAUTH_ENDPOINTS.iter().any(|e| path.starts_with(e));
    if !register && !token {
        return Ok(());
    }
    let oauth = karat_db::singles::get(&ctx.site, &mut ctx.db, "OAuth Settings").await?;
    if register && !oauth.truthy("enable_dynamic_client_registration") {
        // The `register_client` branch does not match; the token endpoints do not have the same prefix, so done.
        return Ok(());
    }
    if let Some(allow) = allowed_public_origins(oauth.get_str("allowed_public_client_origins")) {
        ctx.ext.insert(allow);
    }
    Ok(())
}

/// `_set_allowed_cors`: `allowed.strip().splitlines()`; a `"*"` on any line means all origins. An empty value
/// sets nothing.
fn allowed_public_origins(value: Option<&str>) -> Option<AllowCors> {
    let value = value.filter(|v| !v.is_empty())?;
    let lines = karat_core::pystr::splitlines(karat_core::pystr::py_strip(value));
    if lines.contains(&"*") {
        return Some(AllowCors::Any);
    }
    Some(AllowCors::List(
        lines.into_iter().map(str::to_owned).collect(),
    ))
}

/// Whether `origin` is allowed by `conf.allow_cors` (JSON) when the hook does not set `allow_cors`: a falsy value
/// allows nothing; `"*"` allows all; a list is matched exactly per element (an element that is not a str is never
/// equal); other values are wrapped as `[value]`.
fn conf_allows(allowed: &Json, origin: &str) -> bool {
    if !karat_core::pystr::truthy(allowed) {
        return false;
    }
    match allowed {
        Json::String(s) if s == "*" => true,
        Json::Array(items) => items.iter().any(|v| v.as_str() == Some(origin)),
        other => other.as_str() == Some(origin),
    }
}

/// `app.py:set_cors_headers`: if the request origin is allowed (`frappe.local.allow_cors` first, then
/// `conf.allow_cors`), set `Access-Control-Allow-Credentials`, `Access-Control-Allow-Origin`, `Vary: Origin`, and for
/// OPTIONS `Access-Control-Allow-Methods` (the value of `Access-Control-Request-Method`; without that header werkzeug
/// writes `None`), `Access-Control-Allow-Headers` (if requested), and `Access-Control-Max-Age: 86400` when not in
/// `developer_mode`. `response.headers.update` overwrites headers with the same name.
pub fn set_cors_headers(ctx: &Ctx, res: &mut Response) {
    let Some(origin) = ctx.request.header("origin").filter(|o| !o.is_empty()) else {
        return;
    };
    let allowed = match ctx.ext.get::<AllowCors>() {
        Some(AllowCors::Any) => true,
        // `frappe.local.allow_cors` as an empty list is falsy: `not allowed_origins` -> no headers.
        Some(AllowCors::List(list)) => list.iter().any(|o| o == origin),
        None => ctx
            .site
            .config
            .get("allow_cors")
            .is_some_and(|v| conf_allows(v, origin)),
    };
    if !allowed {
        return;
    }
    let mut headers: Vec<(HeaderName, String)> = vec![
        (header::ACCESS_CONTROL_ALLOW_CREDENTIALS, "true".to_owned()),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.to_owned()),
        (header::VARY, "Origin".to_owned()),
    ];
    if ctx.request.method == "OPTIONS" {
        let method = ctx
            .request
            .header("access-control-request-method")
            .unwrap_or("None");
        headers.push((header::ACCESS_CONTROL_ALLOW_METHODS, method.to_owned()));
        if let Some(h) = ctx
            .request
            .header("access-control-request-headers")
            .filter(|h| !h.is_empty())
        {
            headers.push((header::ACCESS_CONTROL_ALLOW_HEADERS, h.to_owned()));
        }
        if !ctx.site.config.truthy("developer_mode") {
            headers.push((header::ACCESS_CONTROL_MAX_AGE, "86400".to_owned()));
        }
    }
    for (name, value) in headers {
        if let Ok(v) = HeaderValue::from_str(&value) {
            res.headers_mut().insert(name, v);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::RequestHead;
    use serde_json::json;
    use std::sync::Arc;

    fn ctx(method: &str, path: &str, headers: &[(&str, &str)], conf: Json) -> Ctx {
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig(conf.as_object().cloned().unwrap_or_default()),
            pool,
        ));
        Ctx::new(
            site,
            RequestHead::for_test(method, path, headers),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        )
    }

    fn cors(res: &Response) -> Vec<(String, String)> {
        res.headers()
            .iter()
            .filter(|(n, _)| n.as_str().starts_with("access-control") || *n == header::VARY)
            .map(|(n, v)| (n.as_str().to_owned(), v.to_str().unwrap().to_owned()))
            .collect()
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    const O: (&str, &str) = ("origin", "http://contoh.test");

    #[tokio::test]
    async fn well_known_with_origin_without_config() {
        // GET /.well-known/: allow_cors "*" from the hook, without Max-Age (not OPTIONS).
        let mut c = ctx("GET", "/.well-known/security.txt", &[O], json!({}));
        set_cors_for_privileged_requests(&mut c).await.unwrap();
        let mut res = Response::new(axum::body::Body::empty());
        set_cors_headers(&c, &mut res);
        assert_eq!(
            cors(&res),
            pairs(&[
                ("access-control-allow-credentials", "true"),
                ("access-control-allow-origin", "http://contoh.test"),
                ("vary", "Origin"),
            ])
        );
        // OPTIONS without Access-Control-Request-Method: werkzeug writes `None`.
        let mut c = ctx("OPTIONS", "/.well-known/x", &[O], json!({}));
        set_cors_for_privileged_requests(&mut c).await.unwrap();
        let mut res = Response::new(axum::body::Body::empty());
        set_cors_headers(&c, &mut res);
        assert_eq!(
            cors(&res),
            pairs(&[
                ("access-control-allow-credentials", "true"),
                ("access-control-allow-origin", "http://contoh.test"),
                ("vary", "Origin"),
                ("access-control-allow-methods", "None"),
                ("access-control-max-age", "86400"),
            ])
        );
        // developer_mode: without Max-Age; Allow-Headers if requested.
        let mut c = ctx(
            "OPTIONS",
            "/.well-known/x",
            &[
                O,
                ("access-control-request-method", "POST"),
                ("access-control-request-headers", "x-frappe-csrf-token"),
            ],
            json!({"developer_mode": 1}),
        );
        set_cors_for_privileged_requests(&mut c).await.unwrap();
        let mut res = Response::new(axum::body::Body::empty());
        set_cors_headers(&c, &mut res);
        assert_eq!(
            cors(&res),
            pairs(&[
                ("access-control-allow-credentials", "true"),
                ("access-control-allow-origin", "http://contoh.test"),
                ("vary", "Origin"),
                ("access-control-allow-methods", "POST"),
                ("access-control-allow-headers", "x-frappe-csrf-token"),
            ])
        );
    }

    #[tokio::test]
    async fn no_cors_headers() {
        for (method, path, headers, conf) in [
            // Without Origin.
            ("GET", "/.well-known/security.txt", vec![], json!({})),
            // POST to /.well-known/ is not set by the hook.
            ("POST", "/.well-known/x", vec![O], json!({})),
            // Another path without conf.allow_cors.
            ("OPTIONS", "/api/method/ping", vec![O], json!({})),
            // Falsy conf or another origin.
            (
                "GET",
                "/api/method/ping",
                vec![O],
                json!({"allow_cors": ""}),
            ),
            (
                "GET",
                "/api/method/ping",
                vec![O],
                json!({"allow_cors": []}),
            ),
            (
                "GET",
                "/api/method/ping",
                vec![O],
                json!({"allow_cors": ["http://lain.test", 1]}),
            ),
            (
                "GET",
                "/api/method/ping",
                vec![O],
                json!({"allow_cors": "http://lain.test"}),
            ),
            (
                "GET",
                "/api/method/ping",
                vec![O],
                json!({"allow_cors": true}),
            ),
            (
                "GET",
                "/api/method/ping",
                vec![("origin", "")],
                json!({"allow_cors": "*"}),
            ),
        ] {
            let mut c = ctx(method, path, &headers, conf.clone());
            set_cors_for_privileged_requests(&mut c).await.unwrap();
            let mut res = Response::new(axum::body::Body::empty());
            set_cors_headers(&c, &mut res);
            assert!(cors(&res).is_empty(), "{method} {path} {conf}");
        }
    }

    #[tokio::test]
    async fn config_allow_cors() {
        for conf in [
            json!({"allow_cors": "*"}),
            json!({"allow_cors": "http://contoh.test"}),
            json!({"allow_cors": ["http://x.test", "http://contoh.test"]}),
        ] {
            let mut c = ctx("GET", "/api/method/ping", &[O], conf.clone());
            set_cors_for_privileged_requests(&mut c).await.unwrap();
            let mut res = Response::new(axum::body::Body::empty());
            res.headers_mut()
                .insert(header::VARY, HeaderValue::from_static("Accept"));
            set_cors_headers(&c, &mut res);
            assert_eq!(
                cors(&res),
                pairs(&[
                    ("vary", "Origin"),
                    ("access-control-allow-credentials", "true"),
                    ("access-control-allow-origin", "http://contoh.test"),
                ]),
                "{conf}"
            );
        }
    }

    #[test]
    fn oauth_public_origins() {
        assert_eq!(allowed_public_origins(None), None);
        assert_eq!(allowed_public_origins(Some("")), None);
        assert_eq!(
            allowed_public_origins(Some(" http://a.test\r\nhttp://b.test \n")),
            Some(AllowCors::List(vec![
                "http://a.test".into(),
                "http://b.test".into()
            ]))
        );
        assert_eq!(
            allowed_public_origins(Some("http://a.test\n*")),
            Some(AllowCors::Any)
        );
        // `strip()` only at the edges: spaces in the middle of a line stay part of the origin.
        assert_eq!(
            allowed_public_origins(Some("http://a.test \nx")),
            Some(AllowCors::List(vec!["http://a.test ".into(), "x".into()]))
        );
    }
}
