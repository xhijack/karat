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
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use hyper::body::{Frame, SizeHint};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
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
    serve_typed(method, headers, path, content_type(uri_path), stamp).await
}

/// [`serve`] dengan `Content-Type` `ty` (`r->headers_out.content_type`): dipakai juga sebagai `Content-Type` tiap
/// bagian `multipart/byteranges` (`ngx_http_range_multipart_header`). X-Accel-Redirect memakai tipe upstream
/// (review G3 B-1).
pub async fn serve_typed(
    method: &Method,
    headers: &HeaderMap,
    path: &Path,
    ty: &str,
    stamp: FileStamp,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return nginx::error_page(StatusCode::METHOD_NOT_ALLOWED);
    }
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
    // File dibuka sekali di sini (404 bila hilang sejak `stat_file`), lalu dialirkan per potongan: memori per
    // respons tetap ([`CHUNK`]) berapa pun ukuran file dan rentangnya, seperti `sendfile` nginx (SEC-6).
    let file = if head {
        None
    } else {
        match tokio::fs::File::open(path).await {
            Ok(f) => Some(f),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "file statis tidak bisa dibaca");
                return nginx::error_page(StatusCode::NOT_FOUND);
            }
        }
    };
    let size = stamp.size;

    let (status, ctype, segments, content_length, content_range, accept_ranges) = match plan {
        RangePlan::Ranges(ranges) if ranges.len() == 1 => {
            let (s, e) = ranges[0];
            (
                StatusCode::PARTIAL_CONTENT,
                ty.to_owned(),
                vec![Segment::File {
                    start: s,
                    len: e - s,
                }],
                e - s,
                Some(format!("bytes {}-{}/{size}", s, e - 1)),
                false,
            )
        }
        RangePlan::Ranges(ranges) => {
            // ngx_http_range_multipart_header: boundary dari ngx_next_temp_number (penghitung per proses).
            let boundary = format!("{:020}", next_boundary());
            let mut segments = Vec::with_capacity(ranges.len() * 2 + 1);
            let mut len: u64 = 0;
            for (s, e) in &ranges {
                let part = format!(
                    "\r\n--{boundary}\r\nContent-Type: {ty}\r\nContent-Range: bytes {s}-{}/{size}\r\n\r\n",
                    e - 1
                );
                len += part.len() as u64 + (e - s);
                segments.push(Segment::Bytes(Bytes::from(part)));
                segments.push(Segment::File {
                    start: *s,
                    len: e - s,
                });
            }
            let tail = format!("\r\n--{boundary}--\r\n");
            len += tail.len() as u64;
            segments.push(Segment::Bytes(Bytes::from(tail)));
            (
                StatusCode::PARTIAL_CONTENT,
                format!("multipart/byteranges; boundary={boundary}"),
                segments,
                len,
                None,
                false,
            )
        }
        RangePlan::Full | RangePlan::NotSatisfiable => (
            StatusCode::OK,
            ty.to_owned(),
            vec![Segment::File {
                start: 0,
                len: size,
            }],
            size,
            None,
            true,
        ),
    };

    let body = match file {
        Some(file) => Body::new(FileBody::new(file, segments, content_length)),
        None => Body::empty(),
    };
    let mut res = Response::new(body);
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

/// Ukuran potongan baca file statis.
const CHUNK: usize = 64 * 1024;

/// Bagian body respons file statis: teks (kepala bagian `multipart/byteranges`) atau rentang file.
#[derive(Debug)]
enum Segment {
    Bytes(Bytes),
    File { start: u64, len: u64 },
}

/// Posisi [`FileBody`] di segmen yang sedang dialirkan.
#[derive(Debug, Clone, Copy)]
enum Cursor {
    /// Ambil segmen berikutnya.
    Next,
    /// `start_seek` sudah dikirim; tunggu selesai lalu baca `remaining` byte.
    Seeking {
        remaining: u64,
    },
    Reading {
        remaining: u64,
    },
}

/// Body yang membaca file per potongan [`CHUNK`] byte (`tokio::fs::File`), bukan seluruh file ke memori. File yang
/// menyusut selama dikirim mengakhiri body dengan error (koneksi diputus), seperti nginx yang tidak bisa memenuhi
/// `Content-Length`.
struct FileBody {
    file: tokio::fs::File,
    segments: std::collections::VecDeque<Segment>,
    cursor: Cursor,
    buf: Vec<u8>,
    total: u64,
}

impl FileBody {
    fn new(file: tokio::fs::File, segments: Vec<Segment>, total: u64) -> Self {
        Self {
            file,
            segments: segments.into(),
            cursor: Cursor::Next,
            buf: Vec::new(),
            total,
        }
    }
}

