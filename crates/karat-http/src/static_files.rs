//! File statis dengan perilaku nginx oracle (www §2.13, §7.5): `location /assets { try_files $uri =404; }` dan
//! `try_files /<site>/public/$uri @webserver` di `/etc/nginx/conf.d/frappe.conf` (nginx 1.26.3).
//!
//! Yang ditiru dari modul nginx:
//!
//! - `ngx_http_static_module`: hanya GET/HEAD (selain itu 405), `Content-Type` dari `mime.types` menurut
//!   ekstensi (default `application/octet-stream`, tanpa charset), `Content-Length`, `Last-Modified` (mtime),
//!   `ETag: "<mtime hex>-<size hex>"`, `Accept-Ranges: bytes`. Tanpa `Cache-Control`, tanpa cookie.
//! - `ngx_http_not_modified_filter_module`: `If-Unmodified-Since`/`If-Match` -> 412, `If-Modified-Since`
//!   (`if_modified_since exact`: sama persis dengan mtime) / `If-None-Match` (perbandingan lemah) -> 304.
//! - `ngx_http_range_filter_module`: `Range: bytes=...` satu rentang -> 206 + `Content-Range`, beberapa rentang
//!   -> `multipart/byteranges`, tidak terpenuhi -> 416 + `Content-Range: bytes */<len>`, `If-Range`.
//!
//! gzip on-the-fly nginx tidak ditiru (DEV-10).

use crate::nginx;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `/etc/nginx/mime.types` oracle (nginx 1.26.3), ekstensi -> tipe.
const MIME_TYPES: &[(&str, &[&str])] = &[
    ("text/html", &["html", "htm", "shtml"]),
    ("text/css", &["css"]),
    ("text/xml", &["xml"]),
    ("image/gif", &["gif"]),
    ("image/jpeg", &["jpeg", "jpg"]),
    ("application/javascript", &["js"]),
    ("application/atom+xml", &["atom"]),
    ("application/rss+xml", &["rss"]),
    ("text/mathml", &["mml"]),
    ("text/plain", &["txt"]),
    ("text/vnd.sun.j2me.app-descriptor", &["jad"]),
    ("text/vnd.wap.wml", &["wml"]),
    ("text/x-component", &["htc"]),
    ("image/avif", &["avif"]),
    ("image/png", &["png"]),
    ("image/svg+xml", &["svg", "svgz"]),
    ("image/tiff", &["tif", "tiff"]),
    ("image/vnd.wap.wbmp", &["wbmp"]),
    ("image/webp", &["webp"]),
    ("image/x-icon", &["ico"]),
    ("image/x-jng", &["jng"]),
    ("image/x-ms-bmp", &["bmp"]),
    ("font/woff", &["woff"]),
    ("font/woff2", &["woff2"]),
    ("application/java-archive", &["jar", "war", "ear"]),
    ("application/json", &["json"]),
    ("application/mac-binhex40", &["hqx"]),
    ("application/msword", &["doc"]),
    ("application/pdf", &["pdf"]),
    ("application/postscript", &["ps", "eps", "ai"]),
    ("application/rtf", &["rtf"]),
    ("application/vnd.apple.mpegurl", &["m3u8"]),
    ("application/vnd.google-earth.kml+xml", &["kml"]),
    ("application/vnd.google-earth.kmz", &["kmz"]),
    ("application/vnd.ms-excel", &["xls"]),
    ("application/vnd.ms-fontobject", &["eot"]),
    ("application/vnd.ms-powerpoint", &["ppt"]),
    ("application/vnd.oasis.opendocument.graphics", &["odg"]),
    ("application/vnd.oasis.opendocument.presentation", &["odp"]),
    ("application/vnd.oasis.opendocument.spreadsheet", &["ods"]),
    ("application/vnd.oasis.opendocument.text", &["odt"]),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        &["pptx"],
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &["xlsx"],
    ),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        &["docx"],
    ),
    ("application/vnd.wap.wmlc", &["wmlc"]),
    ("application/wasm", &["wasm"]),
    ("application/x-7z-compressed", &["7z"]),
    ("application/x-cocoa", &["cco"]),
    ("application/x-java-archive-diff", &["jardiff"]),
    ("application/x-java-jnlp-file", &["jnlp"]),
    ("application/x-makeself", &["run"]),
    ("application/x-perl", &["pl", "pm"]),
    ("application/x-pilot", &["prc", "pdb"]),
    ("application/x-rar-compressed", &["rar"]),
    ("application/x-redhat-package-manager", &["rpm"]),
    ("application/x-sea", &["sea"]),
    ("application/x-shockwave-flash", &["swf"]),
    ("application/x-stuffit", &["sit"]),
    ("application/x-tcl", &["tcl", "tk"]),
    ("application/x-x509-ca-cert", &["der", "pem", "crt"]),
    ("application/x-xpinstall", &["xpi"]),
    ("application/xhtml+xml", &["xhtml"]),
    ("application/xslt+xml", &["xsl", "xslt"]),
    ("application/xspf+xml", &["xspf"]),
    ("application/zip", &["zip"]),
    ("application/octet-stream", &["bin", "exe", "dll"]),
    ("application/octet-stream", &["deb"]),
    ("application/octet-stream", &["dmg"]),
    ("application/octet-stream", &["iso", "img"]),
    ("application/octet-stream", &["msi", "msp", "msm"]),
    ("audio/midi", &["mid", "midi", "kar"]),
    ("audio/mpeg", &["mp3"]),
    ("audio/ogg", &["ogg"]),
    ("audio/x-m4a", &["m4a"]),
    ("audio/x-realaudio", &["ra"]),
    ("video/3gpp", &["3gpp", "3gp"]),
    ("video/mp2t", &["ts"]),
    ("video/mp4", &["mp4"]),
    ("video/mpeg", &["mpeg", "mpg"]),
    ("video/ogg", &["ogv"]),
    ("video/quicktime", &["mov"]),
    ("video/webm", &["webm"]),
    ("video/x-flv", &["flv"]),
    ("video/x-m4v", &["m4v"]),
    ("video/x-matroska", &["mkv"]),
    ("video/x-mng", &["mng"]),
    ("video/x-ms-asf", &["asx", "asf"]),
    ("video/x-ms-wmv", &["wmv"]),
    ("video/x-msvideo", &["avi"]),
];

