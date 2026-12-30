//! Static files with the behaviour of the oracle's nginx (www §2.13, §7.5): `location /assets { try_files $uri =404; }`
//! and `try_files /<site>/public/$uri @webserver` in `/etc/nginx/conf.d/frappe.conf` (nginx 1.26.3).
//!
//! Replicated from the nginx modules:
//!
//! - `ngx_http_static_module`: only GET/HEAD (otherwise 405), `Content-Type` from `mime.types` by
//!   extension (default `application/octet-stream`, without charset), `Content-Length`, `Last-Modified` (mtime),
//!   `ETag: "<mtime hex>-<size hex>"`, `Accept-Ranges: bytes`. No `Cache-Control`, no cookies.
//! - `ngx_http_not_modified_filter_module`: `If-Unmodified-Since`/`If-Match` -> 412, `If-Modified-Since`
//!   (`if_modified_since exact`: exactly equal to the mtime) / `If-None-Match` (weak comparison) -> 304.
//! - `ngx_http_range_filter_module`: `Range: bytes=...` with one range -> 206 + `Content-Range`, several ranges
//!   -> `multipart/byteranges`, not satisfiable -> 416 + `Content-Range: bytes */<len>`, `If-Range`.
//!
//! - `ngx_http_gzip_filter_module` for assets of the embedded bundle ([`serve_asset`], DEV-64): the gzip member stored
//!   in the bundle is sent with a weak ETag and `Vary: Accept-Encoding`. Files on disk are not compressed (DEV-10),
//!   except the CSS of Vue panels served with the Karat theme (DEV-120).

use crate::assets::AssetSource;
use crate::brand;
use crate::nginx;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Version, header};
use axum::response::Response;
use hyper::body::{Frame, SizeHint};
use std::borrow::Cow;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The oracle's `/etc/nginx/mime.types` (nginx 1.26.3), extension -> type.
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

/// `ngx_http_set_content_type`: extension = the text after the last dot in the last URI segment, matched
/// case-insensitively.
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

/// The file metadata used by the response headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    /// mtime in seconds (nginx `time_t`).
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

/// The regular file at `path` (symlinks are followed, like nginx `disable_symlinks off`), or None.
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

/// Serve the regular file `path` that is known to exist. `uri_path` (the normalised URI) decides the MIME type.
pub async fn serve(
    method: &Method,
    headers: &HeaderMap,
    path: &Path,
    uri_path: &str,
    stamp: FileStamp,
) -> Response {
    serve_typed(method, headers, path, content_type(uri_path), stamp).await
}

/// The oracle's `gzip_types` (`/etc/nginx/conf.d/frappe.conf`); `text/html` is always included.
const GZIP_TYPES: [&str; 17] = [
    "text/html",
    "application/atom+xml",
    "application/javascript",
    "application/json",
    "application/rss+xml",
    "application/vnd.ms-fontobject",
    "application/x-font-ttf",
    "application/font-woff",
    "application/x-web-app-manifest+json",
    "application/xhtml+xml",
    "application/xml",
    "font/opentype",
    "image/svg+xml",
    "image/x-icon",
    "text/css",
    "text/plain",
    "text/x-component",
];

/// `gzip_min_length 256`.
const GZIP_MIN_LENGTH: u64 = 256;

/// The asset `rel` (path under `/assets/`) from `source`; `uri_path` decides the MIME type. A bundle entry stored as gz
/// is sent as is if the client accepts it (`gzip_http_version 1.1`): `Content-Encoding: gzip`, weak ETag, without
/// `Content-Length` and `Accept-Ranges`, and `Range` is ignored. Otherwise its content is decompressed while it is
/// sent.
pub async fn serve_asset(
    method: &Method,
    version: Version,
    headers: &HeaderMap,
    source: &AssetSource,
    rel: &str,
    uri_path: &str,
) -> Response {
    // An asset in memory: timestamp and size, the gzip member if there is one, and the plain content if not.
    let (stamp, gz, plain) = if let Some(bytes) = brand::asset(rel) {
        (brand_stamp(bytes), brand::asset_gz(rel), Some(bytes))
    } else if let Some(css) = brand::island(source, rel) {
        (brand_stamp(css.bytes), css.gz, Some(css.bytes))
    } else {
        match source {
            AssetSource::Dir(dir) => {
                let path = dir.join(rel);
                return match stat_file(&path).await {
                    Some(stamp) => serve(method, headers, &path, uri_path, stamp).await,
                    None => nginx::error_page(StatusCode::NOT_FOUND),
                };
            }
            AssetSource::Pack(pack) => {
                let Some(entry) = pack.stat(rel) else {
                    return nginx::error_page(StatusCode::NOT_FOUND);
                };
                let stamp = FileStamp {
                    mtime: entry.mtime,
                    size: entry.size,
                };
                let gz = pack.read_gz(rel);
                // A gz entry is decompressed while it is sent, it is never whole in memory.
                let plain = match gz {
                    Some(_) => None,
                    None => match pack.read(rel) {
                        Some(Cow::Borrowed(b)) => Some(b),
                        _ => None,
                    },
                };
                (stamp, gz, plain)
            }
        }
    };
    let ty = content_type(uri_path);
    let vary = stamp.size >= GZIP_MIN_LENGTH && GZIP_TYPES.contains(&ty);
    let content = match (gz, plain) {
        (Some(member), _) => Content::Gz {
            member,
            verbatim: vary && version >= Version::HTTP_11 && accepts_gzip(headers),
        },
        (None, Some(bytes)) => Content::Bytes(bytes),
        (None, None) => return nginx::error_page(StatusCode::NOT_FOUND),
    };
    let mut res = respond(method, headers, content, ty, stamp).await;
    // `gzip_vary`: 304, 405, and 412 are answered before the gzip filter.
    if vary
        && matches!(
            res.status(),
            StatusCode::OK | StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
        )
    {
        set(&mut res, header::VARY, "Accept-Encoding");
    }
    res
}

