//! The front layer that mimics the oracle's nginx (`/etc/nginx/conf.d/frappe.conf`, nginx 1.26.3). In the oracle, nginx
//! answers some requests before Frappe (www §2.1, §2.13); Karat has no nginx, so the behaviour
//! visible from outside is replicated here:
//!
//! | nginx | Karat |
//! | --- | --- |
//! | `location /assets { try_files $uri =404; }` | [`crate::static_files`] from `KARAT_ASSETS` or the embedded bundle |
//! | `location ~ ^/protected/(.*) { internal; }` | the nginx 404 page |
//! | `location /socket.io` | passed to the realtime route |
//! | `location /`: `rewrite ^(.+)/$ $1 permanent;`, `^(.+)/index\.html$`, `^(.+)\.html$` | the nginx 301 page, relative `Location` (`absolute_redirect off`) + query |
//! | `location ~ ^/files/.*.(htm\|html\|svg\|xml)`: `Content-disposition: attachment` | the same, without rewrites |
//! | `try_files /<site>/public/$uri @webserver` | public site files (`<sites>/<site>/public/...`), otherwise the Frappe cycle |
//! | `include snippets/security_headers.conf` (`add_header ... always`) | [`security_headers`] in all responses |
//! | `client_max_body_size 50m;` (level `server`) | `Content-Length` > 50 MiB: the nginx 413 page + `Connection: close` in all locations except `/protected` (404 first); a chunked body > 50 MiB to the Frappe cycle: the nginx 413 from [`crate::pipeline`] (K-G3-8) |
//! | `set_real_ip_from 127.0.0.1; real_ip_header X-Forwarded-For;` + `proxy_set_header X-Forwarded-For $remote_addr` (`@webserver`) / `$proxy_add_x_forwarded_for` (`/socket.io`) | [`remote_addr`], the header is overwritten before the Frappe cycle |
//!
//! The URI is normalised like `ngx_http_parse_complex_uri` (decode `%XX`, `merge_slashes`, `.`/`..`) only to choose the
//! location and the file path; the Frappe cycle receives the raw URI, same as `proxy_pass` without a URI in the oracle.
//! On-the-fly gzip and the `Server` header are not replicated (DEV-10); bundle assets are sent as gz (DEV-64).

use crate::site::{is_valid_site_name, site_name_from_headers};
use crate::state::AppState;
use crate::static_files;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

/// The oracle's `snippets/security_headers.conf`, in file order.
pub const SECURITY_HEADERS: [(&str, &str); 5] = [
    ("x-frame-options", "SAMEORIGIN"),
    (
        "strict-transport-security",
        "max-age=63072000; includeSubDomains; preload",
    ),
    ("x-content-type-options", "nosniff"),
    ("x-xss-protection", "1; mode=block"),
    (
        "referrer-policy",
        "same-origin, strict-origin-when-cross-origin",
    ),
];

/// `client_max_body_size 50m` of the oracle server (`/etc/nginx/conf.d/frappe.conf`): the body limit in bytes. nginx
/// (`ngx_http_core_find_config_phase`) rejects `content_length_n > client_max_body_size` with 413 before the proxy
/// (K-G3-8; a System Settings `max_file_size` > 50 MB does not raise it).
pub const CLIENT_MAX_BODY_SIZE: usize = 50 * 1024 * 1024;

/// The nginx 413 "client intended to send too large body": the nginx error page, the connection is closed
/// (`Connection: close`, `r->keepalive = 0`). The shape comes from the oracle (POST `Content-Length: 52428801` without
/// a session, body of 176 bytes).
pub fn too_large() -> Response {
    let mut res = error_page(StatusCode::PAYLOAD_TOO_LARGE);
    res.headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("close"));
    res
}

/// The built-in nginx error page (`ngx_http_special_response_handler`, `server_tokens off`).
pub fn error_body(status: StatusCode) -> String {
    let reason = match status.as_u16() {
        301 => "Moved Permanently",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Not Allowed",
        408 => "Request Time-out",
        412 => "Precondition Failed",
        413 => "Request Entity Too Large",
        416 => "Requested Range Not Satisfiable",
        503 => "Service Temporarily Unavailable",
        504 => "Gateway Time-out",
        _ => status.canonical_reason().unwrap_or(""),
    };
    let code = status.as_u16();
    format!(
        "<html>\r\n<head><title>{code} {reason}</title></head>\r\n<body>\r\n<center><h1>{code} {reason}</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n"
    )
}

