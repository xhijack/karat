//! Penyajian berkas privat `/private/files/**` (FR-API-6, M4-D9, tahap S11): sisi Frappe
//! `frappe/utils/response.py:send_private_file` (327-345, cabang `X-Use-X-Accel-Redirect`, yang selalu aktif karena
//! nginx oracle mengirim `X-Use-X-Accel-Redirect: True` ke `@webserver`) dan sisi nginx yang melayani
//! `X-Accel-Redirect` (`/etc/nginx/conf.d/frappe.conf`: `location ~ ^/protected/(.*) { internal; try_files
//! /<site>/$1 =404; }`, nginx 1.26.3).
//!
//! Alur Karat:
//!
//! 1. Handler `download_private_file` (`karat_desk::file_read`, karena butuh hook izin File) memanggil
//!    [`send_private_file`]: respons 200 kosong ber-header Frappe (`Cache-Control`, `Accept-Ranges`, `Content-Type`,
//!    `Content-Disposition` untuk [`FORCE_DOWNLOAD_EXTENSIONS`]) dengan penanda [`AccelRedirect`] (padanan header
//!    `X-Accel-Redirect`, tidak pernah dikirim ke klien). Penolakan `werkzeug.exceptions.Forbidden` dibentuk
//!    [`forbidden`] dan diberi penanda [`HttpException`] supaya pipeline me-rollback seperti `except Exception`
//!    `app.py:application`.
//! 2. Pipeline menyelesaikan siklus Frappe (`sync_database`, `process_response`: cookie sesi), lalu
//!    [`accel_redirect`] meniru nginx (`ngx_http_upstream_process_headers`): hanya header upstream ber-`redirect`
//!    (`Content-Type`, `Set-Cookie`, `Content-Disposition`, `Cache-Control`, `Expires`, `Accept-Ranges`) dibawa ke
//!    respons internal redirect; URI diperiksa `ngx_http_parse_unsafe_uri` (`..`, `\0`, unescape berulang; tidak
//!    aman = 404); metode selain HEAD menjadi GET; berkas `<sites>/<site>/<$1>` dilayani
//!    [`crate::static_files::serve`] (ETag/Last-Modified gaya nginx, Range, 304, 412, 416). Berkas yang tidak ada
//!    menjadi halaman 404 nginx yang tetap membawa `Cache-Control` dan `Set-Cookie` (diamati di oracle 12 Des 2026).
//!
//! Symlink di dalam direktori site diikuti seperti nginx `disable_symlinks off` (bawaan), sama dengan `/files`
//! publik ([`crate::static_files::stat_file`]); path disusun hanya dari segmen URI yang sudah lolos pemeriksaan `..`,
//! jadi tidak pernah keluar dari `<sites>/<site>/` secara leksikal.

use crate::nginx;
use crate::static_files;
use crate::werkzeug;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use std::path::Path;

/// Prefix path yang dijawab `download_private_file` (`app.py:application`).
pub const PRIVATE_FILES_PREFIX: &str = "/private/files/";

/// Teks `Forbidden` `download_private_file` (`utils/response.py:298-305`).
pub const FORBIDDEN_DESCRIPTION: &str = "You don't have permission to access this file";

/// `Cache-Control` `send_private_file` cabang X-Accel.
pub const PRIVATE_CACHE_CONTROL: &str = "private,max-age=3600,stale-while-revalidate=86400";

/// `utils/response.py:FORCE_DOWNLOAD_EXTENSIONS`.
pub const FORCE_DOWNLOAD_EXTENSIONS: [&str; 14] = [
    ".svg", ".svgz", ".html", ".htm", ".xhtml", ".xht", ".shtml", ".shtm", ".mhtml", ".mht",
    ".xml", ".xsl", ".xslt", ".swf",
];

/// Prefix `X-Accel-Redirect` (`path = "/protected/" + path`) dan location `^/protected/(.*)` nginx oracle.
const PROTECTED: &str = "/protected/";

