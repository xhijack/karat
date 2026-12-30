//! Serving private files `/private/files/**` (FR-API-6, M4-D9, stage S11): the Frappe side
//! `frappe/utils/response.py:send_private_file` (327-345, branch `X-Use-X-Accel-Redirect`, which is always active
//! because the oracle's nginx sends `X-Use-X-Accel-Redirect: True` to `@webserver`) and the nginx side that serves
//! `X-Accel-Redirect` (`/etc/nginx/conf.d/frappe.conf`:
//! `location ~ ^/protected/(.*) { internal; try_files /<site>/$1 =404; }`, nginx 1.26.3).
//!
//! The flow in Karat:
//!
//! 1. The handler `download_private_file` (`karat_desk::file_read`, because it needs the File permission hooks) calls
//!    [`send_private_file`]: an empty 200 response with the Frappe headers (`Cache-Control`, `Accept-Ranges`,
//!    `Content-Type`, `Content-Disposition` for [`FORCE_DOWNLOAD_EXTENSIONS`]) with the marker [`AccelRedirect`]
//!    (counterpart of the header `X-Accel-Redirect`, never sent to the client). The rejection
//!    `werkzeug.exceptions.Forbidden` is built by [`forbidden`] and marked with [`HttpException`] so that the pipeline
//!    rolls back like `except Exception` in `app.py:application`.
//! 2. The pipeline completes the Frappe cycle (`sync_database`, `process_response`: session cookie), then
//!    [`accel_redirect`] mimics nginx (`ngx_http_upstream_process_headers`): only upstream headers with `redirect`
//!    (`Content-Type`, `Set-Cookie`, `Content-Disposition`, `Cache-Control`, `Expires`, `Accept-Ranges`) are carried
//!    over to the internal redirect response; the URI is checked by `ngx_http_parse_unsafe_uri` (`..`, `\0`, repeated
//!    unescape; not safe = 404); methods other than HEAD become GET; the file `<sites>/<site>/<$1>` is served by
//!    [`crate::static_files::serve`] (nginx style ETag/Last-Modified, Range, 304, 412, 416). A file that does not exist
//!    becomes the nginx 404 page, which still carries `Cache-Control` and `Set-Cookie` (observed in the oracle, 12 Dec
//!    2026).
//!
//! Symlinks inside the site directory are followed like nginx `disable_symlinks off` (the default), same as public
//! `/files` ([`crate::static_files::stat_file`]); the path is built only from URI segments that passed the `..` check,
//! so it never leaves `<sites>/<site>/` lexically.

use crate::nginx;
use crate::static_files;
use crate::werkzeug;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use std::path::Path;

/// The path prefix answered by `download_private_file` (`app.py:application`).
pub const PRIVATE_FILES_PREFIX: &str = "/private/files/";

/// The `Forbidden` text of `download_private_file` (`utils/response.py:298-305`).
pub const FORBIDDEN_DESCRIPTION: &str = "You don't have permission to access this file";

/// The `Cache-Control` of `send_private_file`, X-Accel branch.
pub const PRIVATE_CACHE_CONTROL: &str = "private,max-age=3600,stale-while-revalidate=86400";

/// `utils/response.py:FORCE_DOWNLOAD_EXTENSIONS`.
pub const FORCE_DOWNLOAD_EXTENSIONS: [&str; 14] = [
    ".svg", ".svgz", ".html", ".htm", ".xhtml", ".xht", ".shtml", ".shtm", ".mhtml", ".mht",
    ".xml", ".xsl", ".xslt", ".swf",
];

/// The `X-Accel-Redirect` prefix (`path = "/protected/" + path`) and the location `^/protected/(.*)` of the oracle's
/// nginx.
const PROTECTED: &str = "/protected/";

/// Marks a `werkzeug.exceptions.HTTPException` response from a web handler: the pipeline answers it as
/// `e.get_response(environ)`, then rolls back (`app.py:application`, the `except` branch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpException;