/// An nginx error page response: `Content-Type: text/html` without charset.
pub fn error_page(status: StatusCode) -> Response {
    let mut res = Response::new(Body::from(error_body(status)));
    *res.status_mut() = status;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html"));
    res
}

/// `add_header ... always` from `security_headers.conf`, added at the end of the headers of all responses.
pub async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    for (name, value) in SECURITY_HEADERS {
        res.headers_mut().append(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    res
}

/// URI normalisation in the style of `ngx_http_parse_complex_uri`: decode `%XX`, merge slashes, drop `.`, `..` goes up
/// one segment. None if invalid (nginx 400): `%` without two hex digits, `%00`, or `..` past the root.
pub fn normalize_uri(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.first() != Some(&b'/') {
        return None;
    }
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let h = hex(*bytes.get(i + 1)?)?;
            let l = hex(*bytes.get(i + 2)?)?;
            let b = h * 16 + l;
            if b == 0 {
                return None;
            }
            decoded.push(b);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8_lossy(&decoded).into_owned();
    let mut segments: Vec<&str> = Vec::new();
    let parts: Vec<&str> = decoded.split('/').collect();
    let last = parts.len().saturating_sub(1);
    let mut trailing = false;
    for (idx, seg) in parts.iter().enumerate() {
        match *seg {
            "" => {
                if idx == last && idx > 0 {
                    trailing = true;
                }
            }
            "." => {
                if idx == last {
                    trailing = true;
                }
            }
            ".." => {
                segments.pop()?;
                if idx == last {
                    trailing = true;
                }
            }
            s => segments.push(s),
        }
    }
    let mut out = String::with_capacity(decoded.len());
    for s in &segments {
        out.push('/');
        out.push_str(s);
    }
    if trailing || segments.is_empty() {
        out.push('/');
    }
    Some(out)
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// The rewrites of the oracle's `location /` (stops at the first rule that matches, `permanent`):
/// `^(.+)/$`, `^(.+)/index\.html$`, `^(.+)\.html$`. Returns `$1`.
pub fn rewrite_target(uri: &str) -> Option<&str> {
    if uri.len() > 1
        && let Some(stem) = uri.strip_suffix('/')
    {
        return Some(stem);
    }
    if let Some(stem) = uri.strip_suffix("/index.html")
        && !stem.is_empty()
    {
        return Some(stem);
    }
    if let Some(stem) = uri.strip_suffix(".html")
        && !stem.is_empty()
    {
        return Some(stem);
    }
    None
}

/// Escape the rewrite capture in `Location` if the original URI contains `%` (nginx `quoted_uri`); the character set
/// was observed in the oracle: control characters, space, `"`, `#`, `%`, and bytes >= 0x7F.
fn escape_location(target: &str, raw: &str) -> String {
    if !raw.contains('%') {
        return target.to_owned();
    }
    let mut out = String::with_capacity(target.len());
    for b in target.bytes() {
        if b <= 0x20 || b >= 0x7f || matches!(b, b'"' | b'#' | b'%') {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(char::from(b));
        }
    }
    out
}

/// `location ~ ^/files/.*.(htm|html|svg|xml)` (a regex without an end anchor).
fn is_files_markup(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("/files/") else {
        return false;
    };
    (1..rest.len()).any(|i| {
        rest.is_char_boundary(i)
            && ["htm", "svg", "xml"]
                .iter()
                .any(|ext| rest[i..].starts_with(ext))
    })
}

/// Middleware of the nginx layer. Installed outside the router (`crate::app`).
pub async fn front(State(state): State<AppState>, req: Request, next: Next) -> Response {
    // The body is not `Sync`: split it off so that only the head is borrowed across the await.
    let (parts, body) = req.into_parts();
    // NFR-4: the site of the request (same resolution as the Frappe cycle) in the span, also for responses answered by
    // this layer. `user` stays empty here: the oracle's nginx does not authenticate.
    let authority = parts.uri.authority().map(|a| a.as_str());
    let site = site_name_from_headers(&parts.headers, authority, &state.server_name);
    tracing::Span::current().record("site", site.as_str());
    let raw = parts.uri.path().to_owned();
    let Some(uri) = normalize_uri(&raw) else {
        return error_page(StatusCode::BAD_REQUEST);
    };
    if uri.starts_with("/protected/") {
        return error_page(StatusCode::NOT_FOUND);
    }
    // `client_max_body_size 50m`: checked after the location is chosen (`internal` 404 first), before the 301
    // rewrites, assets, and the proxy (K-G3-8).
    if parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .is_some_and(|n| n > CLIENT_MAX_BODY_SIZE as u64)
    {
        return too_large();
    }
    if uri.starts_with("/assets") {
        return assets(&state, &parts, &uri).await;
    }
    let remote = remote_addr(peer_ip(&parts), &parts.headers);
    if uri.starts_with("/socket.io") {
        // `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for`.
        let mut parts = parts;
        set_forwarded_for(&mut parts.headers, remote, true);
        return next.run(Request::from_parts(parts, body)).await;
    }

    let files_markup = is_files_markup(&uri);
    if !files_markup && let Some(target) = rewrite_target(&uri) {
        let mut location = escape_location(target, &raw);
        if let Some(q) = parts.uri.query().filter(|q| !q.is_empty()) {
            location.push('?');
            location.push_str(q);
        }
        let mut res = error_page(StatusCode::MOVED_PERMANENTLY);
        if let Ok(v) = HeaderValue::from_str(&location) {
            res.headers_mut().insert(header::LOCATION, v);
        }
        return res;
    }

    // try_files /<site>/public/$uri @webserver
    if let Some(path) = site_public_path(&state, &site, &uri)
        && let Some(stamp) = static_files::stat_file(&path).await
    {
        let mut res = static_files::serve(&parts.method, &parts.headers, &path, &uri, stamp).await;
        if files_markup {
            res.headers_mut().insert(
                HeaderName::from_static("content-disposition"),
                HeaderValue::from_static("attachment"),
            );
        }
        return res;
    }
    // `@webserver`: `proxy_set_header X-Forwarded-For $remote_addr`. Frappe (`auth.py:set_request_ip`) trusts
    // this header, so a value from the client must not reach the Frappe cycle (review finding SEC-3).
    let mut parts = parts;
    set_forwarded_for(&mut parts.headers, remote, false);
    next.run(Request::from_parts(parts, body)).await
}

/// The TCP peer address of the connection (`ConnectInfo` from [`crate::serve`]).
fn peer_ip(parts: &Parts) -> Option<IpAddr> {
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
}

/// `$remote_addr` of the oracle's nginx: the TCP peer address; if the peer is `127.0.0.1`
/// (`set_real_ip_from 127.0.0.1`), the realip module (`real_ip_header X-Forwarded-For; real_ip_recursive off;`,
/// `ngx_http_get_forwarded_addr_internal`) uses the last address of `X-Forwarded-For` (the token after the last
/// space/comma, `addr` or `addr:port`); a token that is not an address leaves `$remote_addr` at the peer address. None
/// if the peer is unknown (in-process tests).
pub fn remote_addr(peer: Option<IpAddr>, headers: &HeaderMap) -> Option<IpAddr> {
    let peer = peer?;
    if peer != IpAddr::V4(Ipv4Addr::LOCALHOST) {
        return Some(peer);
    }
    let joined = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ");
    let last = joined
        .trim_end_matches([' ', ','])
        .rsplit([' ', ','])
        .next()
        .unwrap_or("");
    Some(parse_addr_port(last).unwrap_or(peer))
}

/// `ngx_parse_addr_port`: `1.2.3.4`, `1.2.3.4:80`, `::1`, `[::1]:80`, `[::1]`.
fn parse_addr_port(s: &str) -> Option<IpAddr> {
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Ok(sa) = s.parse::<SocketAddr>() {
        return Some(sa.ip());
    }
    s.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
}

/// Write `X-Forwarded-For` for upstream: `$remote_addr`, or (`append`, `$proxy_add_x_forwarded_for`) the client
/// value plus `, $remote_addr`. Without a peer address (in-process tests) the client headers are dropped, including
/// `Remote-Addr`, so that `set_request_ip` never trusts them.
fn set_forwarded_for(headers: &mut HeaderMap, remote: Option<IpAddr>, append: bool) {
    let xff = HeaderName::from_static("x-forwarded-for");
    let Some(remote) = remote else {
        headers.remove(&xff);
        headers.remove("remote-addr");
        return;
    };
    let client = headers
        .get_all(&xff)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ");
    let value = if append && !client.is_empty() {
        format!("{client}, {remote}")
    } else {
        remote.to_string()
    };
    headers.remove(&xff);
    if let Ok(v) = HeaderValue::from_str(&value) {
        headers.insert(xff, v);
    }
}

/// `<sites>/<site>/public<uri>` for the site of this request (same resolution as the Frappe cycle), or None.
fn site_public_path(state: &AppState, site: &str, uri: &str) -> Option<PathBuf> {
    if uri.ends_with('/') {
        return None;
    }
    if !is_valid_site_name(site) || !state.sites.exists(site) {
        return None;
    }
    let rel = uri.trim_start_matches('/');
    if rel.is_empty() {
        return None;
    }
    Some(state.sites.sites_path().join(site).join("public").join(rel))
}

/// `location /assets { try_files $uri =404; }` with root `sites/`: `/assets/<rel>` -> `KARAT_ASSETS/<rel>` or
/// an entry of the embedded bundle.
async fn assets(state: &AppState, parts: &Parts, uri: &str) -> Response {
    match uri.strip_prefix("/assets/") {
        Some(rel) if !rel.is_empty() && !rel.ends_with('/') => {
            let (method, version, headers) = (&parts.method, parts.version, &parts.headers);
            static_files::serve_asset(method, version, headers, &state.assets, rel, uri).await
        }
        _ => error_page(StatusCode::NOT_FOUND),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xff(values: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in values {
            h.append("x-forwarded-for", HeaderValue::from_str(v).unwrap());
        }
        h
    }

    /// SEC-3: `$remote_addr` of the oracle's nginx. A peer other than `127.0.0.1` cannot be spoofed through a header.
    #[test]
    fn remote_addr_matches_nginx_realip() {
        let docker: IpAddr = "10.0.2.1".parse().unwrap();
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(remote_addr(Some(docker), &xff(&["6.6.6.6"])), Some(docker));
        assert_eq!(remote_addr(Some(docker), &xff(&[])), Some(docker));
        // set_real_ip_from 127.0.0.1, real_ip_recursive off: the last address.
        assert_eq!(
            remote_addr(Some(lo), &xff(&["6.6.6.6, 1.2.3.4"])),
            Some(ip("1.2.3.4"))
        );
        assert_eq!(
            remote_addr(Some(lo), &xff(&["1.2.3.4 ,, "])),
            Some(ip("1.2.3.4"))
        );
        assert_eq!(
            remote_addr(Some(lo), &xff(&["5.6.7.8:443"])),
            Some(ip("5.6.7.8"))
        );
        assert_eq!(
            remote_addr(Some(lo), &xff(&["[2001:db8::1]:80"])),
            Some(ip("2001:db8::1"))
        );
        assert_eq!(
            remote_addr(Some(lo), &xff(&["a", "2001:db8::2"])),
            Some(ip("2001:db8::2"))
        );
        assert_eq!(remote_addr(Some(lo), &xff(&["bukan-ip"])), Some(lo));
        assert_eq!(remote_addr(Some(lo), &xff(&[])), Some(lo));
        // Only 127.0.0.1 is trusted, not ::1.
        let v6lo: IpAddr = "::1".parse().unwrap();
        assert_eq!(remote_addr(Some(v6lo), &xff(&["1.2.3.4"])), Some(v6lo));
        assert_eq!(remote_addr(None, &xff(&["1.2.3.4"])), None);
    }

    #[test]
    fn x_forwarded_for_overwritten_or_appended() {
        let ip: IpAddr = "10.0.2.1".parse().unwrap();
        let mut h = xff(&["6.6.6.6", "7.7.7.7"]);
        h.insert("remote-addr", HeaderValue::from_static("8.8.8.8"));
        let mut a = h.clone();
        set_forwarded_for(&mut a, Some(ip), false);
        assert_eq!(a.get_all("x-forwarded-for").iter().count(), 1);
        assert_eq!(a.get("x-forwarded-for").unwrap(), "10.0.2.1");
        let mut b = h.clone();
        set_forwarded_for(&mut b, Some(ip), true);
        assert_eq!(
            b.get("x-forwarded-for").unwrap(),
            "6.6.6.6, 7.7.7.7, 10.0.2.1"
        );
        let mut c = h;
        set_forwarded_for(&mut c, None, false);
        assert!(c.get("x-forwarded-for").is_none() && c.get("remote-addr").is_none());
    }

    #[test]
    fn nginx_error_page_length_matches_oracle() {
        assert_eq!(error_body(StatusCode::NOT_FOUND).len(), 146);
        assert_eq!(error_body(StatusCode::MOVED_PERMANENTLY).len(), 162);
        assert_eq!(error_body(StatusCode::METHOD_NOT_ALLOWED).len(), 150);
        assert_eq!(error_body(StatusCode::RANGE_NOT_SATISFIABLE).len(), 190);
        // K-G3-8: `413 Request Entity Too Large` oracle, Content-Length 176.
        assert_eq!(error_body(StatusCode::PAYLOAD_TOO_LARGE).len(), 176);
        assert!(
            error_body(StatusCode::PAYLOAD_TOO_LARGE)
                .contains("<title>413 Request Entity Too Large</title>")
        );
    }

    #[test]
    fn uri_normalization() {
        assert_eq!(normalize_uri("/a//b/").as_deref(), Some("/a/b/"));
        assert_eq!(normalize_uri("/a/./b/").as_deref(), Some("/a/b/"));
        assert_eq!(normalize_uri("/assets/../login").as_deref(), Some("/login"));
        assert_eq!(normalize_uri("/a%2Fb/").as_deref(), Some("/a/b/"));
        assert_eq!(normalize_uri("//").as_deref(), Some("/"));
        assert_eq!(normalize_uri("/").as_deref(), Some("/"));
        assert_eq!(normalize_uri("/a/b/..").as_deref(), Some("/a/"));
        assert_eq!(normalize_uri("/../x"), None);
        assert_eq!(normalize_uri("/a%zz"), None);
        assert_eq!(normalize_uri("/a%00"), None);
    }

    #[test]
    fn rewrite_matches_oracle() {
        assert_eq!(rewrite_target("/desk/"), Some("/desk"));
        assert_eq!(rewrite_target("/"), None);
        assert_eq!(rewrite_target("/login"), None);
        assert_eq!(rewrite_target("/login.html"), Some("/login"));
        assert_eq!(rewrite_target("/x/index.html"), Some("/x"));
        assert_eq!(rewrite_target("/index.html"), Some("/index"));
        assert_eq!(rewrite_target("/a.HTML"), None);
        assert_eq!(rewrite_target("/a/b.html/"), Some("/a/b.html"));
    }

    #[test]
    fn escape_location_matches_oracle() {
        assert_eq!(escape_location("/desk x", "/desk%20x/"), "/desk%20x");
        assert_eq!(escape_location("/a?b", "/a%3Fb/"), "/a?b");
        assert_eq!(escape_location("/a'b<c", "/a%27b%3Cc/"), "/a'b<c");
        assert_eq!(escape_location("/a\"b", "/a%22b/"), "/a%22b");
        assert_eq!(escape_location("/\u{2713}", "/%E2%9C%93/"), "/%E2%9C%93");
        assert_eq!(escape_location("/a\"b", "/a\"b/"), "/a\"b");
    }

    #[test]
    fn location_files_markup() {
        assert!(is_files_markup("/files/a.html"));
        assert!(is_files_markup("/files/a.svg"));
        assert!(is_files_markup("/files/xhtm"));
        assert!(!is_files_markup("/files/a.png"));
        assert!(!is_files_markup("/files/htm"));
        assert!(!is_files_markup("/private/files/a.html"));
    }
}
