//! The parts of the HTTP request that Frappe code reads (`frappe.request`, `frappe.get_request_header`).

use indexmap::IndexMap;
use std::net::IpAddr;

/// Request head: method, decoded path, raw query, headers, cookies.
#[derive(Debug, Clone)]
pub struct RequestHead {
    /// `request.method`: upper case (Werkzeug applies `upper()` to `REQUEST_METHOD`), including
    /// non-standard methods such as `QUERY`.
    pub method: String,
    /// `request.path`: the percent-decoded path (UTF-8, broken characters are replaced with U+FFFD).
    pub path: String,
    /// Raw query string without `?`.
    pub query: String,
    pub headers: http::HeaderMap,
    /// `request.scheme`. Karat does not use TLS itself and does not read `X-Forwarded-Proto` (the same as
    /// the oracle's gunicorn without ProxyFix).
    pub scheme: String,
    /// TCP peer address (`request.remote_addr`).
    pub remote_addr: Option<IpAddr>,
    cookies: IndexMap<String, String>,
    /// `frappe.request` = None: a background `Ctx` without an HTTP request (job, CLI), see [`RequestHead::none`].
    absent: bool,
}

impl RequestHead {
    /// `frappe.request` = None (M5-D9 c, docs/m5/interfaces.md section 1): the `Ctx` of a job (`execute_job` calls
    /// `frappe.init(site, force=True, is_job=True)` without `frappe.local.request`,
    /// `utils/background_jobs.py:execute_job`) and the `Ctx` of the CLI (`frappe.init` + `frappe.connect` in
    /// `commands/*`). Method, path, query, headers, and cookies are empty; code that replicates `if frappe.request:`
    /// checks [`RequestHead::is_none`].
    pub fn none() -> Self {
        Self {
            method: String::new(),
            path: String::new(),
            query: String::new(),
            headers: http::HeaderMap::new(),
            scheme: "http".to_owned(),
            remote_addr: None,
            cookies: IndexMap::new(),
            absent: true,
        }
    }

    /// `not frappe.request` (`getattr(frappe.local, "request", None) is None`): `true` only for
    /// [`RequestHead::none`].
    pub fn is_none(&self) -> bool {
        self.absent
    }

    pub fn new(
        method: &str,
        raw_path: &str,
        query: Option<&str>,
        headers: http::HeaderMap,
        remote_addr: Option<IpAddr>,
    ) -> Self {
        let cookies = parse_cookies(&headers);
        Self {
            method: method.to_ascii_uppercase(),
            path: percent_decode_lossy(raw_path),
            query: query.unwrap_or("").to_owned(),
            headers,
            scheme: "http".to_owned(),
            remote_addr,
            cookies,
            absent: false,
        }
    }

    /// For tests: headers as pairs (lower-case name, value).
    pub fn for_test(method: &str, path_and_query: &str, headers: &[(&str, &str)]) -> Self {
        let mut map = http::HeaderMap::new();
        for (k, v) in headers {
            if let (Ok(name), Ok(value)) = (
                http::header::HeaderName::from_bytes(k.as_bytes()),
                http::HeaderValue::from_str(v),
            ) {
                map.append(name, value);
            }
        }
        let (path, query) = match path_and_query.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (path_and_query, None),
        };
        Self::new(method, path, query, map, None)
    }

    /// `frappe.get_request_header(name)`: the first value, or None if it is missing/not text.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// `request.cookies.get(name)`: the first value.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.cookies.get(name).map(String::as_str)
    }

    pub fn cookies(&self) -> &IndexMap<String, String> {
        &self.cookies
    }

    /// `frappe.local.is_ajax`: `X-Requested-With == "XMLHttpRequest"`.
    pub fn is_ajax(&self) -> bool {
        self.header("x-requested-with") == Some("XMLHttpRequest")
    }

    /// Netloc of Werkzeug's `request.url`: the Host header as is, `:80` is dropped for http.
    pub fn netloc(&self) -> Option<String> {
        let host = self.header("host")?;
        let host = if self.scheme == "http" {
            host.strip_suffix(":80").unwrap_or(host)
        } else {
            host.strip_suffix(":443").unwrap_or(host)
        };
        Some(host.to_owned())
    }
}

/// `werkzeug.http.parse_cookie`: pairs are separated by `;`, the first value wins, double quotes are dropped.
fn parse_cookies(headers: &http::HeaderMap) -> IndexMap<String, String> {
    let mut out = IndexMap::new();
    for value in headers.get_all(http::header::COOKIE) {
        let Ok(text) = value.to_str() else { continue };
        for part in text.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            let k = k.trim();
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(v);
            if !k.is_empty() && !out.contains_key(k) {
                out.insert(k.to_owned(), v.to_owned());
            }
        }
    }
    out
}

/// Percent-decode and then lossy UTF-8 (gunicorn's PATH_INFO + Werkzeug's `_wsgi_decoding_dance`). `+` is not changed.
pub fn percent_decode_lossy(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_cookie_value() {
        let r = RequestHead::for_test(
            "query",
            "/api/resource/KT%20Simple?x=1",
            &[("cookie", "sid=abc; sid=def; full_name=\"A B\"")],
        );
        assert_eq!(r.method, "QUERY");
        assert_eq!(r.path, "/api/resource/KT Simple");
        assert_eq!(r.query, "x=1");
        assert_eq!(r.cookie("sid"), Some("abc"));
        assert_eq!(r.cookie("full_name"), Some("A B"));
        assert!(!r.is_none());
    }

    /// `frappe.request` = None for the `Ctx` of a job/CLI: empty, without headers/cookies, and recognised by `is_none`.
    #[test]
    fn request_none_job() {
        let r = RequestHead::none();
        assert!(r.is_none());
        assert!(r.clone().is_none());
        assert!(r.method.is_empty() && r.path.is_empty() && r.query.is_empty());
        assert!(r.headers.is_empty() && r.cookies().is_empty());
        assert_eq!(r.header("host"), None);
        assert_eq!(r.netloc(), None);
        assert!(!r.is_ajax());
        assert!(r.remote_addr.is_none());
    }
}