/// The timestamp of Karat's own assets, which have no mtime of their own.
fn brand_stamp(bytes: &[u8]) -> FileStamp {
    FileStamp {
        mtime: brand::MTIME,
        size: bytes.len() as u64,
    }
}

/// `ngx_http_gzip_accept_encoding`: the first `gzip` at the start of the value or after a comma/space, without
/// parameters or with `q` above 0. Only the first `Accept-Encoding` header is read.
fn accepts_gzip(headers: &HeaderMap) -> bool {
    let Some(value) = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let value = value.to_ascii_lowercase();
    let rest = value.match_indices("gzip").find_map(|(i, word)| {
        let (before, from) = value.split_at(i);
        (before.is_empty() || before.ends_with([',', ' '])).then(|| &from[word.len()..])
    });
    let Some(rest) = rest.map(|r| r.trim_start_matches(' ')) else {
        return false;
    };
    match rest.strip_prefix(';') {
        Some(param) => quality(param.trim_start_matches(' ')),
        None => rest.is_empty() || rest.starts_with(','),
    }
}

/// The parameter `q=<0..1, at most three decimals>` has a value above 0; an empty parameter is accepted.
fn quality(param: &str) -> bool {
    if param.is_empty() {
        return true;
    }
    let Some(value) = param.strip_prefix("q=") else {
        return false;
    };
    let value = value.split([',', ' ']).next().unwrap_or_default();
    let (whole, decimals) = value.split_once('.').unwrap_or((value, ""));
    if decimals.len() > 3 || !decimals.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let zero = decimals.bytes().all(|b| b == b'0');
    match whole {
        "0" => !zero,
        "1" => zero,
        _ => false,
    }
}

/// [`serve`] with `Content-Type` `ty` (`r->headers_out.content_type`): also used as the `Content-Type` of every
/// part of `multipart/byteranges` (`ngx_http_range_multipart_header`). X-Accel-Redirect uses the upstream type
/// (review G3 B-1).
pub async fn serve_typed(
    method: &Method,
    headers: &HeaderMap,
    path: &Path,
    ty: &str,
    stamp: FileStamp,
) -> Response {
    respond(method, headers, Content::File(path), ty, stamp).await
}

