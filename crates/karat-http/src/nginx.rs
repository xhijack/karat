//! Lapisan depan yang meniru nginx oracle (`/etc/nginx/conf.d/frappe.conf`, nginx 1.26.3). Di oracle, nginx
//! menjawab sebagian request sebelum Frappe (www §2.1, §2.13); Karat tidak punya nginx, jadi perilaku yang
//! terlihat dari luar ditiru di sini:
//!
//! | nginx | Karat |
//! | --- | --- |
//! | `location /assets { try_files $uri =404; }` | [`crate::static_files`] dari `KARAT_ASSETS` |
//! | `location ~ ^/protected/(.*) { internal; }` | 404 halaman nginx |
//! | `location /socket.io` | diteruskan ke route realtime |
//! | `location /`: `rewrite ^(.+)/$ $1 permanent;`, `^(.+)/index\.html$`, `^(.+)\.html$` | 301 halaman nginx, `Location` relatif (`absolute_redirect off`) + query |
//! | `location ~ ^/files/.*.(htm\|html\|svg\|xml)`: `Content-disposition: attachment` | idem, tanpa rewrite |
//! | `try_files /<site>/public/$uri @webserver` | file publik site (`<sites>/<site>/public/...`), selain itu siklus Frappe |
//! | `include snippets/security_headers.conf` (`add_header ... always`) | [`security_headers`] di semua respons |
//! | `client_max_body_size 50m;` (tingkat `server`) | `Content-Length` > 50 MiB: 413 halaman nginx + `Connection: close` di semua location kecuali `/protected` (404 lebih dulu); body chunked > 50 MiB ke siklus Frappe: 413 nginx dari [`crate::pipeline`] (K-G3-8) |
//! | `set_real_ip_from 127.0.0.1; real_ip_header X-Forwarded-For;` + `proxy_set_header X-Forwarded-For $remote_addr` (`@webserver`) / `$proxy_add_x_forwarded_for` (`/socket.io`) | [`remote_addr`], header ditimpa sebelum siklus Frappe |
//!
//! URI dinormalisasi seperti `ngx_http_parse_complex_uri` (decode `%XX`, `merge_slashes`, `.`/`..`) hanya
//! untuk pemilihan location dan path file; siklus Frappe menerima URI mentah, sama seperti `proxy_pass` tanpa
//! URI di oracle. gzip on-the-fly dan header `Server`/`Vary` tidak ditiru (DEV-10).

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

/// `snippets/security_headers.conf` oracle, urutan sesuai file.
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

/// `client_max_body_size 50m` server oracle (`/etc/nginx/conf.d/frappe.conf`): batas body dalam byte. nginx
/// (`ngx_http_core_find_config_phase`) menolak `content_length_n > client_max_body_size` dengan 413 sebelum proxy
/// (K-G3-8; System Settings `max_file_size` > 50 MB tidak menaikkannya).
pub const CLIENT_MAX_BODY_SIZE: usize = 50 * 1024 * 1024;

/// 413 nginx "client intended to send too large body": halaman error nginx, koneksi ditutup (`Connection: close`,
/// `r->keepalive = 0`). Bentuk dari oracle (POST `Content-Length: 52428801` tanpa sesi, body 176 byte).
pub fn too_large() -> Response {
    let mut res = error_page(StatusCode::PAYLOAD_TOO_LARGE);
    res.headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("close"));
    res
}

/// Halaman error bawaan nginx (`ngx_http_special_response_handler`, `server_tokens off`).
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
        504 => "Gateway Time-out",
        _ => status.canonical_reason().unwrap_or(""),
    };
    let code = status.as_u16();
    format!(
        "<html>\r\n<head><title>{code} {reason}</title></head>\r\n<body>\r\n<center><h1>{code} {reason}</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n"
    )
}

/// Respons halaman error nginx: `Content-Type: text/html` tanpa charset.
pub fn error_page(status: StatusCode) -> Response {
    let mut res = Response::new(Body::from(error_body(status)));
    *res.status_mut() = status;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html"));
    res
}

/// `add_header ... always` dari `security_headers.conf`, ditambahkan di akhir header semua respons.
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

/// Normalisasi URI gaya `ngx_http_parse_complex_uri`: decode `%XX`, gabung slash, buang `.`, `..` naik satu
/// segmen. None bila tidak valid (nginx 400): `%` tanpa dua digit hex, `%00`, atau `..` melewati root.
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

/// Rewrite `location /` oracle (berhenti di aturan pertama yang cocok, `permanent`):
/// `^(.+)/$`, `^(.+)/index\.html$`, `^(.+)\.html$`. Mengembalikan `$1`.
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