/// Penanda respons `werkzeug.exceptions.HTTPException` dari handler web: pipeline menjawabnya sebagai
/// `e.get_response(environ)` lalu rollback (`app.py:application`, cabang `except`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpException;

/// Padanan header `X-Accel-Redirect` yang menunggu dilayani lapisan nginx ([`accel_redirect`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccelRedirect {
    /// Nilai header (`quote(encode("/protected/" + path))`).
    pub uri: String,
    /// `false`: berkas tidak boleh disajikan walau ada di disk; nginx menjawab seperti berkas yang hilang (404).
    /// Dipakai Karat untuk pencocokan `file_url` yang tidak persis sama (lihat `karat_desk::file_read`).
    pub serve: bool,
}

/// `raise Forbidden(description)` (halaman HTML Werkzeug 403) dengan penanda [`HttpException`].
pub fn forbidden(description: &str) -> Response {
    let mut res = werkzeug::response(StatusCode::FORBIDDEN, "Forbidden", description);
    res.extensions_mut().insert(HttpException);
    res
}

/// `os.path.join(a, b)` POSIX untuk dua bagian.
fn py_join(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        b.to_owned()
    } else if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

/// `os.path.splitext(p)[1]` POSIX: titik terakhir di nama dasar, bukan titik di awal nama.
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

/// `send_private_file(path, filename)` cabang X-Accel: `path` = bagian path request sesudah `/private` pertama,
/// `private_path` = `frappe.local.conf.get("private_path", "private")`,
/// `mimetype` = `mimetypes.guess_type(filename)[0]`.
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

/// `ngx_http_parse_unsafe_uri`: None bila tidak aman (kosong, diawali `?`, `..` sebagai segmen, byte nol); URI yang
/// memuat `%` di-unescape lalu diperiksa ulang (berulang). Bagian sesudah `?` pertama adalah args dan dibuang.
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
            let rest = cur.len() - i; // `len` nginx sebelum karakter ini dibaca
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

/// `ngx_unescape_uri(..., 0)`: `%XX` heksadesimal menjadi byte; `%` tanpa dua digit heksadesimal dibiarkan.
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

/// Header upstream yang dibawa nginx ke respons internal redirect X-Accel (`ngx_http_upstream_headers_in` ber-flag
/// `redirect`), urutan kemunculannya dipertahankan.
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

/// Tempel header upstream yang dibawa ke respons nginx. `with_type`: `Content-Type` upstream menggantikan MIME nginx
/// (`ngx_http_set_content_type` tidak menimpa tipe yang sudah ada). `with_ranges`: `Accept-Ranges` upstream ikut
/// (200 dan 206; 304, 404, dan 416 membersihkannya, `ngx_http_clear_accept_ranges`/`ngx_http_clean_header`).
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

/// Halaman 404 nginx sesudah X-Accel (berkas tidak ada, URI tidak aman): header daftar upstream tetap ikut.
fn not_found(carried: &[(HeaderName, HeaderValue)]) -> Response {
    let mut res = nginx::error_page(StatusCode::NOT_FOUND);
    apply_carried(&mut res, carried, false, false);
    res
}