impl hyper::body::Body for FileBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        use tokio::io::{AsyncRead, AsyncSeek, ReadBuf};
        let this = self.get_mut();
        loop {
            match this.cursor {
                Cursor::Next => match this.segments.pop_front() {
                    None => return Poll::Ready(None),
                    Some(Segment::Bytes(b)) => {
                        this.total = this.total.saturating_sub(b.len() as u64);
                        return Poll::Ready(Some(Ok(Frame::data(b))));
                    }
                    Some(Segment::File { len: 0, .. }) => {}
                    Some(Segment::File { start, len }) => {
                        if let Err(e) =
                            Pin::new(&mut this.file).start_seek(std::io::SeekFrom::Start(start))
                        {
                            return Poll::Ready(Some(Err(e)));
                        }
                        this.cursor = Cursor::Seeking { remaining: len };
                    }
                },
                Cursor::Seeking { remaining } => match Pin::new(&mut this.file).poll_complete(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Some(Err(e))),
                    Poll::Ready(Ok(_)) => this.cursor = Cursor::Reading { remaining },
                },
                Cursor::Reading { remaining: 0 } => this.cursor = Cursor::Next,
                Cursor::Reading { remaining } => {
                    let want = usize::try_from(remaining).unwrap_or(CHUNK).min(CHUNK);
                    this.buf.resize(want, 0);
                    let mut rb = ReadBuf::new(&mut this.buf);
                    match Pin::new(&mut this.file).poll_read(cx, &mut rb) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Some(Err(e))),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                return Poll::Ready(Some(Err(std::io::Error::new(
                                    std::io::ErrorKind::UnexpectedEof,
                                    "file statis menyusut selama dikirim",
                                ))));
                            }
                            let chunk = Bytes::copy_from_slice(rb.filled());
                            this.cursor = Cursor::Reading {
                                remaining: remaining - n as u64,
                            };
                            this.total = this.total.saturating_sub(n as u64);
                            return Poll::Ready(Some(Ok(Frame::data(chunk))));
                        }
                    }
                }
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        matches!(self.cursor, Cursor::Next) && self.segments.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.total)
    }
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

    /// SEC-6: file dialirkan per potongan, bukan dibaca utuh per request (dulu `tokio::fs::read`, termasuk
    /// `Range: bytes=0-0`). Isi tetap sama untuk GET penuh, satu rentang, dan multipart.
    #[tokio::test]
    async fn file_dialirkan_per_potongan() {
        #![allow(clippy::unwrap_used)]
        use http_body_util::BodyExt;
        let dir = std::env::temp_dir().join(format!("karat-static-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.js.map");
        let data: Vec<u8> = (0..(3 * CHUNK + 17)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let stamp = stat_file(&path).await.unwrap();
        let get = |range: Option<&'static str>| {
            let mut h = HeaderMap::new();
            if let Some(r) = range {
                h.insert(header::RANGE, HeaderValue::from_static(r));
            }
            h
        };

        // GET penuh: frame pertama paling besar CHUNK, gabungan frame = isi file.
        let res = serve(&Method::GET, &get(None), &path, "/big.js.map", stamp).await;
        assert_eq!(res.status(), StatusCode::OK);
        let mut body = res.into_body();
        let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
        assert!(first.len() <= CHUNK, "frame pertama {} byte", first.len());
        let mut all = first.to_vec();
        all.extend_from_slice(&body.collect().await.unwrap().to_bytes());
        assert_eq!(all, data);

        // Range 1 byte: hanya 1 byte yang dibaca dan dikirim.
        let res = serve(
            &Method::GET,
            &get(Some("bytes=0-0")),
            &path,
            "/big.js.map",
            stamp,
        )
        .await;
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        let b = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&b[..], &data[..1]);

        // Rentang melintasi batas potongan dan multipart.
        let res = serve(
            &Method::GET,
            &get(Some("bytes=65530-65545")),
            &path,
            "/big.js.map",
            stamp,
        )
        .await;
        let b = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&b[..], &data[65530..65546]);
        let res = serve(
            &Method::GET,
            &get(Some("bytes=1-2,-3")),
            &path,
            "/big.js.map",
            stamp,
        )
        .await;
        let len: usize = res
            .headers()
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        let b = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(b.len(), len);
        let text = String::from_utf8_lossy(&b);
        assert!(text.contains(&format!("Content-Range: bytes 1-2/{}", data.len())));
        assert!(b.windows(2).any(|w| w == &data[1..3]));
        assert!(b.windows(3).any(|w| w == &data[data.len() - 3..]));

        // HEAD tanpa body, Content-Length tetap ukuran file.
        let res = serve(&Method::HEAD, &get(None), &path, "/big.js.map", stamp).await;
        assert_eq!(
            res.headers().get(header::CONTENT_LENGTH).unwrap(),
            &data.len().to_string()
        );
        assert!(
            res.into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