/// Escape capture rewrite di `Location` bila URI asli memuat `%` (nginx `quoted_uri`); set karakter diamati di
/// oracle: kontrol, spasi, `"`, `#`, `%`, dan byte >= 0x7F.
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

/// `location ~ ^/files/.*.(htm|html|svg|xml)` (regex tanpa jangkar akhir).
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

/// Middleware lapisan nginx. Dipasang di luar router (`crate::app`).
pub async fn front(State(state): State<AppState>, req: Request, next: Next) -> Response {
    // Body tidak `Sync`: pisahkan supaya hanya bagian kepala yang dipinjam melewati await.
    let (parts, body) = req.into_parts();
    // NFR-4: site request (resolusi sama dengan siklus Frappe) di span, juga untuk respons yang dijawab lapisan
    // ini. `user` tetap kosong di sini: nginx oracle tidak mengautentikasi.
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
    // `client_max_body_size 50m`: diperiksa sesudah pemilihan location (`internal` 404 lebih dulu), sebelum rewrite
    // 301, aset, dan proxy (K-G3-8).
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
    // `@webserver`: `proxy_set_header X-Forwarded-For $remote_addr`. Frappe (`auth.py:set_request_ip`) memercayai
    // header ini, jadi nilai dari klien tidak boleh sampai ke siklus Frappe (temuan review SEC-3).
    let mut parts = parts;
    set_forwarded_for(&mut parts.headers, remote, false);
    next.run(Request::from_parts(parts, body)).await
}

/// Alamat peer TCP koneksi (`ConnectInfo` dari [`crate::serve`]).
fn peer_ip(parts: &Parts) -> Option<IpAddr> {
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
}

/// `$remote_addr` nginx oracle: alamat peer TCP; bila peer `127.0.0.1` (`set_real_ip_from 127.0.0.1`), modul realip
/// (`real_ip_header X-Forwarded-For; real_ip_recursive off;`, `ngx_http_get_forwarded_addr_internal`) memakai
/// alamat terakhir `X-Forwarded-For` (token setelah spasi/koma terakhir, `addr` atau `addr:port`); token yang
/// bukan alamat membuat `$remote_addr` tetap alamat peer. None bila peer tidak diketahui (uji in-process).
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

/// Tulis `X-Forwarded-For` untuk upstream: `$remote_addr`, atau (`append`, `$proxy_add_x_forwarded_for`) nilai
/// klien ditambah `, $remote_addr`. Tanpa alamat peer (uji in-process) header klien dibuang, termasuk
/// `Remote-Addr`, supaya tidak pernah dipercaya `set_request_ip`.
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

/// `<sites>/<site>/public<uri>` untuk site request ini (resolusi sama dengan siklus Frappe), atau None.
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

/// `location /assets { try_files $uri =404; }` dengan root `sites/`: `/assets/<rel>` -> `KARAT_ASSETS/<rel>`.
async fn assets(state: &AppState, parts: &Parts, uri: &str) -> Response {
    let rel = match uri.strip_prefix("/assets/") {
        Some(r) if !r.is_empty() && !r.ends_with('/') => r,
        _ => return error_page(StatusCode::NOT_FOUND),
    };
    let path = state.assets.join(rel);
    match static_files::stat_file(&path).await {
        Some(stamp) => static_files::serve(&parts.method, &parts.headers, &path, uri, stamp).await,
        None => error_page(StatusCode::NOT_FOUND),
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

    /// SEC-3: `$remote_addr` nginx oracle. Peer selain `127.0.0.1` tidak bisa dipalsukan lewat header.
    #[test]
    fn remote_addr_seperti_realip_nginx() {
        let docker: IpAddr = "10.0.2.1".parse().unwrap();
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(remote_addr(Some(docker), &xff(&["6.6.6.6"])), Some(docker));
        assert_eq!(remote_addr(Some(docker), &xff(&[])), Some(docker));
        // set_real_ip_from 127.0.0.1, real_ip_recursive off: alamat terakhir.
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
        // Hanya 127.0.0.1 yang dipercaya, bukan ::1.
        let v6lo: IpAddr = "::1".parse().unwrap();
        assert_eq!(remote_addr(Some(v6lo), &xff(&["1.2.3.4"])), Some(v6lo));
        assert_eq!(remote_addr(None, &xff(&["1.2.3.4"])), None);
    }

    #[test]
    fn x_forwarded_for_ditimpa_atau_ditambah() {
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
    fn halaman_error_nginx_panjang_sama_oracle() {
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
    fn normalisasi_uri() {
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
    fn rewrite_seperti_oracle() {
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
    fn escape_location_seperti_oracle() {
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