/// Counterpart of the header `X-Accel-Redirect` that waits to be served by the nginx layer ([`accel_redirect`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccelRedirect {
    /// The header value (`quote(encode("/protected/" + path))`).
    pub uri: String,
    /// `false`: the file may not be served although it is on disk; nginx answers as for a missing file (404).
    /// Used by Karat for `file_url` matches that are not exactly equal (see `karat_desk::file_read`).
    pub serve: bool,
}

/// `raise Forbidden(description)` (the Werkzeug 403 HTML page) with the marker [`HttpException`].
pub fn forbidden(description: &str) -> Response {
    let mut res = werkzeug::response(StatusCode::FORBIDDEN, "Forbidden", description);
    res.extensions_mut().insert(HttpException);
    res
}

/// POSIX `os.path.join(a, b)` for two parts.
fn py_join(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        b.to_owned()
    } else if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

/// POSIX `os.path.splitext(p)[1]`: the last dot in the base name, not a dot at the start of the name.
pub fn splitext_ext(p: &str) -> &str {
    let base_start = p.rfind('/').map_or(0, |i| i + 1);
    let base = &p[base_start..];
    let Some(dot) = base.rfind('.') else {
        return "";
    };
    if base[..dot].chars().all(|c| c == '.') {
        return "";
    }
    &base[dot..]
}