/// Lapisan nginx untuk respons Frappe yang membawa [`AccelRedirect`] (dipanggil pipeline sesudah
/// `process_response`); respons lain dikembalikan apa adanya. `site_dir` = `<sites>/<site>`.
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
        tracing::warn!(uri = %accel.uri, "X-Accel-Redirect tidak aman, dijawab 404 seperti nginx");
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
    // Internal redirect: metode selain HEAD menjadi GET.
    let method = if method == "HEAD" {
        Method::HEAD
    } else {
        Method::GET
    };
    // nginx: `Content-Type` respons = tipe upstream (MIME ekstensi URI hanya bila upstream tidak mengirimnya), dan
    // tipe itu juga yang dipakai tiap bagian `multipart/byteranges` (`ngx_http_range_multipart_header` mengganti
    // `content_type` respons dengan `multipart/byteranges; boundary=...`; review G3 B-1).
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
        // `ngx_http_filter_finalize_request(r, NULL, NGX_HTTP_PRECONDITION_FAILED)`: header upstream tidak ikut.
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

    /// `send_private_file`: header Frappe, `X-Accel-Redirect` ter-quote, lampiran paksa untuk ekstensi markup.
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
        // `path.strip("/")` dan `os.path.join` dengan `private_path` lain.
        let r = send_private_file("/srv/priv/", "/files//x.TXT/", "x", None, true);
        assert_eq!(
            r.extensions().get::<AccelRedirect>().unwrap().uri,
            "/protected//srv/priv/files//x.TXT"
        );
    }

    /// Keamanan: `..` (juga ter-encode satu atau dua kali), byte nol, `?`, dan URI kosong ditolak seperti
    /// `ngx_http_parse_unsafe_uri`; `.` tunggal, `...`, dan backslash bukan pemisah path di POSIX.
    #[test]
    fn uri_tidak_aman_ditolak() {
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

    /// 200 (dua `Accept-Ranges`), HEAD, 206, 304, 412, 416, berkas hilang 404, dan penolakan Karat (`serve: false`)
    /// mengikuti header oracle (files.md 2.6; diamati 12 Des 2026).
    #[tokio::test]
    async fn layanan_x_accel_seperti_nginx() {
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

        // Review G3 B-1: multi-range = `multipart/byteranges; boundary=...` (tidak ditimpa tipe upstream); tiap
        // bagian memakai tipe upstream, termasuk berkas `.csv` yang MIME ekstensinya di nginx oracle berbeda.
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
        // Direktori bukan berkas (`try_files` tanpa `/`).
        std::fs::create_dir_all(site.join("private/files/dir")).unwrap();
        let r = accel_redirect(&site, "GET", &none, frappe_res("/files/dir", true)).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        // Respons tanpa penanda tidak disentuh.
        let plain = forbidden(FORBIDDEN_DESCRIPTION);
        assert!(plain.extensions().get::<HttpException>().is_some());
        let r = accel_redirect(&site, "GET", &none, plain).await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        let _ = std::fs::remove_dir_all(&site);
    }

    /// Keamanan: traversal lewat nama berkas tidak pernah keluar dari direktori site (ditolak sebelum menyentuh
    /// disk), path absolut di nama tetap relatif terhadap site, dan symlink di dalam site diikuti seperti nginx
    /// `disable_symlinks off`.
    #[tokio::test]
    async fn traversal_absolut_dan_symlink() {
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
        // `/private/files//etc/passwd`: `os.path.join` tidak menjadi absolut (`strip("/")`), nginx tetap di bawah site.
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

    /// Teks semua berkas sumber di bawah `dir` (rekursif).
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

    /// Uji drift DEV-39 (K-G2-3, M4-D9): daftar izin `node_modules_paths` di `scripts/karat-env.sh` langkah 1b sama
    /// dengan rujukan runtime `assets/frappe/node_modules/<path>` di `frappe/public/**` pada tag terpatok
    /// (`reference/frappe`): setiap rujukan tercakup satu entri (sama, atau berkas di bawah direktori entri), dan
    /// setiap entri dipakai minimal satu rujukan. Rujukan build-time `frappe/public/node_modules/...` di `.scss`
    /// (di-bundle esbuild) bukan aset runtime dan tidak dihitung.
    #[test]
    fn daftar_izin_node_modules_sama_dengan_rujukan_public() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let public = root.join("reference/frappe/frappe/public");
        if !public.exists() {
            eprintln!("reference/frappe tidak ada, uji drift node_modules dilewati");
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
                "rujukan node_modules/{r} di frappe/public tidak ada di daftar izin karat-env.sh"
            );
        }
        for a in &allow {
            assert!(
                refs.iter().any(|r| covers(a, r)),
                "entri daftar izin {a} tidak dirujuk frappe/public (hapus dari karat-env.sh dan DEV-39)"
            );
        }
        assert!(refs.len() >= allow.len(), "{refs:?}");
    }
}