/// `default_type application/octet-stream` (`/etc/nginx/nginx.conf`).
const DEFAULT_TYPE: &str = "application/octet-stream";

/// `ngx_http_set_content_type`: ekstensi = teks setelah titik terakhir di segmen terakhir URI, dicocokkan
/// tanpa peka huruf.
pub fn content_type(uri_path: &str) -> &'static str {
    let last = uri_path.rsplit('/').next().unwrap_or("");
    let Some((_, ext)) = last.rsplit_once('.') else {
        return DEFAULT_TYPE;
    };
    let ext = ext.to_ascii_lowercase();
    MIME_TYPES
        .iter()
        .find(|(_, exts)| exts.contains(&ext.as_str()))
        .map_or(DEFAULT_TYPE, |(ty, _)| ty)
}

/// Metadata file yang dipakai header respons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    /// mtime dalam detik (`time_t` nginx).
    pub mtime: i64,
    pub size: u64,
}

impl FileStamp {
    /// `ngx_http_set_etag`: `"%xT-%xO"`.
    pub fn etag(&self) -> String {
        format!("\"{:x}-{:x}\"", self.mtime, self.size)
    }

    pub fn last_modified(&self) -> String {
        httpdate::fmt_http_date(epoch(self.mtime))
    }
}

fn epoch(secs: i64) -> SystemTime {
    match u64::try_from(secs) {
        Ok(s) => UNIX_EPOCH + Duration::from_secs(s),
        Err(_) => UNIX_EPOCH,
    }
}

/// File biasa di `path` (symlink diikuti, seperti nginx `disable_symlinks off`), atau None.
pub async fn stat_file(path: &Path) -> Option<FileStamp> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    Some(FileStamp {
        mtime,
        size: meta.len(),
    })
}