/// `send_private_file(path, filename)`, X-Accel branch: `path` = the part of the request path after the first
/// `/private`, `private_path` = `frappe.local.conf.get("private_path", "private")`, `mimetype` =
/// `mimetypes.guess_type(filename)[0]`.
pub fn send_private_file(
    private_path: &str,
    path: &str,
    filename: &str,
    mimetype: Option<&str>,
    serve: bool,
) -> Response {
    let path = py_join(private_path, path.trim_matches('/'));
    let as_attachment =
        FORCE_DOWNLOAD_EXTENSIONS.contains(&splitext_ext(&path).to_lowercase().as_str());
    let uri = karat_core::urls::quote(&format!("{PROTECTED}{path}"), "/");
    let mut res = Response::new(Body::empty());
    let headers = res.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(PRIVATE_CACHE_CONTROL),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let ctype = mimetype.unwrap_or("application/octet-stream");
    if let Ok(v) = HeaderValue::from_str(ctype) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    if as_attachment {
        let cd = format!(
            "attachment; filename*=UTF-8''{}",
            karat_core::urls::quote(filename, "/")
        );
        if let Ok(v) = HeaderValue::from_str(&cd) {
            headers.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    res.extensions_mut().insert(AccelRedirect { uri, serve });
    res
}

/// `ngx_http_parse_unsafe_uri`: None if not safe (empty, starts with `?`, `..` as a segment, a null byte); a URI that
/// contains `%` is unescaped and then checked again (repeatedly). The part after the first `?` is args and is dropped.
pub fn parse_unsafe_uri(uri: &[u8]) -> Option<Vec<u8>> {
    let mut cur = uri.to_vec();
    loop {
        if cur.is_empty() || cur[0] == b'?' {
            return None;
        }
        if cur.len() > 1 && cur[0] == b'.' && cur[1] == b'.' && (cur.len() == 2 || cur[2] == b'/') {
            return None;
        }
        let mut quoted = false;
        let mut end = cur.len();
        let mut i = 0;
        while i < cur.len() {
            let ch = cur[i];
            let rest = cur.len() - i; // nginx's `len` before this character is read
            if ch == b'%' {
                quoted = true;
            } else if ch == b'?' {
                end = i;
                break;
            } else if ch == 0 {
                return None;
            } else if ch == b'/' && rest > 2 {
                let p0 = cur.get(i + 1).copied();
                let p1 = cur.get(i + 2).copied();
                if p0 == Some(b'.')
                    && p1 == Some(b'.')
                    && (rest == 3 || cur.get(i + 3) == Some(&b'/'))
                {
                    return None;
                }
            }
            i += 1;
        }
        cur.truncate(end);
        if !quoted {
            return Some(cur);
        }
        let next = unescape_uri(&cur);
        if next == cur {
            return Some(cur);
        }
        cur = next;
    }
}

/// `ngx_unescape_uri(..., 0)`: hexadecimal `%XX` becomes a byte; a `%` without two hexadecimal digits is left alone.
fn unescape_uri(s: &[u8]) -> Vec<u8> {
    let hex = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%'
            && let (Some(h), Some(l)) = (
                s.get(i + 1).copied().and_then(hex),
                s.get(i + 2).copied().and_then(hex),
            )
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// The upstream headers that nginx carries over to the X-Accel internal redirect response
/// (`ngx_http_upstream_headers_in` with the flag `redirect`), in their order of appearance.
const REDIRECT_HEADERS: [HeaderName; 6] = [
    header::CONTENT_TYPE,
    header::SET_COOKIE,
    header::CONTENT_DISPOSITION,
    header::CACHE_CONTROL,
    header::EXPIRES,
    header::ACCEPT_RANGES,
];

fn carried(res: &Response) -> Vec<(HeaderName, HeaderValue)> {
    let mut out = Vec::new();
    for (name, value) in res.headers() {
        if REDIRECT_HEADERS.contains(name) {
            out.push((name.clone(), value.clone()));
        }
    }
    out
}

/// Attach the carried over upstream headers to the nginx response. `with_type`: the upstream `Content-Type` replaces
/// the nginx MIME type (`ngx_http_set_content_type` does not overwrite an existing type). `with_ranges`: the upstream
/// `Accept-Ranges` is included (200 and 206; 304, 404, and 416 clear it,
/// `ngx_http_clear_accept_ranges`/`ngx_http_clean_header`).
fn apply_carried(
    res: &mut Response,
    carried: &[(HeaderName, HeaderValue)],
    with_type: bool,
    with_ranges: bool,
) {
    if with_type && let Some((_, v)) = carried.iter().find(|(n, _)| *n == header::CONTENT_TYPE) {
        res.headers_mut().insert(header::CONTENT_TYPE, v.clone());
    }
    for (name, value) in carried {
        if *name == header::CONTENT_TYPE || (*name == header::ACCEPT_RANGES && !with_ranges) {
            continue;
        }
        res.headers_mut().append(name.clone(), value.clone());
    }
}

/// The nginx 404 page after X-Accel (missing file, unsafe URI): the listed upstream headers are still included.
fn not_found(carried: &[(HeaderName, HeaderValue)]) -> Response {
    let mut res = nginx::error_page(StatusCode::NOT_FOUND);
    apply_carried(&mut res, carried, false, false);
    res
}

/// The nginx layer for Frappe responses that carry [`AccelRedirect`] (called by the pipeline after
/// `process_response`); other responses are returned as they are. `site_dir` = `<sites>/<site>`.
pub async fn accel_redirect(
    site_dir: &Path,
    method: &str,
    req_headers: &HeaderMap,
    res: Response,
) -> Response {
    let Some(accel) = res.extensions().get::<AccelRedirect>().cloned() else {
        return res;
    };
    let carried = carried(&res);
    let Some(uri) = parse_unsafe_uri(accel.uri.as_bytes()) else {
        tracing::warn!(uri = %accel.uri, "unsafe X-Accel-Redirect, answered 404 like nginx");
        return not_found(&carried);
    };
    let Some(rel) = uri.strip_prefix(PROTECTED.as_bytes()) else {
        return not_found(&carried);
    };
    if !accel.serve || rel.is_empty() {
        return not_found(&carried);
    }
    let rel = String::from_utf8_lossy(rel).into_owned();
    let path = site_dir.join(rel.trim_start_matches('/'));
    let Some(stamp) = static_files::stat_file(&path).await else {
        return not_found(&carried);
    };
    // Internal redirect: methods other than HEAD become GET.
    let method = if method == "HEAD" {
        Method::HEAD
    } else {
        Method::GET
    };
    // nginx: the response `Content-Type` = the upstream type (the MIME type of the URI extension only if upstream did
    // not send one), and that type is also used for every part of `multipart/byteranges`
    // (`ngx_http_range_multipart_header` replaces the response's `content_type` with
    // `multipart/byteranges; boundary=...`; review G3 B-1).
    let upstream_type = carried
        .iter()
        .find(|(n, _)| *n == header::CONTENT_TYPE)
        .and_then(|(_, v)| v.to_str().ok());
    let ty = upstream_type.unwrap_or_else(|| static_files::content_type(&rel));
    let mut out = static_files::serve_typed(&method, req_headers, &path, ty, stamp).await;
    let multipart = out
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/byteranges"));
    match out.status() {
        StatusCode::OK => apply_carried(&mut out, &carried, true, true),
        StatusCode::PARTIAL_CONTENT => apply_carried(&mut out, &carried, !multipart, true),
        // `ngx_http_filter_finalize_request(r, NULL, NGX_HTTP_PRECONDITION_FAILED)`: the upstream headers are not
        // included.
        StatusCode::PRECONDITION_FAILED => {}
        _ => apply_carried(&mut out, &carried, false, false),
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tmp_site(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("karat-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("private/files")).unwrap();
        d
    }

    #[test]
    fn splitext_posix() {
        assert_eq!(splitext_ext("private/files/a.tar.gz"), ".gz");
        assert_eq!(splitext_ext("private/files/.bashrc"), "");
        assert_eq!(splitext_ext("private/files/..x"), "");
        assert_eq!(splitext_ext("private/files/a."), ".");
        assert_eq!(splitext_ext("private/files.d/a"), "");
        assert_eq!(splitext_ext("a.SVG"), ".SVG");
    }

    /// `send_private_file`: the Frappe headers, a quoted `X-Accel-Redirect`, a forced attachment for markup extensions.
    #[test]
    fn header_send_private_file() {
        let res = send_private_file(
            "private",
            "/files/a b é.svg",
            "a b é.svg",
            Some("image/svg+xml"),
            true,
        );
        let h = res.headers();
        assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), PRIVATE_CACHE_CONTROL);
        assert_eq!(h.get(header::ACCEPT_RANGES).unwrap(), "bytes");
        assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "image/svg+xml");
        assert_eq!(
            h.get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename*=UTF-8''a%20b%20%C3%A9.svg"
        );
        let accel = res.extensions().get::<AccelRedirect>().unwrap();
        assert_eq!(accel.uri, "/protected/private/files/a%20b%20%C3%A9.svg");
        let txt = send_private_file("private", "/files/x.txt", "x.txt", None, true);
        assert_eq!(
            txt.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/octet-stream"
        );
        assert!(txt.headers().get(header::CONTENT_DISPOSITION).is_none());
        // `path.strip("/")` and `os.path.join` with another `private_path`.
        let r = send_private_file("/srv/priv/", "/files//x.TXT/", "x", None, true);
        assert_eq!(
            r.extensions().get::<AccelRedirect>().unwrap().uri,
            "/protected//srv/priv/files//x.TXT"
        );
    }

    /// Security: `..` (also encoded once or twice), a null byte, `?`, and an empty URI are rejected like
    /// `ngx_http_parse_unsafe_uri`; a single `.`, `...`, and a backslash are not path separators on POSIX.
    #[test]
    fn unsafe_uri_rejected() {
        let ok = |s: &str| parse_unsafe_uri(s.as_bytes()).map(|v| String::from_utf8(v).unwrap());
        assert_eq!(
            ok("/protected/private/files/a.txt").as_deref(),
            Some("/protected/private/files/a.txt")
        );
        assert_eq!(
            ok("/protected/private/files/a%20b.txt").as_deref(),
            Some("/protected/private/files/a b.txt")
        );
        for bad in [
            "",
            "?x",
            "..",
            "../x",
            "/protected/private/files/../../site_config.json",
            "/protected/private/files/..",
            "/protected/private/files/%2e%2e/%2e%2e/site_config.json",
            "/protected/private/files/%252e%252e/x",
            "/protected/private/files/..%2f..%2fsite_config.json",
            "/protected/private/files/a%00b",
        ] {
            assert_eq!(ok(bad), None, "{bad}");
        }
        assert_eq!(
            ok("/protected/private/files/a?b").as_deref(),
            Some("/protected/private/files/a")
        );
        assert_eq!(
            ok("/protected/private/files/./a").as_deref(),
            Some("/protected/private/files/./a")
        );
        assert_eq!(
            ok("/protected/private/files/.../a").as_deref(),
            Some("/protected/private/files/.../a")
        );
        assert_eq!(
            ok("/protected/private/files/..\\..\\site_config.json").as_deref(),
            Some("/protected/private/files/..\\..\\site_config.json")
        );
        assert_eq!(
            ok("/protected/private/files/a%zz").as_deref(),
            Some("/protected/private/files/a%zz")
        );
    }

    async fn body(res: Response) -> Vec<u8> {
        axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec()
    }

    fn frappe_res(rel: &str, serve: bool) -> Response {
        let mut res = send_private_file("private", rel, "x.txt", Some("text/plain"), serve);
        res.headers_mut().append(
            header::SET_COOKIE,
            HeaderValue::from_static("sid=Guest; Path=/"),
        );
        res.headers_mut()
            .insert("x-page-name", HeaderValue::from_static("tidak-dibawa"));
        res
    }

    /// 200 (two `Accept-Ranges`), HEAD, 206, 304, 412, 416, 404 for a missing file, and a Karat rejection
    /// (`serve: false`) follow the oracle headers (files.md 2.6; observed 12 Dec 2026).
    #[tokio::test]
    async fn x_accel_serving_matches_nginx() {
        let site = tmp_site("accel");
        std::fs::write(site.join("private/files/x.txt"), b"isi berkas privat").unwrap();
        let none = HeaderMap::new();
        let res = accel_redirect(&site, "POST", &none, frappe_res("/files/x.txt", true)).await;
        assert_eq!(res.status(), StatusCode::OK);
        let h = res.headers().clone();
        assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "text/plain");
        assert_eq!(h.get_all(header::ACCEPT_RANGES).iter().count(), 2);
        assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), PRIVATE_CACHE_CONTROL);
        assert!(h.get(header::SET_COOKIE).is_some() && h.get(header::ETAG).is_some());
        assert!(h.get("x-page-name").is_none());
        assert_eq!(body(res).await, b"isi berkas privat");

        let head = accel_redirect(&site, "HEAD", &none, frappe_res("/files/x.txt", true)).await;
        assert_eq!(head.status(), StatusCode::OK);
        assert!(body(head).await.is_empty());

        let mut range = HeaderMap::new();
        range.insert(header::RANGE, HeaderValue::from_static("bytes=0-3"));
        let r = accel_redirect(&site, "GET", &range, frappe_res("/files/x.txt", true)).await;
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(r.headers().get_all(header::ACCEPT_RANGES).iter().count(), 1);
        assert_eq!(body(r).await, b"isi ");

        // Review G3 B-1: multi-range = `multipart/byteranges; boundary=...` (not overwritten by the upstream type);
        // every part uses the upstream type, including `.csv` files, whose extension has a different MIME type in the
        // oracle's nginx.
        std::fs::write(site.join("private/files/y.csv"), b"a,b\n1,2\n").unwrap();
        for (rel, upstream) in [("/files/x.txt", "text/plain"), ("/files/y.csv", "text/csv")] {
            let mut res = send_private_file("private", rel, "y.csv", Some(upstream), true);
            res.headers_mut().append(
                header::SET_COOKIE,
                HeaderValue::from_static("sid=Guest; Path=/"),
            );
            let mut multi = HeaderMap::new();
            multi.insert(header::RANGE, HeaderValue::from_static("bytes=0-1,3-4"));
            let r = accel_redirect(&site, "GET", &multi, res).await;
            assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
            let ct = r
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap();
            let boundary = ct
                .strip_prefix("multipart/byteranges; boundary=")
                .unwrap()
                .to_owned();
            assert_eq!(r.headers().get_all(header::CONTENT_TYPE).iter().count(), 1);
            assert!(r.headers().get(header::SET_COOKIE).is_some());
            assert!(r.headers().get(header::CONTENT_RANGE).is_none());
            let text = String::from_utf8(body(r).await).unwrap();
            assert_eq!(
                text.matches(&format!("\r\nContent-Type: {upstream}\r\n"))
                    .count(),
                2,
                "{text}"
            );
            assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
        }

        let etag = h.get(header::ETAG).unwrap().clone();
        let mut inm = HeaderMap::new();
        inm.insert(header::IF_NONE_MATCH, etag);
        let r = accel_redirect(&site, "GET", &inm, frappe_res("/files/x.txt", true)).await;
        assert_eq!(r.status(), StatusCode::NOT_MODIFIED);
        assert!(r.headers().get(header::CONTENT_TYPE).is_none());
        assert!(r.headers().get(header::ACCEPT_RANGES).is_none());
        assert!(
            r.headers().get(header::SET_COOKIE).is_some()
                && r.headers().get(header::CACHE_CONTROL).is_some()
        );

        let mut im = HeaderMap::new();
        im.insert(header::IF_MATCH, HeaderValue::from_static("\"zz\""));
        let r = accel_redirect(&site, "GET", &im, frappe_res("/files/x.txt", true)).await;
        assert_eq!(r.status(), StatusCode::PRECONDITION_FAILED);
        assert!(
            r.headers().get(header::SET_COOKIE).is_none()
                && r.headers().get(header::CACHE_CONTROL).is_none()
        );

        let mut bad = HeaderMap::new();
        bad.insert(header::RANGE, HeaderValue::from_static("bytes=100-"));
        let r = accel_redirect(&site, "GET", &bad, frappe_res("/files/x.txt", true)).await;
        assert_eq!(r.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert!(r.headers().get(header::SET_COOKIE).is_some());
        assert!(r.headers().get(header::ACCEPT_RANGES).is_none());

        for res in [
            frappe_res("/files/hilang.txt", true),
            frappe_res("/files/x.txt", false),
        ] {
            let r = accel_redirect(&site, "GET", &none, res).await;
            assert_eq!(r.status(), StatusCode::NOT_FOUND);
            assert_eq!(r.headers().get(header::CONTENT_TYPE).unwrap(), "text/html");
            assert_eq!(
                r.headers().get(header::CACHE_CONTROL).unwrap(),
                PRIVATE_CACHE_CONTROL
            );
            assert!(r.headers().get(header::SET_COOKIE).is_some());
            assert!(r.headers().get(header::ACCEPT_RANGES).is_none());
        }
        // A directory is not a file (`try_files` without `/`).
        std::fs::create_dir_all(site.join("private/files/dir")).unwrap();
        let r = accel_redirect(&site, "GET", &none, frappe_res("/files/dir", true)).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        // A response without the marker is untouched.
        let plain = forbidden(FORBIDDEN_DESCRIPTION);
        assert!(plain.extensions().get::<HttpException>().is_some());
        let r = accel_redirect(&site, "GET", &none, plain).await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        let _ = std::fs::remove_dir_all(&site);
    }

    /// Security: traversal through a file name never leaves the site directory (rejected before touching the disk), an
    /// absolute path in the name stays relative to the site, and symlinks inside the site are followed like nginx
    /// `disable_symlinks off`.
    #[tokio::test]
    async fn traversal_absolute_and_symlink() {
        let site = tmp_site("trav");
        std::fs::write(
            site.join("site_config.json"),
            b"{\"db_password\": \"rahasia\"}",
        )
        .unwrap();
        let none = HeaderMap::new();
        for rel in [
            "/files/../../site_config.json",
            "/files/%2e%2e/%2e%2e/site_config.json",
            "/files/..%2f..%2fsite_config.json",
        ] {
            let r = accel_redirect(&site, "GET", &none, frappe_res(rel, true)).await;
            assert_eq!(r.status(), StatusCode::NOT_FOUND, "{rel}");
            assert!(
                !String::from_utf8_lossy(&body(r).await).contains("rahasia"),
                "{rel}"
            );
        }
        // `/private/files//etc/passwd`: `os.path.join` does not become absolute (`strip("/")`), nginx stays under the
        // site.
        let r = accel_redirect(&site, "GET", &none, frappe_res("/files//etc/passwd", true)).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        #[cfg(unix)]
        {
            std::fs::write(site.join("private/files/asli.txt"), b"asli").unwrap();
            std::os::unix::fs::symlink(
                site.join("private/files/asli.txt"),
                site.join("private/files/tautan.txt"),
            )
            .unwrap();
            let r =
                accel_redirect(&site, "GET", &none, frappe_res("/files/tautan.txt", true)).await;
            assert_eq!(r.status(), StatusCode::OK);
            assert_eq!(body(r).await, b"asli");
        }
        let _ = std::fs::remove_dir_all(&site);
    }

    /// The text of all source files under `dir` (recursive).
    fn source_texts(dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                source_texts(&path, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push(text);
            }
        }
    }

    /// Drift test for DEV-39 (K-G2-3, M4-D9): the allowlist `node_modules_paths` in `scripts/karat-env.sh` step 1b
    /// equals the runtime references `assets/frappe/node_modules/<path>` in `frappe/public/**` at the pinned tag
    /// (`reference/frappe`): every reference is covered by one entry (equal, or a file under a directory entry), and
    /// every entry is used by at least one reference. Build-time references `frappe/public/node_modules/...` in `.scss`
    /// (bundled by esbuild) are not runtime assets and do not count.
    #[test]
    fn node_modules_allowlist_matches_public_references() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let public = root.join("reference/frappe/frappe/public");
        if !public.exists() {
            eprintln!("reference/frappe does not exist, node_modules drift test skipped");
            return;
        }
        let env_sh = std::fs::read_to_string(root.join("scripts/karat-env.sh")).unwrap();
        let start = env_sh.find("node_modules_paths=(").unwrap() + "node_modules_paths=(".len();
        let end = start + env_sh[start..].find(')').unwrap();
        let allow: Vec<&str> = env_sh[start..end].split_whitespace().collect();
        assert!(!allow.is_empty());

        let mut texts = Vec::new();
        source_texts(&public, &mut texts);
        let needle = "assets/frappe/node_modules/";
        let mut refs: Vec<String> = Vec::new();
        for text in &texts {
            let mut rest = text.as_str();
            while let Some(i) = rest.find(needle) {
                let tail = &rest[i + needle.len()..];
                let len = tail
                    .find(|c: char| {
                        c == '"' || c == '\'' || c == '`' || c == ')' || c.is_whitespace()
                    })
                    .unwrap_or(tail.len());
                let r = tail[..len].trim_end_matches('/').to_owned();
                if !refs.contains(&r) {
                    refs.push(r);
                }
                rest = &tail[len..];
            }
        }
        refs.sort();
        let covers = |entry: &str, r: &str| r == entry || r.starts_with(&format!("{entry}/"));
        for r in &refs {
            assert!(
                allow.iter().any(|a| covers(a, r)),
                "node_modules/{r} referenced in frappe/public is not in the karat-env.sh allowlist"
            );
        }
        for a in &allow {
            assert!(
                refs.iter().any(|r| covers(a, r)),
                "allowlist entry {a} is not referenced by frappe/public (remove it from karat-env.sh and DEV-39)"
            );
        }
        assert!(refs.len() >= allow.len(), "{refs:?}");
    }
}
