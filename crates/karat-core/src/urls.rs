//! URL absolut ke Desk: port `frappe/utils/data.py:get_url` (1967–2027), `get_host_name_from_request` (2034–2042),
//! `url_contains_port` (2045–2051), `get_link_to_form` (2063–2074), `get_url_to_form` (2136–2149), `quoted`
//! (2563–2568), dan `frappe/desk/utils.py:slug` (32–33). Dipakai pesan `LinkExistsError` hapus/cancel
//! (`model/delete_doc.py:raise_link_exists_exception`) dan "Amendment Not Allowed"
//! (`model/document.py:validate_amended_from`).

use crate::config::SiteConfig;
use crate::ctx::Ctx;
use crate::request::RequestHead;
use serde_json::Value as Json;

/// `frappe.desk.utils.slug(name)`: huruf kecil, spasi menjadi `-`.
pub fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// `urllib.parse.quote(s, safe)`: byte UTF-8 selain huruf/angka ASCII, `_.-~`, dan karakter `safe` menjadi `%XX`
/// (heksadesimal huruf besar).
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

/// `bool(x)` Python untuk nilai config JSON.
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

/// `str(x)` Python untuk nilai config (`str(port)`).
fn conf_text(v: &Json) -> Option<String> {
    match v {
        Json::String(s) if !s.is_empty() => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// `get_host_name_from_request()`: `request.host` (header Host, port bawaan skema dibuang Werkzeug) dengan
/// protokol `https://` hanya bila `X-Forwarded-Proto` persis `https`.
fn host_name_from_request(request: &RequestHead) -> Option<String> {
    let host = request.netloc().filter(|h| !h.is_empty())?;
    let protocol = if request.header("x-forwarded-proto") == Some("https") {
        "https://"
    } else {
        "http://"
    };
    Some(format!("{protocol}{host}"))
}

/// `url_contains_port(url)`: lebih dari satu `:`.
pub fn url_contains_port(url: &str) -> bool {
    url.split(':').count() > 2
}

/// `urllib.parse.urljoin(base, uri)` untuk `uri` relatif (bukan skema/netloc): path absolut mengganti path `base`,
/// path relatif digabung dengan direktori path `base`.
fn urljoin(base: &str, uri: &str) -> String {
    let (scheme, rest) = match base.split_once("://") {
        Some((s, r)) => (format!("{s}://"), r),
        None => (String::new(), base),
    };
    let (netloc, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if uri.starts_with("//") {
        return format!("{}{}", scheme.trim_end_matches("//"), uri);
    }
    if uri.starts_with('/') {
        return format!("{scheme}{netloc}{uri}");
    }
    let dir = match path.rfind('/') {
        Some(i) => &path[..=i],
        None => "/",
    };
    format!("{scheme}{netloc}{dir}{uri}")
}

/// `frappe.utils.get_url(uri)` (`full_address=False`, `allow_header_override=True`).
pub fn get_url(ctx: &Ctx, uri: Option<&str>) -> String {
    url_for(&ctx.site.config, &ctx.site.name, &ctx.request, uri)
}

/// Badan [`get_url`] tanpa `Ctx` (config site, nama site, request).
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

/// `get_url_to_form(doctype, name)`: `/desk/{quoted(slug(doctype))}/{quote(cstr(name), safe='')}` absolut.
pub fn get_url_to_form(ctx: &Ctx, doctype: &str, name: Option<&str>) -> String {
    get_url(ctx, Some(&form_uri(doctype, name)))
}

/// URI relatif form: `/desk/{quoted(slug(doctype))}[/{quote(name, safe='')}]`.
pub fn form_uri(doctype: &str, name: Option<&str>) -> String {
    match name.filter(|n| !n.is_empty()) {
        None => format!("/desk/{}", quoted(&slug(doctype))),
        Some(n) => format!("/desk/{}/{}", quoted(&slug(doctype)), quote(n, "")),
    }
}

/// `get_link_to_form(doctype, name, label)`: `<a href="{url}">{label}</a>`, label bawaan `name or _(doctype)`
/// (`_` identitas, S-MISC-05).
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

    fn url(c: &SiteConfig, r: &RequestHead, uri: Option<&str>) -> String {
        url_for(c, "oracle.localhost", r, uri)
    }

    #[test]
    fn slug_dan_quote() {
        assert_eq!(slug("KT Simple"), "kt-simple");
        assert_eq!(slug("Sales Invoice Item"), "sales-invoice-item");
        assert_eq!(quote("KT Single", ""), "KT%20Single");
        assert_eq!(quote("a/b%c?d", ""), "a%2Fb%25c%3Fd");
        assert_eq!(quote("é_x.y-z~", ""), "%C3%A9_x.y-z~");
        assert_eq!(quoted("a b/c?d=e'"), "a%20b/c?d=e'");
    }

    #[test]
    fn url_ke_form_memakai_host_request() {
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
    fn url_dari_config() {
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
        // Tanpa request Host: http(s)://<site>.
        let c = conf(serde_json::json!({"ssl_certificate": "/x.pem"}));
        assert_eq!(url(&c, &req(&[]), Some("/a")), "https://oracle.localhost/a");
        assert_eq!(url(&c, &req(&[]), Some("https://x/y")), "https://x/y");
        let c =
            conf(serde_json::json!({"wildcard": {"domain": "localhost", "ssl_certificate": "x"}}));
        assert_eq!(url(&c, &req(&[]), None), "https://oracle.localhost");
        let c = conf(serde_json::json!({}));
        assert_eq!(url(&c, &req(&[]), None), "http://oracle.localhost");
    }

    #[test]
    fn urljoin_python() {
        assert_eq!(urljoin("http://h", "/a/b"), "http://h/a/b");
        assert_eq!(urljoin("http://h/x/y", "/a"), "http://h/a");
        assert_eq!(urljoin("http://h/x/y", "a"), "http://h/x/a");
        assert_eq!(urljoin("http://h", "a"), "http://h/a");
        assert!(url_contains_port("http://h:80"));
        assert!(!url_contains_port("http://h"));
    }
}