/// Layani file biasa `path` yang sudah diketahui ada. `uri_path` (URI ternormalisasi) menentukan MIME.
pub async fn serve(
    method: &Method,
    headers: &HeaderMap,
    path: &Path,
    uri_path: &str,
    stamp: FileStamp,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return nginx::error_page(StatusCode::METHOD_NOT_ALLOWED);
    }
    let ty = content_type(uri_path);
    let etag = stamp.etag();

    // ngx_http_not_modified_filter_module.
    match not_modified(headers, &stamp, &etag) {
        Conditional::PreconditionFailed => {
            return nginx::error_page(StatusCode::PRECONDITION_FAILED);
        }
        Conditional::NotModified => {
            let mut res = Response::new(Body::empty());
            *res.status_mut() = StatusCode::NOT_MODIFIED;
            set(&mut res, header::LAST_MODIFIED, &stamp.last_modified());
            set(&mut res, header::ETAG, &etag);
            return res;
        }
        Conditional::Proceed => {}
    }

    // ngx_http_range_filter_module.
    let plan = range_plan(headers, &stamp, &etag);
    if let RangePlan::NotSatisfiable = plan {
        let mut res = nginx::error_page(StatusCode::RANGE_NOT_SATISFIABLE);
        set(
            &mut res,
            header::CONTENT_RANGE,
            &format!("bytes */{}", stamp.size),
        );
        return res;
    }

    let head = method == Method::HEAD;
    let data = if head {
        Vec::new()
    } else {
        match tokio::fs::read(path).await {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "file statis tidak bisa dibaca");
                return nginx::error_page(StatusCode::NOT_FOUND);
            }
        }
    };
    let size = stamp.size;

    let (status, ctype, body, content_length, content_range, accept_ranges) = match plan {
        RangePlan::Ranges(ranges) if ranges.len() == 1 => {
            let (s, e) = ranges[0];
            let body = if head {
                Vec::new()
            } else {
                part(&data, s, e).to_vec()
            };
            (
                StatusCode::PARTIAL_CONTENT,
                ty.to_owned(),
                body,
                e - s,
                Some(format!("bytes {}-{}/{size}", s, e - 1)),
                false,
            )
        }
        RangePlan::Ranges(ranges) => {
            // ngx_http_range_multipart_header: boundary dari ngx_next_temp_number (penghitung per proses).
            let boundary = format!("{:020}", next_boundary());
            let mut body = Vec::new();
            let mut len: u64 = 0;
            for (s, e) in &ranges {
                let part = format!(
                    "\r\n--{boundary}\r\nContent-Type: {ty}\r\nContent-Range: bytes {s}-{}/{size}\r\n\r\n",
                    e - 1
                );
                len += part.len() as u64 + (e - s);
                body.extend_from_slice(part.as_bytes());
                if !head {
                    body.extend_from_slice(self::part(&data, *s, *e));
                }
            }
            let tail = format!("\r\n--{boundary}--\r\n");
            len += tail.len() as u64;
            body.extend_from_slice(tail.as_bytes());
            if head {
                body.clear();
            }
            (
                StatusCode::PARTIAL_CONTENT,
                format!("multipart/byteranges; boundary={boundary}"),
                body,
                len,
                None,
                false,
            )
        }
        RangePlan::Full | RangePlan::NotSatisfiable => {
            (StatusCode::OK, ty.to_owned(), data, size, None, true)
        }
    };

    let mut res = Response::new(Body::from(body));
    *res.status_mut() = status;
    set(&mut res, header::CONTENT_TYPE, &ctype);
    set(
        &mut res,
        header::CONTENT_LENGTH,
        &content_length.to_string(),
    );
    set(&mut res, header::LAST_MODIFIED, &stamp.last_modified());
    set(&mut res, header::ETAG, &etag);
    if let Some(cr) = content_range {
        set(&mut res, header::CONTENT_RANGE, &cr);
    }
    if accept_ranges {
        set(&mut res, header::ACCEPT_RANGES, "bytes");
    }
    res
}