/// Where the response content comes from; opened after conditional requests and `Range` are checked.
enum Content<'a> {
    File(&'a Path),
    /// A bundle asset that is stored as is.
    Bytes(&'static [u8]),
    /// A bundle asset that is stored as gz; `verbatim` = its member is sent as is.
    Gz {
        member: &'static [u8],
        verbatim: bool,
    },
}

async fn respond(
    method: &Method,
    headers: &HeaderMap,
    content: Content<'_>,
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

    // ngx_http_gzip_filter_module: nginx does not know the final size, so the body is sent without `Content-Length`.
    if let Content::Gz {
        member,
        verbatim: true,
    } = content
    {
        let mut res = Response::new(Body::new(FileBody::unsized_bytes(member)));
        set(&mut res, header::CONTENT_TYPE, ty);
        set(&mut res, header::LAST_MODIFIED, &stamp.last_modified());
        set(&mut res, header::ETAG, &format!("W/{etag}"));
        set(&mut res, header::CONTENT_ENCODING, "gzip");
        return res;
    }

    // ngx_http_range_filter_module.
    let plan = match range_plan(headers, &stamp, &etag) {
        // A gz entry can only be read forward: ranges that go backward or overlap are answered with the full content
        // (DEV-64).
        RangePlan::Ranges(r)
            if matches!(content, Content::Gz { .. }) && !r.is_sorted_by(|a, b| a.1 <= b.0) =>
        {
            RangePlan::Full
        }
        plan => plan,
    };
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
    // The file is opened once here (404 if it disappeared since `stat_file`), then streamed in chunks: the memory per
    // response is fixed ([`CHUNK`]) whatever the size of the file and its ranges, like nginx `sendfile` (SEC-6). This
    // also applies to gz entries, which are decompressed while they are sent.
    let data = match content {
        _ if head => None,
        Content::File(path) => match tokio::fs::File::open(path).await {
            Ok(f) => Some(Data::File(f)),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "static file cannot be read");
                return nginx::error_page(StatusCode::NOT_FOUND);
            }
        },
        Content::Bytes(b) => Some(Data::Bytes(Bytes::from_static(b))),
        Content::Gz { member, .. } => Some(Data::Gz(Box::new(karat_upstream::gunzip(member)))),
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
            // ngx_http_range_multipart_header: the boundary from ngx_next_temp_number (a counter per process).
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

    let body = match data {
        Some(data) => Body::new(FileBody::new(data, segments, content_length)),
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

/// The read chunk size for static files.
const CHUNK: usize = 64 * 1024;

/// One part of the body of a static file response: text (the part header of `multipart/byteranges`) or a file range.
#[derive(Debug)]
enum Segment {
    Bytes(Bytes),
    File { start: u64, len: u64 },
}

/// The content of a gz entry, can only be read forward.
type Inflate = Box<dyn std::io::Read + Send>;

/// The source of [`Segment::File`].
enum Data {
    File(tokio::fs::File),
    Bytes(Bytes),
    Gz(Inflate),
}

/// The position of [`FileBody`] in the segment being streamed.
#[derive(Debug, Clone, Copy)]
enum Cursor {
    /// Take the next segment.
    Next,
    /// `start_seek` was sent; wait until it is done, then read `remaining` bytes.
    Seeking {
        remaining: u64,
    },
    Reading {
        remaining: u64,
    },
    /// Gz entry: discard `skip` bytes before the start of the range, then send `remaining` bytes.
    Inflating {
        skip: u64,
        remaining: u64,
    },
}

/// A body that reads the file in chunks of [`CHUNK`] bytes (`tokio::fs::File`, [`Inflate`]), not the whole file into
/// memory. A file that shrinks while it is sent ends the body with an error (the connection is closed), like nginx when
/// it cannot fulfil the `Content-Length`.
struct FileBody {
    file: Option<tokio::fs::File>,
    /// The gz entry and the end of the last range taken from it.
    gz: Option<(Inflate, u64)>,
    segments: std::collections::VecDeque<Segment>,
    cursor: Cursor,
    buf: Vec<u8>,
    /// Bytes left; `None` = the length is not announced.
    total: Option<u64>,
}

impl FileBody {
    fn new(data: Data, segments: Vec<Segment>, total: u64) -> Self {
        let (file, gz, segments) = match data {
            Data::File(f) => (Some(f), None, segments.into()),
            Data::Gz(reader) => (None, Some((reader, 0)), segments.into()),
            Data::Bytes(all) => (
                None,
                None,
                segments
                    .into_iter()
                    .map(|s| match s {
                        Segment::File { start, len } => Segment::Bytes(slice(&all, start, len)),
                        text => text,
                    })
                    .collect(),
            ),
        };
        Self {
            file,
            gz,
            segments,
            cursor: Cursor::Next,
            buf: Vec::new(),
            total: Some(total),
        }
    }

    /// One chunk without an announced length (HTTP/1.1: `Transfer-Encoding: chunked`).
    fn unsized_bytes(bytes: &'static [u8]) -> Self {
        Self {
            file: None,
            gz: None,
            segments: [Segment::Bytes(Bytes::from_static(bytes))].into(),
            cursor: Cursor::Next,
            buf: Vec::new(),
            total: None,
        }
    }

    fn sent(&mut self, bytes: usize) {
        self.total = self.total.map(|t| t.saturating_sub(bytes as u64));
    }
}

/// `all[start..start + len]`; the range is already limited to the entry size by [`range_plan`].
fn slice(all: &Bytes, start: u64, len: u64) -> Bytes {
    let at = |v: u64| usize::try_from(v).unwrap_or(usize::MAX).min(all.len());
    all.slice(at(start)..at(start.saturating_add(len)))
}

fn gone() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::UnexpectedEof,
        "static file shrank while it was being sent",
    )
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
                        this.sent(b.len());
                        return Poll::Ready(Some(Ok(Frame::data(b))));
                    }
                    Some(Segment::File { len: 0, .. }) => {}
                    Some(Segment::File { start, len }) => {
                        if let Some((_, end)) = this.gz.as_mut() {
                            let Some(skip) = start.checked_sub(*end) else {
                                return Poll::Ready(Some(Err(gone())));
                            };
                            *end = start + len;
                            this.cursor = Cursor::Inflating {
                                skip,
                                remaining: len,
                            };
                            continue;
                        }
                        let Some(file) = this.file.as_mut() else {
                            return Poll::Ready(Some(Err(gone())));
                        };
                        if let Err(e) = Pin::new(file).start_seek(std::io::SeekFrom::Start(start)) {
                            return Poll::Ready(Some(Err(e)));
                        }
                        this.cursor = Cursor::Seeking { remaining: len };
                    }
                },
                Cursor::Seeking { remaining } => {
                    let Some(file) = this.file.as_mut() else {
                        return Poll::Ready(Some(Err(gone())));
                    };
                    match Pin::new(file).poll_complete(cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Some(Err(e))),
                        Poll::Ready(Ok(_)) => this.cursor = Cursor::Reading { remaining },
                    }
                }
                Cursor::Reading { remaining: 0 }
                | Cursor::Inflating {
                    skip: 0,
                    remaining: 0,
                } => this.cursor = Cursor::Next,
                Cursor::Inflating { skip, remaining } => {
                    let want = if skip > 0 { skip } else { remaining };
                    let want = usize::try_from(want).unwrap_or(CHUNK).min(CHUNK);
                    this.buf.resize(want, 0);
                    let n = match this.gz.as_mut().map(|(r, _)| r.read(&mut this.buf)) {
                        Some(Ok(n)) if n > 0 => n,
                        Some(Err(e)) => return Poll::Ready(Some(Err(e))),
                        _ => return Poll::Ready(Some(Err(gone()))),
                    };
                    if skip > 0 {
                        this.cursor = Cursor::Inflating {
                            skip: skip - n as u64,
                            remaining,
                        };
                        // One chunk per turn, so that a range deep inside the file does not hold the thread.
                        cx.waker().wake_by_ref();
                        return Poll::Pending;
                    }
                    let chunk = Bytes::copy_from_slice(&this.buf[..n]);
                    this.cursor = Cursor::Inflating {
                        skip,
                        remaining: remaining - n as u64,
                    };
                    this.sent(n);
                    return Poll::Ready(Some(Ok(Frame::data(chunk))));
                }
                Cursor::Reading { remaining } => {
                    let want = usize::try_from(remaining).unwrap_or(CHUNK).min(CHUNK);
                    this.buf.resize(want, 0);
                    let mut rb = ReadBuf::new(&mut this.buf);
                    let Some(file) = this.file.as_mut() else {
                        return Poll::Ready(Some(Err(gone())));
                    };
                    match Pin::new(file).poll_read(cx, &mut rb) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Some(Err(e))),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                return Poll::Ready(Some(Err(gone())));
                            }
                            let chunk = Bytes::copy_from_slice(rb.filled());
                            this.cursor = Cursor::Reading {
                                remaining: remaining - n as u64,
                            };
                            this.sent(n);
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
        self.total
            .map_or_else(SizeHint::default, SizeHint::with_exact)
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
        // ngx_http_test_if_unmodified: passes only if iums >= last_modified.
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

