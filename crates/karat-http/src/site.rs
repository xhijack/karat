//! Site resolution per request (FR-SITE-2). Port of `frappe/app.py:init_request`:
//! `site = request.headers.get("X-Frappe-Site-Name") or get_site_name(get_request_host(request))`, with
//! `utils/__init__.py:get_site_name` = `hostname.split(":", 1)[0]`. The HTTP path does not use `default_site`.

use karat_core::RequestHead;

/// The site name from the request: `X-Frappe-Site-Name` if not empty, otherwise the Host without the port. Without a
/// Host (HTTP/1.0), Werkzeug uses `SERVER_NAME`; here `server_name`.
pub fn resolve_site_name(req: &RequestHead, authority: Option<&str>, server_name: &str) -> String {
    site_name_from_headers(&req.headers, authority, server_name)
}

/// [`resolve_site_name`] directly from the headers (used by the nginx layer before the `RequestHead` is created).
pub fn site_name_from_headers(
    headers: &axum::http::HeaderMap,
    authority: Option<&str>,
    server_name: &str,
) -> String {
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    if let Some(site) = get("x-frappe-site-name").filter(|s| !s.is_empty()) {
        return site.to_owned();
    }
    let host = get("host").or(authority).unwrap_or(server_name);
    host.split(':').next().unwrap_or(host).to_owned()
}

/// `frappe.SITE_NAME_PATTERN` (`^[a-zA-Z0-9._-]+$`).
pub fn is_valid_site_name(site: &str) -> bool {
    !site.is_empty()
        && site
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(headers: &[(&str, &str)]) -> RequestHead {
        RequestHead::for_test("GET", "/api/method/ping", headers)
    }

    #[test]
    fn site_header_wins_unless_empty() {
        let r = req(&[
            ("host", "unknown.localhost"),
            ("x-frappe-site-name", "karat.localhost"),
        ]);
        assert_eq!(resolve_site_name(&r, None, "0.0.0.0"), "karat.localhost");
        let r = req(&[("host", "karat.localhost:8021"), ("x-frappe-site-name", "")]);
        assert_eq!(resolve_site_name(&r, None, "0.0.0.0"), "karat.localhost");
    }

    #[test]
    fn host_without_normalization() {
        let r = req(&[("host", "KARAT.localhost.")]);
        assert_eq!(resolve_site_name(&r, None, "0.0.0.0"), "KARAT.localhost.");
        let r = req(&[]);
        assert_eq!(resolve_site_name(&r, None, "127.0.0.1"), "127.0.0.1");
        assert_eq!(
            resolve_site_name(&r, Some("a.localhost:1"), "x"),
            "a.localhost"
        );
    }

    #[test]
    fn site_name_pattern() {
        assert!(is_valid_site_name("karat.localhost"));
        assert!(is_valid_site_name("a_b-c.9"));
        assert!(!is_valid_site_name("bad/site"));
        assert!(!is_valid_site_name("bad!host"));
        assert!(!is_valid_site_name(""));
        // Passes the pattern as in Python; `Sites::exists` is what rejects it (404).
        assert!(is_valid_site_name(".."));
    }
}