/// Potongan `[s, e)` dari isi file (rentang sudah divalidasi terhadap ukuran).
fn part(data: &[u8], s: u64, e: u64) -> &[u8] {
    let s = usize::try_from(s).unwrap_or(usize::MAX);
    let e = usize::try_from(e).unwrap_or(usize::MAX);
    data.get(s..e).unwrap_or(&[])
}

fn set(res: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        res.headers_mut().insert(name, v);
    }
}

static BOUNDARY: AtomicU64 = AtomicU64::new(0);

fn next_boundary() -> u64 {
    BOUNDARY.fetch_add(1, Ordering::Relaxed) + 1
}

#[derive(Debug, PartialEq, Eq)]
enum Conditional {
    Proceed,
    NotModified,
    PreconditionFailed,
}

/// `ngx_http_not_modified_header_filter`.
fn not_modified(headers: &HeaderMap, stamp: &FileStamp, etag: &str) -> Conditional {
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    if let Some(v) = get("if-unmodified-since")
        && parse_http_time(v).is_none_or(|t| t < stamp.mtime)
    {
        // ngx_http_test_if_unmodified: lolos hanya bila iums >= last_modified.
        return Conditional::PreconditionFailed;
    }
    if let Some(v) = get("if-match")
        && !test_if_match(v, etag, false)
    {
        return Conditional::PreconditionFailed;
    }
    let ims = get("if-modified-since");
    let inm = get("if-none-match");
    if ims.is_none() && inm.is_none() {
        return Conditional::Proceed;
    }
    // ngx_http_test_if_modified, if_modified_since exact.
    if let Some(v) = ims
        && parse_http_time(v) != Some(stamp.mtime)
    {
        return Conditional::Proceed;
    }
    if let Some(v) = inm
        && !test_if_match(v, etag, true)
    {
        return Conditional::Proceed;
    }
    Conditional::NotModified
}

/// `ngx_parse_http_time` (RFC 1123, RFC 850, asctime) dalam detik epoch.
fn parse_http_time(s: &str) -> Option<i64> {
    let t = httpdate::parse_http_date(s.trim()).ok()?;
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(d.as_secs()).ok()
}

/// `ngx_http_test_if_match(r, header, weak)`.
fn test_if_match(list: &str, etag: &str, weak: bool) -> bool {
    let list = list.as_bytes();
    if list == b"*" {
        return true;
    }
    let mut etag = etag.as_bytes();
    if weak && etag.len() > 2 && etag.starts_with(b"W/") {
        etag = &etag[2..];
    }
    let mut i = 0;
    let end = list.len();
    while i < end {
        if weak && end - i > 2 && list[i] == b'W' && list[i + 1] == b'/' {
            i += 2;
        }
        if etag.len() > end - i {
            return false;
        }
        if &list[i..i + etag.len()] == etag {
            let mut j = i + etag.len();
            while j < end && (list[j] == b' ' || list[j] == b'\t') {
                j += 1;
            }
            if j == end || list[j] == b',' {
                return true;
            }
        }
        while i < end && list[i] != b',' {
            i += 1;
        }
        while i < end && matches!(list[i], b' ' | b'\t' | b',') {
            i += 1;
        }
    }
    false
}

#[derive(Debug, PartialEq, Eq)]
enum RangePlan {
    Full,
    /// Rentang setengah terbuka `[start, end)`.
    Ranges(Vec<(u64, u64)>),
    NotSatisfiable,
}

