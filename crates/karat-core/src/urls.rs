//! Absolute URLs to the Desk: port of `frappe/utils/data.py:get_url` (1967–2027), `get_host_name_from_request`
//! (2034–2042), `url_contains_port` (2045–2051), `get_link_to_form` (2063–2074), `get_url_to_form` (2136–2149),
//! `quoted` (2563–2568), and `frappe/desk/utils.py:slug` (32–33). Used by the delete/cancel message `LinkExistsError`
//! (`model/delete_doc.py:raise_link_exists_exception`) and "Amendment Not Allowed"
//! (`model/document.py:validate_amended_from`).

use crate::config::SiteConfig;
use crate::ctx::Ctx;
use crate::request::RequestHead;
use serde_json::Value as Json;

/// `frappe.desk.utils.slug(name)`: lower case, spaces become `-`.
pub fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// `urllib.parse.quote(s, safe)`: UTF-8 bytes other than ASCII letters/digits, `_.-~`, and the characters in `safe`
/// become `%XX` (upper-case hexadecimal).
pub fn quote(s: &str, safe: &str) -> String {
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

/// `frappe.utils.data.quoted(url)`: `quote(url, safe="~@#$&()*!+=:;,.?/'")`.
pub fn quoted(url: &str) -> String {
    quote(url, "~@#$&()*!+=:;,.?/'")
}

/// Python's `bool(x)` for a JSON config value.
fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

/// Python's `str(x)` for a config value (`str(port)`).
fn conf_text(v: &Json) -> Option<String> {
    match v {
        Json::String(s) if !s.is_empty() => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// `get_host_name_from_request()`: `request.host` (Host header, Werkzeug drops the default port of the scheme) with
/// the protocol `https://` only if `X-Forwarded-Proto` is exactly `https`.
fn host_name_from_request(request: &RequestHead) -> Option<String> {
    let host = request.netloc().filter(|h| !h.is_empty())?;
    let protocol = if request.header("x-forwarded-proto") == Some("https") {
        "https://"
    } else {
        "http://"
    };
    Some(format!("{protocol}{host}"))
}

/// `url_contains_port(url)`: more than one `:`.
pub fn url_contains_port(url: &str) -> bool {
    url.split(':').count() > 2
}

/// `urllib.parse._urlsplit`. `None` = the separator of that part is missing, so `//` differs from a URL without a
/// netloc. Square brackets and Unicode characters in the netloc are not checked (CPython: `ValueError`).
struct Split<'a> {
    scheme: Option<String>,
    netloc: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

impl<'a> Split<'a> {
    fn new(url: &'a str) -> Self {
        let (mut scheme, mut path) = (None, url);
        if let Some((name, rest)) = url.split_once(':')
            && name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        {
            (scheme, path) = (Some(name.to_ascii_lowercase()), rest);
        }
        let mut netloc = None;
        if let Some(rest) = path.strip_prefix("//") {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            (netloc, path) = (Some(&rest[..end]), &rest[end..]);
        }
        let (path, fragment) = cut(path, '#');
        let (path, query) = cut(path, '?');
        Self {
            scheme,
            netloc,
            path,
            query,
            fragment,
        }
    }

    /// `urllib.parse._urlunsplit`.
    fn join(&self) -> String {
        let mut out = String::new();
        if let Some(scheme) = &self.scheme {
            out = format!("{scheme}:");
        }
        if let Some(netloc) = self.netloc {
            out.push_str("//");
            out.push_str(netloc);
            if !self.path.is_empty() && !self.path.starts_with('/') {
                out.push('/');
            }
        } else if self.path.starts_with("//") {
            out.push_str("//");
        }
        out.push_str(self.path);
        for (mark, part) in [('?', self.query), ('#', self.fragment)] {
            if let Some(part) = part {
                out.push(mark);
                out.push_str(part);
            }
        }
        out
    }
}

fn cut(text: &str, mark: char) -> (&str, Option<&str>) {
    match text.split_once(mark) {
        Some((before, after)) => (before, Some(after)),
        None => (text, None),
    }
}

/// `urllib.parse.urljoin(base, url)`. `base` from [`url_for`] is always http or https.
fn urljoin(base: &str, url: &str) -> String {
    if base.is_empty() || url.is_empty() {
        return format!("{base}{url}");
    }
    // `_urlsplit` drops whitespace and control characters at the start, and tabs and newlines anywhere.
    let clean = |s: &str| {
        s.trim_start_matches(|c| c <= ' ')
            .replace(['\t', '\r', '\n'], "")
    };
    let (base_text, url_text) = (clean(base), clean(url));
    let (base, mut out) = (Split::new(&base_text), Split::new(&url_text));
    if out.scheme.is_none() {
        out.scheme.clone_from(&base.scheme);
    }
    if out.scheme != base.scheme {
        return url.to_owned();
    }
    if out.netloc.is_some_and(|netloc| !netloc.is_empty()) {
        return out.join();
    }
    out.netloc = base.netloc;
    if out.path.is_empty() {
        out.path = base.path;
        if out.query.is_none() {
            out.query = base.query;
            out.fragment = out.fragment.or(base.fragment);
        }
        return out.join();
    }
    let path = resolve_path(base.path, out.path);
    Split { path: &path, ..out }.join()
}

/// A relative path is joined to the directory of `base`, and then `.` and `..` are resolved (RFC 3986).
fn resolve_path(base: &str, path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    if path.starts_with('/') {
        segments.extend(path.split('/'));
    } else {
        segments.extend(base.split('/'));
        if segments.last().is_some_and(|s| !s.is_empty()) {
            segments.pop();
        }
        segments.extend(path.split('/'));
        let last = segments.len().saturating_sub(1);
        let mut i = 0;
        segments.retain(|s| {
            i += 1;
            i == 1 || i > last || !s.is_empty()
        });
    }
    let mut resolved: Vec<&str> = Vec::new();
    for segment in &segments {
        match *segment {
            ".." => {
                resolved.pop();
            }
            "." => {}
            segment => resolved.push(segment),
        }
    }
    if matches!(segments.last(), Some(&("." | ".."))) {
        resolved.push("");
    }
    match resolved.join("/") {
        path if path.is_empty() => "/".to_owned(),
        path => path,
    }
}

/// `frappe.utils.get_url(uri)` (`full_address=False`, `allow_header_override=True`).
pub fn get_url(ctx: &Ctx, uri: Option<&str>) -> String {
    url_for(&ctx.site.config, &ctx.site.name, &ctx.request, uri)
}

/// `get_url(uri, allow_header_override=False)`: the address from the site config and the site name.
pub fn get_site_url(ctx: &Ctx, uri: Option<&str>) -> String {
    url_for(&ctx.site.config, &ctx.site.name, &RequestHead::none(), uri)
}

/// The site address according to the config only: the prefix of all links that are created without a request.
pub fn config_url(conf: &SiteConfig, site: &str) -> String {
    url_for(conf, site, &RequestHead::none(), None)
}

/// Address in emails.
pub fn get_mail_url(ctx: &Ctx, uri: Option<&str>) -> String {
    if ctx.is_guest() {
        get_site_url(ctx, uri)
    } else {
        get_url(ctx, uri)
    }
}

/// Body of [`get_url`] without `Ctx` (site config, site name, request).
fn url_for(conf: &SiteConfig, site: &str, request: &RequestHead, uri: Option<&str>) -> String {
    if let Some(u) = uri
        && (u.starts_with("http://") || u.starts_with("https://"))
    {
        return u.to_owned();
    }
    let mut host_name = conf
        .get("host_name")
        .filter(|v| truthy(v))
        .or_else(|| conf.get("hostname"))
        .and_then(conf_text);
    if host_name.is_none() {
        host_name = match host_name_from_request(request) {
            Some(h) => Some(h),
            None => {
                let mut protocol = "http://";
                if conf.truthy("ssl_certificate") {
                    protocol = "https://";
                } else if let Some(Json::Object(wildcard)) = conf.get("wildcard") {
                    let domain = wildcard.get("domain").and_then(Json::as_str);
                    let ssl = wildcard.get("ssl_certificate").is_some_and(truthy);
                    if domain.is_some_and(|d| !d.is_empty() && site.ends_with(d)) && ssl {
                        protocol = "https://";
                    }
                }
                Some(format!("{protocol}{site}"))
            }
        };
    }
    let mut host_name = host_name.unwrap_or_default();
    if !host_name.is_empty()
        && !host_name.starts_with("http://")
        && !host_name.starts_with("https://")
    {
        host_name = format!("http://{host_name}");
    }
    let mut port = conf.get("http_port").filter(|v| truthy(v));
    if port.is_none() && conf.truthy("developer_mode") {
        port = conf.get("webserver_port");
    }
    let port = port.and_then(conf_text);
    if !conf.truthy("restart_supervisor_on_update")
        && !conf.truthy("restart_systemd_on_update")
        && !host_name.is_empty()
        && !url_contains_port(&host_name)
        && let Some(port) = port
    {
        host_name = format!("{host_name}:{port}");
    }
    match uri {
        Some(u) if !u.is_empty() => urljoin(&host_name, u),
        _ => host_name,
    }
}

/// `get_url_to_form(doctype, name)`: absolute `/desk/{quoted(slug(doctype))}/{quote(cstr(name), safe='')}`.
pub fn get_url_to_form(ctx: &Ctx, doctype: &str, name: Option<&str>) -> String {
    get_url(ctx, Some(&form_uri(doctype, name)))
}

/// Relative form URI: `/desk/{quoted(slug(doctype))}[/{quote(name, safe='')}]`.
pub fn form_uri(doctype: &str, name: Option<&str>) -> String {
    match name.filter(|n| !n.is_empty()) {
        None => format!("/desk/{}", quoted(&slug(doctype))),
        Some(n) => format!("/desk/{}/{}", quoted(&slug(doctype)), quote(n, "")),
    }
}

/// `get_link_to_form(doctype, name, label)`: `<a href="{url}">{label}</a>`, default label `name or _(doctype)`
/// (`_` is the identity, S-MISC-05).
pub fn get_link_to_form(
    ctx: &Ctx,
    doctype: &str,
    name: Option<&str>,
    label: Option<&str>,
) -> String {
    link_html(&get_url_to_form(ctx, doctype, name), doctype, name, label)
}

/// `<a href="{url}">{label or name or doctype}</a>`.
fn link_html(url: &str, doctype: &str, name: Option<&str>, label: Option<&str>) -> String {
    let label = label
        .filter(|l| !l.is_empty())
        .or(name.filter(|n| !n.is_empty()))
        .unwrap_or(doctype);
    format!("<a href=\"{url}\">{label}</a>")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conf(v: Json) -> SiteConfig {
        match v {
            Json::Object(map) => SiteConfig(map),
            _ => SiteConfig::default(),
        }
    }

    fn req(headers: &[(&str, &str)]) -> RequestHead {
        RequestHead::for_test("POST", "/api/method/x", headers)
    }

    fn ctx(config: SiteConfig, request: RequestHead) -> Ctx {
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .connect_lazy_with(sqlx::mysql::MySqlConnectOptions::new().port(1));
        let site = crate::Site::with_memory_cache("karat.test", config, pool);
        Ctx::new(
            std::sync::Arc::new(site),
            request,
            std::sync::Arc::new(crate::SystemClock),
            std::sync::Arc::new(crate::SingleDoc::new("System Settings")),
        )
    }

    fn url(c: &SiteConfig, r: &RequestHead, uri: Option<&str>) -> String {
        url_for(c, "oracle.localhost", r, uri)
    }

    #[test]
    fn slug_and_quote() {
        assert_eq!(slug("KT Simple"), "kt-simple");
        assert_eq!(slug("Sales Invoice Item"), "sales-invoice-item");
        assert_eq!(quote("KT Single", ""), "KT%20Single");
        assert_eq!(quote("a/b%c?d", ""), "a%2Fb%25c%3Fd");
        assert_eq!(quote("é_x.y-z~", ""), "%C3%A9_x.y-z~");
        assert_eq!(quoted("a b/c?d=e'"), "a%20b/c?d=e'");
    }

    #[test]
    fn form_url_uses_request_host() {
        let c = conf(serde_json::json!({}));
        let r = req(&[("host", "oracle.localhost")]);
        let form = |dt: &str, name: Option<&str>| url(&c, &r, Some(&form_uri(dt, name)));
        assert_eq!(
            form("KT Simple", Some("90v8hqgeai")),
            "http://oracle.localhost/desk/kt-simple/90v8hqgeai"
        );
        assert_eq!(
            form("KT Single", Some("KT Single")),
            "http://oracle.localhost/desk/kt-single/KT%20Single"
        );
        let u = form("KT Submittable", Some("KTS-00008"));
        assert_eq!(
            link_html(&u, "KT Submittable", Some("KTS-00008"), None),
            "<a href=\"http://oracle.localhost/desk/kt-submittable/KTS-00008\">KTS-00008</a>"
        );
        let u = form("KT Simple", None);
        assert_eq!(
            link_html(&u, "KT Simple", None, None),
            "<a href=\"http://oracle.localhost/desk/kt-simple\">KT Simple</a>"
        );
        assert_eq!(
            link_html("u", "D", Some("n"), Some("L")),
            "<a href=\"u\">L</a>"
        );
        let https = req(&[("host", "h.example:8443"), ("x-forwarded-proto", "https")]);
        assert_eq!(url(&c, &https, Some("/x")), "https://h.example:8443/x");
    }

    #[test]
    fn url_from_config() {
        let h = req(&[("host", "h")]);
        let o = req(&[("host", "oracle.localhost")]);
        let c = conf(serde_json::json!({"host_name": "erp.example"}));
        assert_eq!(url(&c, &h, Some("/desk")), "http://erp.example/desk");
        let c = conf(serde_json::json!({"host_name": "", "hostname": "https://b.example"}));
        assert_eq!(url(&c, &h, Some("/d")), "https://b.example/d");
        let c = conf(serde_json::json!({"http_port": 8000}));
        assert_eq!(url(&c, &o, None), "http://oracle.localhost:8000");
        let c = conf(serde_json::json!({"http_port": 8000, "restart_supervisor_on_update": 1}));
        assert_eq!(url(&c, &o, None), "http://oracle.localhost");
        let c = conf(serde_json::json!({"developer_mode": 1, "webserver_port": 8001}));
        assert_eq!(
            url(&c, &req(&[("host", "h:9000")]), Some("/a")),
            "http://h:9000/a"
        );
        assert_eq!(url(&c, &h, Some("/a")), "http://h:8001/a");
        // Without a request Host: http(s)://<site>.
        let c = conf(serde_json::json!({"ssl_certificate": "/x.pem"}));
        assert_eq!(url(&c, &req(&[]), Some("/a")), "https://oracle.localhost/a");
        assert_eq!(url(&c, &req(&[]), Some("https://x/y")), "https://x/y");
        let c =
            conf(serde_json::json!({"wildcard": {"domain": "localhost", "ssl_certificate": "x"}}));
        assert_eq!(url(&c, &req(&[]), None), "https://oracle.localhost");
        let c = conf(serde_json::json!({}));
        assert_eq!(url(&c, &req(&[]), None), "http://oracle.localhost");
    }

    /// The address of `get_site_url` for the different config keys.
    #[tokio::test]
    async fn site_url_without_header() {
        let cases = [
            (serde_json::json!({}), "http://karat.test/a"),
            (
                serde_json::json!({"host_name": "erp.example"}),
                "http://erp.example/a",
            ),
            (
                serde_json::json!({"hostname": "https://b.example:8443"}),
                "https://b.example:8443/a",
            ),
            (
                serde_json::json!({"ssl_certificate": "/x.pem"}),
                "https://karat.test/a",
            ),
            (
                serde_json::json!({"wildcard": {"domain": ".test", "ssl_certificate": "x"}}),
                "https://karat.test/a",
            ),
            (
                serde_json::json!({"http_port": 8000}),
                "http://karat.test:8000/a",
            ),
            (
                serde_json::json!({"developer_mode": 1, "webserver_port": 8001}),
                "http://karat.test:8001/a",
            ),
        ];
        for (config, want) in cases {
            for headers in [
                &[][..],
                &[("host", "lain.example"), ("x-forwarded-proto", "https")][..],
            ] {
                let ctx = ctx(conf(config.clone()), req(headers));
                assert_eq!(get_site_url(&ctx, Some("/a")), want, "{config} {headers:?}");
            }
        }
    }

    /// Golden `urllib.parse.urljoin` CPython 3.14 (`tests/m6s12_urljoin_golden.py`).
    #[test]
    fn urljoin_python() {
        let golden = include_str!("../tests/m6s12_urljoin_golden.json");
        let golden: Vec<[String; 3]> = serde_json::from_str(golden).unwrap();
        assert!(golden.len() > 200);
        for [base, url, want] in &golden {
            assert_eq!(&urljoin(base, url), want, "{base:?} {url:?}");
        }
    }

    #[test]
    fn port_in_url() {
        assert!(url_contains_port("http://h:80"));
        assert!(!url_contains_port("http://h"));
    }
}