/// `ngx_parse_http_time` (RFC 1123, RFC 850, asctime) in epoch seconds.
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
    /// A half-open range `[start, end)`.
    Ranges(Vec<(u64, u64)>),
    NotSatisfiable,
}

/// nginx's default `large_client_header_buffers`: a longer header line is rejected there before it is read.
const MAX_RANGE: usize = 8 * 1024;

/// `ngx_http_range_header_filter`: the conditions of the headers `Range`/`If-Range`, then `ngx_http_range_parse`. A
/// value above [`MAX_RANGE`] is ignored, so the number of ranges and part headers per response is bounded.
fn range_plan(headers: &HeaderMap, stamp: &FileStamp, etag: &str) -> RangePlan {
    let Some(range) = headers.get(header::RANGE).map(HeaderValue::as_bytes) else {
        return RangePlan::Full;
    };
    if range.len() < 7 || range.len() > MAX_RANGE || !range[..6].eq_ignore_ascii_case(b"bytes=") {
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

/// `ngx_http_range_parse` with unlimited `max_ranges`.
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
    fn mime_matches_nginx() {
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
    fn etag_and_last_modified() {
        let s = FileStamp {
            mtime: 1_796_608_338,
            size: 9743,
        };
        assert_eq!(s.etag(), "\"6b161152-260f\"");
        assert_eq!(s.last_modified(), "Mon, 07 Dec 2026 01:52:18 GMT");
    }

    #[test]
    fn range_verified_against_oracle() {
        // Cases from curl against the oracle's nginx (www §2.13, stage S3).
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
        // Empty file: start == 0 and no ranges -> full 200.
        assert_eq!(parse_ranges(b"0-", 0), RangePlan::Full);
        // The limit on the length of the value also applies to files on disk.
        let s = FileStamp { mtime: 0, size: CL };
        let plan = |n: usize| {
            let value = format!("bytes={}-1", "0".repeat(n - 8));
            assert_eq!(value.len(), n);
            range_plan(&with(&[("range", &value)]), &s, "")
        };
        assert_eq!(plan(MAX_RANGE), RangePlan::Ranges(vec![(0, 2)]));
        assert_eq!(plan(MAX_RANGE + 1), RangePlan::Full);
    }

    #[test]
    fn weak_if_none_match() {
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

    /// SEC-6: the file is streamed in chunks, not read whole per request (formerly `tokio::fs::read`, including
    /// `Range: bytes=0-0`). The content stays the same for a full GET, one range, and multipart.
    #[tokio::test]
    async fn file_streamed_in_chunks() {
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

        // Full GET: the first frame is at most CHUNK, the frames joined = the file content.
        let res = serve(&Method::GET, &get(None), &path, "/big.js.map", stamp).await;
        assert_eq!(res.status(), StatusCode::OK);
        let mut body = res.into_body();
        let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
        assert!(first.len() <= CHUNK, "first frame {} bytes", first.len());
        let mut all = first.to_vec();
        all.extend_from_slice(&body.collect().await.unwrap().to_bytes());
        assert_eq!(all, data);

        // A range of 1 byte: only 1 byte is read and sent.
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

        // Ranges across chunk boundaries, and multipart.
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

        // HEAD without a body, Content-Length is still the file size.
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

    fn with(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.append(*k, HeaderValue::from_str(v).unwrap());
        }
        m
    }

    /// Measured on the oracle's nginx 1.26.3 (23 Dec 2026, `HEAD` of one JS bundle).
    #[test]
    fn accept_encoding_verified_against_oracle() {
        for (value, want) in [
            ("gzip", true),
            ("GZIP", true),
            ("gzip,deflate", true),
            ("gzip, deflate, br", true),
            ("deflate,gzip", true),
            ("br;q=1.0, gzip;q=0.5", true),
            ("x-gzip, gzip", true),
            ("gzip;", true),
            ("gzip; q=0.5", true),
            ("gzip ;q=0.5", true),
            ("gzip;Q=1", true),
            ("gzip;q=0.001", true),
            ("gzip;q=1.000", true),
            ("gzip;q=0.5 ", true),
            ("gzip;q=1 x", true),
            ("gzip,;q=0", true),
            ("gzip;q=1,gzip;q=0", true),
            ("gzip;q=0", false),
            ("gzip;q=0.000", false),
            ("gzip;q=0.0001", false),
            ("gzip;q=1.001", false),
            ("gzip;q=2", false),
            ("gzip;q=", false),
            ("gzip;q", false),
            ("gzip;q =1", false),
            ("gzip;q=01", false),
            ("gzip;q=.5", false),
            ("gzip;q=0.5x", false),
            ("gzip;x=1", false),
            ("gzip;q=0,gzip", false),
            ("gzip x", false),
            ("gzipx", false),
            ("x-gzip", false),
            ("x-gzip;gzip", false),
            ("deflate,\tgzip", false),
            ("gzip\t", false),
            ("*", false),
            ("", false),
        ] {
            assert_eq!(
                accepts_gzip(&with(&[("accept-encoding", value)])),
                want,
                "{value:?}"
            );
        }
        assert!(!accepts_gzip(&HeaderMap::new()));
        let two = |a: &str, b: &str| with(&[("accept-encoding", a), ("accept-encoding", b)]);
        assert!(accepts_gzip(&two("gzip", "br")) && !accepts_gzip(&two("br", "gzip")));
    }

    /// DEV-64: bundle assets are answered like the oracle's nginx, with and without gzip (measured 23 Dec 2026: status,
    /// `ETag`, `Vary`, `Content-Length`, `Accept-Ranges`, `Content-Range`).
    #[tokio::test]
    async fn bundle_assets_match_nginx() {
        use axum::body::HttpBody;
        use http_body_util::BodyExt;
        const JS: &str = "desk/doctype/todo/todo_list.js";
        let source = AssetSource::Pack(karat_upstream::frappe_app());
        let entry = karat_upstream::frappe_app().stat(JS).unwrap();
        let raw = karat_upstream::frappe_app().read(JS).unwrap().into_owned();
        let gz = karat_upstream::frappe_app().read_gz(JS).unwrap();
        let size = entry.size;
        let strong = format!("\"{:x}-{size:x}\"", entry.mtime);
        let weak = format!("W/{strong}");
        let full = size.to_string();
        let ask = async |method: Method, version, rel: &str, pairs: &[(&'static str, &str)]| {
            let uri = format!("/assets/{rel}");
            let res = serve_asset(&method, version, &with(pairs), &source, rel, &uri).await;
            let exact = res.body().size_hint().exact();
            let (parts, body) = res.into_parts();
            let bytes = body.collect().await.unwrap().to_bytes();
            let get = |k: header::HeaderName| {
                parts
                    .headers
                    .get(k)
                    .map(|v| v.to_str().unwrap().to_owned())
                    .unwrap_or_default()
            };
            let head = [
                header::ETAG,
                header::VARY,
                header::CONTENT_ENCODING,
                header::CONTENT_LENGTH,
                header::ACCEPT_RANGES,
                header::CONTENT_RANGE,
            ]
            .map(get);
            (parts.status.as_u16(), head, bytes, exact)
        };
        let vary = "Accept-Encoding";
        let gzip = ("accept-encoding", "gzip, deflate, br");
        let v11 = Version::HTTP_11;
        let get = Method::GET;

        let (status, head, body, exact) = ask(get.clone(), v11, JS, &[gzip]).await;
        assert_eq!(status, 200);
        assert_eq!(head, [weak.as_str(), vary, "gzip", "", "", ""]);
        assert_eq!((&body[..], exact), (gz, None));
        // `Range` is ignored if the answer is gzip.
        let (status, head, body, _) =
            ask(get.clone(), v11, JS, &[gzip, ("range", "bytes=0-9")]).await;
        assert_eq!((status, head[2].as_str(), &body[..]), (200, "gzip", gz));
        // HTTP/1.0 and clients without gzip get the full content.
        for (version, pairs) in [(Version::HTTP_10, &[gzip][..]), (v11, &[][..])] {
            let (status, head, body, _) = ask(get.clone(), version, JS, pairs).await;
            assert_eq!(status, 200);
            assert_eq!(head, [strong.as_str(), vary, "", &full, "bytes", ""]);
            assert_eq!(body, raw);
        }
        let (status, head, body, _) = ask(Method::HEAD, v11, JS, &[]).await;
        assert_eq!(
            (status, head[3].as_str(), body.len()),
            (200, full.as_str(), 0)
        );

        let range = format!("bytes 5-9/{size}");
        let (status, head, body, _) = ask(get.clone(), v11, JS, &[("range", "bytes=5-9")]).await;
        assert_eq!(status, 206);
        assert_eq!(head, [strong.as_str(), vary, "", "5", "", &range]);
        assert_eq!(body, raw[5..10]);
        let (status, head, body, exact) =
            ask(get.clone(), v11, JS, &[("range", "bytes=0-1,-2")]).await;
        assert_eq!((status, exact), (206, Some(body.len() as u64)));
        assert_eq!(head[3], body.len().to_string());
        assert!(
            body.windows(6)
                .any(|w| w == [b"\r\n\r\n", &raw[..2]].concat())
        );
        let none = format!("bytes */{size}");
        let (status, head, _, _) = ask(get.clone(), v11, JS, &[("range", "bytes=99999999-")]).await;
        assert_eq!((status, head[1].as_str(), &head[5]), (416, vary, &none));

        for tag in [&strong, &weak] {
            let (status, head, body, _) =
                ask(get.clone(), v11, JS, &[gzip, ("if-none-match", tag)]).await;
            assert_eq!((status, body.len()), (304, 0));
            assert_eq!(head, [strong.as_str(), "", "", "", "", ""]);
        }
        let (status, head, _, _) = ask(get.clone(), v11, JS, &[gzip, ("if-match", &weak)]).await;
        assert_eq!((status, head[1].as_str()), (412, ""));
        assert_eq!(ask(Method::POST, v11, JS, &[gzip]).await.0, 405);
        assert_eq!(
            ask(get.clone(), v11, "desk/tidak_ada.js", &[gzip]).await.0,
            404
        );
        assert_eq!(ask(get.clone(), v11, "desk", &[gzip]).await.0, 404);
        // A type outside `gzip_types` is sent uncompressed without `Vary`, even if it is stored as gz.
        let (_, head, body, _) = ask(get, v11, "hooks.py", &[gzip]).await;
        assert_eq!((head[1].as_str(), head[2].as_str()), ("", ""));
        assert_eq!(
            body,
            karat_upstream::frappe_app().read("hooks.py").unwrap()[..]
        );
    }

    /// SEC-6 for gz entries answered without gzip: decompressed in chunks, also for a range in the middle of the file
    /// and several ranges in ascending order. Backward or overlapping ranges and a `Range` above [`MAX_RANGE`] are
    /// answered with the full content.
    #[tokio::test]
    async fn gz_entry_decompressed_in_chunks() {
        use http_body_util::BodyExt;
        let pack = karat_upstream::frappe_app();
        let entry = pack.entries().iter().filter(|e| e.gz);
        let entry = entry.max_by_key(|e| e.size).unwrap();
        let raw = pack.read(entry.path).unwrap();
        assert!(raw.len() > 2 * CHUNK, "{}: {}", entry.path, raw.len());
        let source = AssetSource::Pack(pack);
        let ask = async |range: &str| {
            let headers = with(&[("range", range)]);
            let v11 = Version::HTTP_11;
            let mut res =
                serve_asset(&Method::GET, v11, &headers, &source, entry.path, "/x.bin").await;
            let mut body = Vec::new();
            while let Some(frame) = res.body_mut().frame().await {
                let data = frame.unwrap().into_data().unwrap();
                assert!(data.len() <= CHUNK, "{range}: {} byte", data.len());
                body.extend_from_slice(&data);
            }
            let length = &res.headers()[header::CONTENT_LENGTH];
            assert_eq!(length, &body.len().to_string(), "{range}");
            (res.status().as_u16(), body)
        };

        let middle = CHUNK + 5;
        let last = raw.len() - 1;
        for (range, from, to) in [
            (format!("bytes={middle}-{middle}"), middle, middle + 1),
            (format!("bytes=7-{middle}"), 7, middle + 1),
            (format!("bytes={middle}-"), middle, raw.len()),
            ("bytes=-3".to_owned(), raw.len() - 3, raw.len()),
        ] {
            let (status, body) = ask(&range).await;
            assert_eq!(status, 206, "{range}");
            assert!(body == raw[from..to], "{range}");
        }
        let (status, body) = ask(&format!("bytes=1-2,{middle}-{middle},{last}-")).await;
        assert_eq!(status, 206);
        let parts: Vec<&[u8]> = [&raw[1..3], &raw[middle..=middle], &raw[last..]].into();
        for part in parts {
            let part = [b"\r\n\r\n", part, b"\r\n--"].concat();
            assert!(body.windows(part.len()).any(|w| w == part));
        }
        let long = format!("bytes={}", "0-0,".repeat(MAX_RANGE / 4));
        for range in ["", "bytes=5-6,0-1", "bytes=0-5,5-6", &long] {
            let (status, body) = ask(range).await;
            assert_eq!(status, 200, "{range}");
            assert!(body == raw[..], "{range}");
        }
    }

    /// DEV-118: the Karat logo is served at the address of the Frappe logo from both asset sources; other assets are
    /// untouched.
    #[tokio::test]
    async fn karat_logo_from_every_source() {
        use http_body_util::BodyExt;
        let dir = std::env::temp_dir().join(format!("karat-logo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("frappe/images")).unwrap();
        std::fs::write(dir.join("frappe/images/frappe-favicon.svg"), b"frappe").unwrap();
        std::fs::write(dir.join("frappe/images/flow.png"), b"flow").unwrap();
        let sources = [
            AssetSource::Dir(dir.clone()),
            AssetSource::Pack(karat_upstream::frappe_app()),
        ];
        for source in &sources {
            for (rel, ty, start) in [
                (
                    "frappe/images/frappe-framework-logo.svg",
                    "image/svg+xml",
                    "<svg",
                ),
                ("frappe/images/frappe-favicon.svg", "image/svg+xml", "<svg"),
                (
                    "frappe/images/frappe-comp-logo.svg",
                    "image/svg+xml",
                    "<svg",
                ),
                (
                    "frappe/images/frappe-wordmark.png",
                    "image/png",
                    "\u{fffd}PNG",
                ),
            ] {
                let uri = format!("/assets/{rel}");
                let v11 = Version::HTTP_11;
                let ask = async |headers: &HeaderMap| {
                    serve_asset(&Method::GET, v11, headers, source, rel, &uri).await
                };
                let res = ask(&HeaderMap::new()).await;
                assert_eq!(res.status(), StatusCode::OK, "{source} {rel}");
                assert_eq!(res.headers()[header::CONTENT_TYPE], ty);
                let etag = res.headers()[header::ETAG].to_str().unwrap().to_owned();
                let body = res.into_body().collect().await.unwrap().to_bytes();
                assert!(String::from_utf8_lossy(&body).starts_with(start), "{rel}");
                assert_eq!(source.stat(rel).unwrap().unwrap().size, body.len() as u64);
                assert_eq!(source.read(rel).unwrap().unwrap()[..], body[..]);
                let again = ask(&with(&[("if-none-match", &etag)])).await;
                assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
            }
        }
        let other = sources[0].read("frappe/images/flow.png").unwrap().unwrap();
        assert_eq!(&other[..], b"flow");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The stylesheets of the Karat theme: from both sources, gz only if asked for, and their address contains a digest
    /// of the content.
    #[tokio::test]
    async fn karat_theme_from_every_source() {
        use http_body_util::BodyExt;
        let dir = std::env::temp_dir().join(format!("karat-tema-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sources = [
            AssetSource::Dir(dir.clone()),
            AssetSource::Pack(karat_upstream::frappe_app()),
        ];
        let v11 = Version::HTTP_11;
        let both = |source| brand::Look::ALL.map(|look| (source, look));
        for (source, look) in sources.iter().flat_map(both) {
            let url = brand::theme_css(look);
            let (path, version) = url.split_once("?v=").unwrap();
            assert_eq!(version.len(), 8, "{url}");
            let rel = path.strip_prefix("/assets/").unwrap();
            let ask = async |headers: &HeaderMap, rel: &str| {
                let uri = format!("/assets/{rel}");
                serve_asset(&Method::GET, v11, headers, source, rel, &uri).await
            };
            let res = ask(&HeaderMap::new(), rel).await;
            assert_eq!(res.status(), StatusCode::OK, "{source}");
            assert_eq!(res.headers()[header::CONTENT_TYPE], "text/css");
            assert!(!res.headers().contains_key(header::CONTENT_ENCODING));
            let plain = res.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(Some(&plain[..]), brand::asset(rel));

            let res = ask(&with(&[("accept-encoding", "gzip")]), rel).await;
            assert_eq!(res.headers()[header::CONTENT_ENCODING], "gzip");
            assert_eq!(res.headers()[header::VARY], "Accept-Encoding");
            let packed = res.into_body().collect().await.unwrap().to_bytes();
            assert!(packed.len() * 2 < plain.len(), "{}", packed.len());

            let js = ask(&HeaderMap::new(), "karat/js/look.js").await;
            assert_eq!(js.status(), StatusCode::OK);
            assert_eq!(js.headers()[header::CONTENT_TYPE], "application/javascript");
            let logo = ask(&HeaderMap::new(), "karat/images/logo-paper.svg").await;
            assert_eq!(logo.headers()[header::CONTENT_TYPE], "image/svg+xml");
            let font = ask(&HeaderMap::new(), "karat/fonts/karat-sans.woff2").await;
            assert_eq!(font.status(), StatusCode::OK);
            assert_eq!(font.headers()[header::CONTENT_TYPE], "font/woff2");
            assert_eq!(
                ask(&HeaderMap::new(), "karat/css/lain.css").await.status(),
                StatusCode::NOT_FOUND
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Themed Vue panel CSS = its original content followed by the Karat tokens; other files cannot be requested
    /// through that prefix.
    #[tokio::test]
    async fn vue_panel_css_contains_karat_tokens() {
        use http_body_util::BodyExt;
        let dir = std::env::temp_dir().join(format!("karat-panel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app/dist/island")).unwrap();
        std::fs::write(
            dir.join("app/dist/island/app.island.X1.css"),
            b":host{--a:1}",
        )
        .unwrap();
        std::fs::write(dir.join("app/dist/app.bundle.X1.css"), b"a{}").unwrap();
        std::fs::write(dir.join("app/dist/island/app.island.X1.js"), b"1").unwrap();
        let source = AssetSource::Dir(dir.clone());
        let ask = async |uri: &str| {
            let rel = uri.strip_prefix("/assets/").unwrap();
            serve_asset(
                &Method::GET,
                Version::HTTP_11,
                &HeaderMap::new(),
                &source,
                rel,
                uri,
            )
            .await
        };
        let of = |look| {
            brand::theme_island_css(look, "/assets/app/dist/island/app.island.X1.css").unwrap()
        };
        let url = of(brand::Look::Graphite);
        let path = url.split_once('?').unwrap().0;
        for _ in 0..2 {
            let res = ask(path).await;
            assert_eq!(res.status(), StatusCode::OK, "{path}");
            assert_eq!(res.headers()[header::CONTENT_TYPE], "text/css");
            let body = res.into_body().collect().await.unwrap().to_bytes();
            let body = String::from_utf8_lossy(&body);
            assert!(body.starts_with(":host{--a:1}\n"), "{body:.60}");
            assert!(body.len() > 60);
        }
        // Both looks have their own addition to the same file.
        let mut bodies = Vec::new();
        for look in brand::Look::ALL {
            let res = ask(of(look).split_once('?').unwrap().0).await;
            bodies.push(res.into_body().collect().await.unwrap().to_bytes());
        }
        assert_ne!(bodies[0], bodies[1]);
        // `bench build` rewrites a file with the same name: the old content does not stay behind in memory.
        std::fs::write(
            dir.join("app/dist/island/app.island.X1.css"),
            b":host{--a:1;--b:2}",
        )
        .unwrap();
        let body = ask(path).await.into_body().collect().await.unwrap();
        let body = body.to_bytes();
        assert!(body.starts_with(b":host{--a:1;--b:2}\n"));
        for bad in [
            "/assets/karat/island/graphite/app/dist/island/app.island.X2.css",
            "/assets/karat/island/graphite/app/dist/app.bundle.X1.css",
            "/assets/karat/island/graphite/app/dist/island/app.island.X1.js",
            "/assets/karat/island/graphite/../app/dist/island/app.island.X1.css",
            "/assets/karat/island/lain/app/dist/island/app.island.X1.css",
            "/assets/karat/island/app/dist/island/app.island.X1.css",
        ] {
            assert_eq!(ask(bad).await.status(), StatusCode::NOT_FOUND, "{bad}");
        }
        assert_eq!(
            brand::theme_island_css(brand::Look::Graphite, "/assets/app/dist/app.bundle.X1.css"),
            None
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