/// `ngx_http_range_header_filter`: syarat header `Range`/`If-Range`, lalu `ngx_http_range_parse`.
fn range_plan(headers: &HeaderMap, stamp: &FileStamp, etag: &str) -> RangePlan {
    let Some(range) = headers.get(header::RANGE).map(HeaderValue::as_bytes) else {
        return RangePlan::Full;
    };
    if range.len() < 7 || !range[..6].eq_ignore_ascii_case(b"bytes=") {
        return RangePlan::Full;
    }
    if let Some(if_range) = headers.get(header::IF_RANGE).map(HeaderValue::as_bytes) {
        if if_range.len() >= 2 && if_range.last() == Some(&b'"') {
            if if_range != etag.as_bytes() {
                return RangePlan::Full;
            }
        } else {
            let t = std::str::from_utf8(if_range).ok().and_then(parse_http_time);
            if t != Some(stamp.mtime) {
                return RangePlan::Full;
            }
        }
    }
    parse_ranges(&range[6..], stamp.size)
}

/// `ngx_http_range_parse` dengan `max_ranges` tanpa batas.
fn parse_ranges(spec: &[u8], content_length: u64) -> RangePlan {
    let cl = content_length;
    let mut p = 0usize;
    let at = |i: usize| spec.get(i).copied().unwrap_or(0);
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut size: u64 = 0;
    loop {
        let mut start: u64 = 0;
        let mut end: u64 = 0;
        let mut suffix = false;
        while at(p) == b' ' {
            p += 1;
        }
        let found_open_end;
        if at(p) != b'-' {
            if !at(p).is_ascii_digit() {
                return RangePlan::NotSatisfiable;
            }
            while at(p).is_ascii_digit() {
                start = match start
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(u64::from(at(p) - b'0')))
                {
                    Some(v) if v <= i64::MAX as u64 => v,
                    _ => return RangePlan::NotSatisfiable,
                };
                p += 1;
            }
            while at(p) == b' ' {
                p += 1;
            }
            if at(p) != b'-' {
                return RangePlan::NotSatisfiable;
            }
            p += 1;
            while at(p) == b' ' {
                p += 1;
            }
            found_open_end = at(p) == b',' || p >= spec.len();
            if found_open_end {
                end = cl;
            }
        } else {
            suffix = true;
            p += 1;
            found_open_end = false;
        }
        if !found_open_end {
            if !at(p).is_ascii_digit() {
                return RangePlan::NotSatisfiable;
            }
            while at(p).is_ascii_digit() {
                end = match end
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(u64::from(at(p) - b'0')))
                {
                    Some(v) if v <= i64::MAX as u64 => v,
                    _ => return RangePlan::NotSatisfiable,
                };
                p += 1;
            }
            while at(p) == b' ' {
                p += 1;
            }
            if at(p) != b',' && p < spec.len() {
                return RangePlan::NotSatisfiable;
            }
            if suffix {
                start = cl.saturating_sub(end);
                end = cl.saturating_sub(1);
            }
            if end >= cl {
                end = cl;
            } else {
                end += 1;
            }
        }
        // found:
        if start < end {
            ranges.push((start, end));
            size += end - start;
        } else if start == 0 {
            return RangePlan::Full;
        }
        if at(p) != b',' || p >= spec.len() {
            break;
        }
        p += 1;
    }
    if ranges.is_empty() {
        return RangePlan::NotSatisfiable;
    }
    if size > cl {
        return RangePlan::Full;
    }
    RangePlan::Ranges(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CL: u64 = 9743;

    fn r(spec: &str) -> RangePlan {
        parse_ranges(spec.as_bytes(), CL)
    }

    #[test]
    fn mime_seperti_nginx() {
        assert_eq!(
            content_type("/assets/frappe/dist/js/a.bundle.X.js"),
            "application/javascript"
        );
        assert_eq!(content_type("/assets/x.CSS"), "text/css");
        assert_eq!(content_type("/assets/x.woff2"), "font/woff2");
        assert_eq!(content_type("/assets/x.mp3"), "audio/mpeg");
        assert_eq!(content_type("/assets/x.svg"), "image/svg+xml");
        assert_eq!(content_type("/assets/x.js.map"), DEFAULT_TYPE);
        assert_eq!(content_type("/assets/LICENSE"), DEFAULT_TYPE);
        assert_eq!(content_type("/assets/a.b/LICENSE"), DEFAULT_TYPE);
    }

    #[test]
    fn etag_dan_last_modified() {
        let s = FileStamp {
            mtime: 1_796_608_338,
            size: 9743,
        };
        assert_eq!(s.etag(), "\"6b161152-260f\"");
        assert_eq!(s.last_modified(), "Mon, 07 Dec 2026 01:52:18 GMT");
    }

    #[test]
    fn range_diverifikasi_ke_oracle() {
        // Kasus dari curl ke nginx oracle (www §2.13, tahap S3).
        assert_eq!(r("0-"), RangePlan::Ranges(vec![(0, CL)]));
        assert_eq!(r("100-199"), RangePlan::Ranges(vec![(100, 200)]));
        assert_eq!(r("-100"), RangePlan::Ranges(vec![(9643, CL)]));
        assert_eq!(r("9743-"), RangePlan::NotSatisfiable);
        assert_eq!(r("0-1,5-6"), RangePlan::Ranges(vec![(0, 2), (5, 7)]));
        assert_eq!(r("0-1, 5-6"), RangePlan::Ranges(vec![(0, 2), (5, 7)]));
        assert_eq!(r("abc"), RangePlan::NotSatisfiable);
        assert_eq!(r("0-0,0-0"), RangePlan::Ranges(vec![(0, 1), (0, 1)]));
        assert_eq!(r("5-1"), RangePlan::NotSatisfiable);
        assert_eq!(r("0-99999"), RangePlan::Ranges(vec![(0, CL)]));
        assert_eq!(r(" 0-1"), RangePlan::Ranges(vec![(0, 2)]));
        assert_eq!(r("0-1,9999-"), RangePlan::Ranges(vec![(0, 2)]));
        assert_eq!(r("-0"), RangePlan::NotSatisfiable);
        assert_eq!(r("-99999"), RangePlan::Ranges(vec![(0, CL)]));
        // File kosong: start == 0 dan tidak ada rentang -> 200 penuh.
        assert_eq!(parse_ranges(b"0-", 0), RangePlan::Full);
    }

    #[test]
    fn if_none_match_lemah() {
        let e = "\"6b161152-260f\"";
        assert!(test_if_match("\"6b161152-260f\"", e, true));
        assert!(test_if_match("W/\"6b161152-260f\"", e, true));
        assert!(test_if_match("\"x\", \"6b161152-260f\"", e, true));
        assert!(test_if_match("*", e, true));
        assert!(!test_if_match("\"6b161152-2610\"", e, true));
        assert!(!test_if_match("W/\"6b161152-260f\"", e, false));
    }

    #[test]
    fn if_modified_since_exact() {
        let s = FileStamp {
            mtime: 1_796_608_338,
            size: 9743,
        };
        let e = s.etag();
        let h = |k: &'static str, v: &str| {
            let mut m = HeaderMap::new();
            m.insert(k, HeaderValue::from_str(v).unwrap());
            m
        };
        let same = "Mon, 07 Dec 2026 01:52:18 GMT";
        let later = "Mon, 07 Dec 2026 01:52:19 GMT";
        assert_eq!(
            not_modified(&h("if-modified-since", same), &s, &e),
            Conditional::NotModified
        );
        assert_eq!(
            not_modified(&h("if-modified-since", later), &s, &e),
            Conditional::Proceed
        );
        assert_eq!(
            not_modified(&h("if-modified-since", "x"), &s, &e),
            Conditional::Proceed
        );
        assert_eq!(
            not_modified(&h("if-none-match", &e), &s, &e),
            Conditional::NotModified
        );
        assert_eq!(
            not_modified(&h("if-match", "\"z\""), &s, &e),
            Conditional::PreconditionFailed
        );
        assert_eq!(
            not_modified(
                &h("if-unmodified-since", "Mon, 07 Dec 2026 01:52:17 GMT"),
                &s,
                &e
            ),
            Conditional::PreconditionFailed
        );
        assert_eq!(
            not_modified(&h("if-unmodified-since", later), &s, &e),
            Conditional::Proceed
        );
    }
}
