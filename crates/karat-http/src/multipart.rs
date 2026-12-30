//! `multipart/form-data` parser in the style of Werkzeug 3.1.9 without a crate (M4-D9, FR-API-7): a port of
//! `werkzeug/sansio/multipart.py:MultipartDecoder` and `werkzeug/formparser.py:MultiPartParser.parse` /
//! `FormDataParser.parse`, plus `werkzeug/http.py:parse_options_header` for `Content-Type` and
//! `Content-Disposition`. Versions in the oracle image: Werkzeug 3.1.9, Python 3.14 (docs/m4/files.md 2.2).
//!
//! Replicated behaviour:
//!
//! - `Request.max_form_parts = 1000`: the 1001st part gives `RequestEntityTooLarge` (413), also if the body
//!   after it is broken (`MultipartDecoder.next_event` counts a part once its headers have been read).
//! - `max_form_memory_size = None` (patched by `frappe/app.py:Request`): large fields are only limited by
//!   `max_content_length` (enforced by the pipeline before parsing).
//! - Any `ValueError` (no boundary, a part header without `Content-Disposition`, headers that are not UTF-8, a last
//!   part without a closing boundary, garbage) is swallowed by `FormDataParser.parse(silent=True)`: form **and** files
//!   are empty, including the parts that were already parsed.
//! - Field values are decoded with the charset of the part if it is one of `ascii`, `us-ascii`, `utf-8`, `iso-8859-1`
//!   (`MultiPartParser.get_part_charset`), otherwise UTF-8; errors are replaced with U+FFFD (`errors="replace"`).
//! - Parts with a `filename` go into `request.files`, the rest into `request.form`; the order sent is kept.
//!
//! Karat reads the whole body before parsing (pipeline), then runs the same state machine over the full buffer
//! with "end of data" already known. The result equals Werkzeug's processing in chunks of 64 KiB, because
//! every boundary match in the full buffer is also found by the incremental processing (3.1.4 handles a `\r\n` that is
//! split between chunks). File content is not copied: [`FilePart::bytes`] is a [`Bytes`] slice of the request body
//! (files.md J16).

use axum::body::Bytes;
use karat_core::limits::PART_HEADER_BYTES;
use std::collections::HashMap;

/// `werkzeug.wrappers.Request.max_form_parts`.
pub const MAX_FORM_PARTS: usize = 1000;

/// One part with a `filename` (`werkzeug.datastructures.FileStorage`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePart {
    /// The `name` parameter of `Content-Disposition`; None if absent (Werkzeug stores the key `None`).
    pub field: Option<String>,
    /// `FileStorage.filename` (the `filename` parameter, after `parse_options_header`).
    pub filename: String,
    /// The `Content-Type` header of the part as is.
    pub content_type: Option<String>,
    /// The content of the part (a slice of the request body, no copy).
    pub bytes: Bytes,
}

/// `request.form` and `request.files` (in the order sent).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormData {
    /// Text fields; name None = a part without the `name` parameter.
    pub fields: Vec<(Option<String>, String)>,
    pub files: Vec<FilePart>,
}

impl FormData {
    /// `files[name]` (`MultiDict.__getitem__`: the first value).
    pub fn file(&self, name: &str) -> Option<&FilePart> {
        self.files.iter().find(|f| f.field.as_deref() == Some(name))
    }
}

/// Parse errors that Werkzeug does not swallow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MultipartError {
    /// `RequestEntityTooLarge` from `max_form_parts` (the Werkzeug 413 page).
    #[error("multipart exceeds max_form_parts")]
    TooManyParts,
    /// The header block of one part exceeds [`PART_HEADER_BYTES`] (the same 413, DEV-82).
    #[error("multipart part header exceeds the limit")]
    PartHeaderTooLarge,
}

/// `FormDataParser.parse` for the mimetype `multipart/form-data` (`mimetype`/`mimetype_params` from `Content-Type`
/// through [`parse_options_header`]). A Werkzeug `ValueError` becomes an empty [`FormData`].
pub fn parse(
    params: &[(String, String)],
    body: &Bytes,
    max_parts: usize,
) -> Result<FormData, MultipartError> {
    // `options.get("boundary", "").encode("ascii")`: empty -> ValueError; not ASCII -> UnicodeEncodeError
    // (a subclass of ValueError).
    let boundary = params
        .iter()
        .rev()
        .find(|(k, _)| k == "boundary")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    if boundary.is_empty() || !boundary.is_ascii() {
        return Ok(FormData::default());
    }
    match decode(boundary.as_bytes(), body, max_parts) {
        Ok(form) => Ok(form),
        Err(Fail::Value) => Ok(FormData::default()),
        Err(Fail::Entity(e)) => Err(e),
    }
}

enum Fail {
    /// `ValueError` (swallowed by `silent=True`).
    Value,
    /// `RequestEntityTooLarge`.
    Entity(MultipartError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Preamble,
    Part,
    Data,
    Epilogue,
}

/// The part being read.
struct Current {
    name: Option<String>,
    filename: Option<String>,
    content_type: Option<String>,
    charset: Charset,
}

/// The `MultipartDecoder` state machine over the full buffer, combined with the collector of `MultiPartParser.parse`.
fn decode(boundary: &[u8], body: &Bytes, max_parts: usize) -> Result<FormData, Fail> {
    let buf: &[u8] = body.as_ref();
    let mut marker = Vec::with_capacity(boundary.len() + 2);
    marker.extend_from_slice(b"--");
    marker.extend_from_slice(boundary);
    let marker = Needle::new(marker);
    let mut pos = 0usize;
    let mut state = State::Preamble;
    let mut parts = 0usize;
    let mut form = FormData::default();
    let mut current: Option<Current> = None;
    loop {
        match state {
            State::Preamble => {
                let ((_, end), epilogue) =
                    find_boundary(buf, pos, &marker, false).ok_or(Fail::Value)?;
                pos = end;
                state = if epilogue {
                    State::Epilogue
                } else {
                    State::Part
                };
            }
            State::Part => {
                let (start, end) = find_blank_line(buf, pos).ok_or(Fail::Value)?;
                if start - pos > PART_HEADER_BYTES {
                    return Err(Fail::Entity(MultipartError::PartHeaderTooLarge));
                }
                let headers = parse_headers(&buf[pos..start])?;
                // The last header ends with one CRLF; the empty line marks the start of the body, so its end is in the
                // middle.
                pos = (start + end) / 2;
                let disposition = header(&headers, "content-disposition").ok_or(Fail::Value)?;
                let (_, extra) = parse_options_header(disposition);
                let name = option(&extra, "name").map(str::to_owned);
                let filename = option(&extra, "filename").map(str::to_owned);
                let content_type = header(&headers, "content-type").map(str::to_owned);
                let charset = part_charset(content_type.as_deref());
                parts += 1;
                if parts > max_parts {
                    return Err(Fail::Entity(MultipartError::TooManyParts));
                }
                current = Some(Current {
                    name,
                    filename,
                    content_type,
                    charset,
                });
                state = State::Data;
            }
            State::Data => {
                // `_parse_data(start=True)`: the body of a part starts with a line break.
                let data_start = pos + line_break_len(buf, pos).ok_or(Fail::Value)?;
                // All data has been received: without a `boundary_re` match, Werkzeug ends up asking for more data
                // from a stream that is exhausted -> ValueError.
                let ((m_start, m_end), epilogue) =
                    find_boundary(buf, pos, &marker, true).ok_or(Fail::Value)?;
                let data_end = m_start.max(data_start);
                let data = body.slice(data_start..data_end);
                pos = m_end;
                state = if epilogue {
                    State::Epilogue
                } else {
                    State::Part
                };
                let Some(part) = current.take() else {
                    return Err(Fail::Value);
                };
                match part.filename {
                    Some(filename) => form.files.push(FilePart {
                        field: part.name,
                        filename,
                        content_type: part.content_type,
                        bytes: data,
                    }),
                    None => form.fields.push((part.name, part.charset.decode(&data))),
                }
            }
            State::Epilogue => return Ok(form),
        }
    }
}

/// `(?:\r\n|\n|\r)` in `buf[i..]`: the length of the match (the first alternative that matches).
fn line_break_len(buf: &[u8], i: usize) -> Option<usize> {
    match buf.get(i..)? {
        [b'\r', b'\n', ..] => Some(2),
        [b'\n' | b'\r', ..] => Some(1),
        _ => None,
    }
}

/// Python's `[^\S\n\r]` (bytes): space, tab, form feed, vertical tab.
fn is_hspace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0b | 0x0c)
}

/// The boundary tail `(--[^\S\n\r]*LB?|[^\S\n\r]*LB)` starting at `i`: `(end, epilogue)`.
fn boundary_suffix(buf: &[u8], i: usize) -> Option<(usize, bool)> {
    let skip_ws = |mut j: usize| {
        while buf.get(j).copied().is_some_and(is_hspace) {
            j += 1;
        }
        j
    };
    if buf.get(i..i + 2) == Some(b"--") {
        let j = skip_ws(i + 2);
        return Some((j + line_break_len(buf, j).unwrap_or(0), true));
    }
    let j = skip_ws(i);
    line_break_len(buf, j).map(|n| (j + n, false))
}

/// `preamble_re.search(buffer, pos)` (`lb_required = false`, the leading line break is optional) or
/// `boundary_re.search(data)` (`lb_required = true`): the leftmost match as `((start, end), epilogue)`.
fn find_boundary(
    buf: &[u8],
    from: usize,
    marker: &Needle,
    lb_required: bool,
) -> Option<((usize, usize), bool)> {
    marker.matches(buf, from).find_map(|at| {
        // The start of the leftmost match for this occurrence: `\r\n`, then `\n`/`\r` right before `--boundary`.
        let start = if at >= from + 2 && &buf[at - 2..at] == b"\r\n" {
            at - 2
        } else if at > from && matches!(buf[at - 1], b'\n' | b'\r') {
            at - 1
        } else if lb_required {
            return None;
        } else {
            at
        };
        let (end, epilogue) = boundary_suffix(buf, at + marker.bytes.len())?;
        Some(((start, end), epilogue))
    })
}

/// A pattern that is searched for repeatedly in the body, with a Knuth-Morris-Pratt failure table: the cost is linear
/// in the body whatever the length of the boundary and however many partial matches there are.
struct Needle {
    bytes: Vec<u8>,
    /// `fail[i]`: the length of the longest proper prefix of `bytes` that is also a suffix of `bytes[..=i]`.
    fail: Vec<usize>,
}

impl Needle {
    fn new(bytes: Vec<u8>) -> Needle {
        let mut fail = vec![0; bytes.len()];
        let mut k = 0;
        for i in 1..bytes.len() {
            while k > 0 && bytes[i] != bytes[k] {
                k = fail[k - 1];
            }
            if bytes[i] == bytes[k] {
                k += 1;
            }
            fail[i] = k;
        }
        Needle { bytes, fail }
    }

    /// All occurrences (they may overlap) in `buf[from..]`, from left to right.
    fn matches<'a>(&'a self, buf: &'a [u8], from: usize) -> impl Iterator<Item = usize> + 'a {
        let mut i = from;
        let mut k = 0;
        std::iter::from_fn(move || {
            let first = *self.bytes.first()?;
            while i < buf.len() {
                if k == 0 {
                    i += buf[i..].iter().position(|&b| b == first)?;
                }
                while k > 0 && buf[i] != self.bytes[k] {
                    k = self.fail[k - 1];
                }
                if buf[i] == self.bytes[k] {
                    k += 1;
                }
                i += 1;
                if k == self.bytes.len() {
                    k = self.fail[k - 1];
                    return Some(i - self.bytes.len());
                }
            }
            None
        })
    }
}

/// `BLANK_LINE_RE.search(buffer, pos)`: the leftmost `(?:\r\n\r\n|\r\r|\n\n)`.
fn find_blank_line(buf: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < buf.len() {
        let rest = &buf[i..];
        if rest.starts_with(b"\r\n\r\n") {
            return Some((i, i + 4));
        }
        if rest.starts_with(b"\r\r") || rest.starts_with(b"\n\n") {
            return Some((i, i + 2));
        }
        i += 1;
    }
    None
}

/// `MultipartDecoder._parse_headers`: the continuation `LB[ \t]` becomes a space, `splitlines()`, `strip(" \t")`,
/// strict `line.decode()` (UnicodeDecodeError = ValueError), `partition(":")`.
fn parse_headers(raw: &[u8]) -> Result<Vec<(String, String)>, Fail> {
    let mut joined = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if let Some(n) = line_break_len(raw, i)
            && matches!(raw.get(i + n), Some(b' ' | b'\t'))
        {
            joined.push(b' ');
            i += n + 1;
            continue;
        }
        joined.push(raw[i]);
        i += 1;
    }
    let mut out = Vec::new();
    for line in split_lines(&joined) {
        let line = trim_bytes(line, b" \t");
        if line.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(line).map_err(|_| Fail::Value)?;
        let (name, value) = text.split_once(':').unwrap_or((text, ""));
        out.push((
            name.trim_matches([' ', '\t']).to_owned(),
            value.trim_matches([' ', '\t']).to_owned(),
        ));
    }
    Ok(out)
}

/// `bytes.splitlines()`: separators `\r\n`, `\r`, `\n`.
fn split_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < data.len() {
        if let Some(n) = line_break_len(data, i) {
            out.push(&data[start..i]);
            i += n;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < data.len() {
        out.push(&data[start..]);
    }
    out
}

fn trim_bytes<'a>(mut s: &'a [u8], chars: &[u8]) -> &'a [u8] {
    while let [first, rest @ ..] = s
        && chars.contains(first)
    {
        s = rest;
    }
    while let [rest @ .., last] = s
        && chars.contains(last)
    {
        s = rest;
    }
    s
}

/// `Headers.get(name)`: case-insensitive, the first value.
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// `dict.get(key)` on the result of [`parse_options_header`] (keys are already lowercase; the last value wins as in a
/// dict).
fn option<'a>(options: &'a [(String, String)], key: &str) -> Option<&'a str> {
    options
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Charset decode field (`MultiPartParser.get_part_charset`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Charset {
    Utf8,
    Ascii,
    Latin1,
}

impl Charset {
    /// `bytes.decode(charset, "replace")`.
    fn decode(self, data: &[u8]) -> String {
        match self {
            Charset::Utf8 => String::from_utf8_lossy(data).into_owned(),
            Charset::Ascii => data
                .iter()
                .map(|&b| {
                    if b.is_ascii() {
                        char::from(b)
                    } else {
                        '\u{fffd}'
                    }
                })
                .collect(),
            Charset::Latin1 => data.iter().map(|&b| char::from(b)).collect(),
        }
    }
}

fn part_charset(content_type: Option<&str>) -> Charset {
    let Some(ct) = content_type.filter(|c| !c.is_empty()) else {
        return Charset::Utf8;
    };
    let (_, params) = parse_options_header(ct);
    match option(&params, "charset")
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("ascii" | "us-ascii") => Charset::Ascii,
        Some("iso-8859-1") => Charset::Latin1,
        _ => Charset::Utf8,
    }
}

/// `[\w!#$%&'*+\-.^`|~]` with `re.ASCII`.
fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_!#$%&'*+-.^`|~".contains(c)
}

/// `werkzeug.http.parse_options_header(value)`: `(value, options)`; lowercase keys, insertion order as in a dict
/// (the same key is overwritten in place; [`option`] takes the last value).
pub fn parse_options_header(value: &str) -> (String, Vec<(String, String)>) {
    let (head, rest) = value.split_once(';').unwrap_or((value, ""));
    let head = head.trim_matches([' ', '\t']).to_owned();
    let rest = rest.trim_matches([' ', '\t']);
    if head.is_empty() || rest.is_empty() {
        return (head, Vec::new());
    }
    let chars: Vec<char> = rest.chars().collect();
    let len = chars.len();
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut scan = 0usize;
    while scan < len {
        // `_parameter_key_re.match(rest, scan_pos)`: a token, then `=`.
        let mut k = scan;
        while k < len && is_token_char(chars[k]) {
            k += 1;
        }
        if k > scan && k < len && chars[k] == '=' {
            let pk: String = chars[scan..k].iter().collect::<String>().to_lowercase();
            scan = k + 1;
            let mut v = scan;
            while v < len && is_token_char(chars[v]) {
                v += 1;
            }
            if v > scan {
                parts.push((pk, chars[scan..v].iter().collect()));
            } else if chars.get(scan) == Some(&'"') {
                let mut q = scan + 1;
                let mut closed = false;
                while q < len {
                    if chars[q] == '\\' && matches!(chars.get(q + 1), Some('\\' | '"')) {
                        q += 2;
                    } else if chars[q] == '"' {
                        q += 1;
                        parts.push((pk.clone(), chars[scan..q].iter().collect()));
                        scan = q;
                        closed = true;
                        break;
                    } else {
                        q += 1;
                    }
                }
                if !closed {
                    break;
                }
            }
        }
        // `_parameter_delimiter_re.search(rest, scan_pos)`: the next `;[ \t]*`.
        match chars[scan.min(len)..].iter().position(|&c| c == ';') {
            Some(p) => {
                scan += p + 1;
                while scan < len && matches!(chars[scan], ' ' | '\t') {
                    scan += 1;
                }
            }
            None => break,
        }
    }
    let mut options: Options<String> = Options::default();
    let mut continuations: Options<Vec<String>> = Options::default();
    let mut continuation_encodings: Options<String> = Options::default();
    for (pk, pv) in parts {
        let (key, has_continuation, has_charset) = split_mark(&pk);
        let mut pv = pv;
        let mut encoding: Option<String> = None;
        if has_charset {
            if let Some((enc, val)) = charset_value(&pv) {
                encoding = Some(known_encoding(enc));
                pv = val.to_owned();
            }
            if encoding.as_deref().is_none_or(str::is_empty) && has_continuation {
                encoding = continuation_encodings.get_mut(&key).cloned();
            }
            if let Some(enc) = encoding.as_deref()
                && matches!(enc, "ascii" | "us-ascii" | "utf-8" | "iso-8859-1")
            {
                pv = percent_unquote(&pv, enc);
            }
        } else {
            pv = unquote_header_value(&pv).replace("%22", "\"");
        }
        if has_continuation {
            options.remove(&key);
            if let Some(enc) = encoding.filter(|e| !e.is_empty()) {
                continuation_encodings.set(&key, enc);
            }
            match continuations.get_mut(&key) {
                Some(list) => list.push(pv),
                None => continuations.set(&key, vec![pv]),
            }
        } else {
            continuations.remove(&key);
            continuation_encodings.remove(&key);
            options.set(&key, pv);
        }
    }
    for (key, list) in continuations.into_pairs() {
        options.set(&key, list.concat());
    }
    (head, options.into_pairs().collect())
}

/// As much of a Python `dict` as [`parse_options_header`] needs: insertion order, the value of an old key is
/// overwritten in place, a key that is deleted and then inserted again moves to the end. All operations are O(1), so a
/// header is linear in the number of parameters.
struct Options<V> {
    items: Vec<Option<(String, V)>>,
    index: HashMap<String, usize>,
}

impl<V> Default for Options<V> {
    fn default() -> Self {
        Options {
            items: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<V> Options<V> {
    fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        let at = *self.index.get(key)?;
        self.items[at].as_mut().map(|(_, v)| v)
    }

    fn set(&mut self, key: &str, value: V) {
        if let Some(old) = self.get_mut(key) {
            *old = value;
            return;
        }
        self.index.insert(key.to_owned(), self.items.len());
        self.items.push(Some((key.to_owned(), value)));
    }

    fn remove(&mut self, key: &str) {
        if let Some(at) = self.index.remove(key) {
            self.items[at] = None;
        }
    }

    fn into_pairs(self) -> impl Iterator<Item = (String, V)> {
        self.items.into_iter().flatten()
    }
}

/// The encoding of a continuation, stored per key: only names known to upstream have an effect, so other names are
/// represented by one short marker that is not empty.
fn known_encoding(enc: &str) -> String {
    let enc = enc.to_lowercase();
    if enc.is_empty() || matches!(enc.as_str(), "ascii" | "us-ascii" | "utf-8" | "iso-8859-1") {
        enc
    } else {
        "?".to_owned()
    }
}

/// `_parameter_mark_re = (?:\*(\d+))?(\*)?$` at the end of a key: `(key without marker, continuation, charset)`.
fn split_mark(pk: &str) -> (String, bool, bool) {
    let mut end = pk.len();
    let has_charset = pk.ends_with('*');
    if has_charset {
        end -= 1;
    }
    let digits = pk[..end]
        .bytes()
        .rev()
        .take_while(u8::is_ascii_digit)
        .count();
    let has_continuation = digits > 0 && pk[..end - digits].ends_with('*');
    if has_continuation {
        end -= digits + 1;
    }
    (pk[..end].to_owned(), has_continuation, has_charset)
}

/// `_charset_value_re`: `charset'lang'value` (charset/lang tokens without `'`, the value token has at least one
/// character).
fn charset_value(pv: &str) -> Option<(&str, &str)> {
    let tok = |s: &str, quote_ok: bool| {
        s.chars()
            .all(|c| is_token_char(c) && (quote_ok || c != '\''))
    };
    let (charset, rest) = pv.split_once('\'')?;
    let (lang, value) = rest.split_once('\'')?;
    (tok(charset, false) && tok(lang, false) && !value.is_empty() && tok(value, true))
        .then_some((charset, value))
}

/// `urllib.parse.unquote(s, encoding, errors="replace")`.
fn percent_unquote(s: &str, encoding: &str) -> String {
    let bytes = s.as_bytes();
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let (Some(h), Some(l)) = (
                bytes.get(i + 1).copied().and_then(hex),
                bytes.get(i + 2).copied().and_then(hex),
            )
        {
            raw.push(h * 16 + l);
            i += 3;
            continue;
        }
        raw.push(bytes[i]);
        i += 1;
    }
    match encoding {
        "ascii" | "us-ascii" => Charset::Ascii.decode(&raw),
        "iso-8859-1" => Charset::Latin1.decode(&raw),
        _ => Charset::Utf8.decode(&raw),
    }
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// `unquote_header_value`: double quotes are dropped and `\\(.)` becomes its character (a dot without DOTALL).
fn unquote_header_value(value: &str) -> String {
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        let inner = &value[1..value.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut it = inner.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\\'
                && let Some(&next) = it.peek()
                && next != '\n'
            {
                out.push(next);
                it.next();
                continue;
            }
            out.push(c);
        }
        return out;
    }
    value.to_owned()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn params(ct: &str) -> Vec<(String, String)> {
        parse_options_header(ct).1
    }

    fn run(body: &[u8]) -> Result<FormData, MultipartError> {
        parse(
            &params("multipart/form-data; boundary=XyZ"),
            &Bytes::copy_from_slice(body),
            MAX_FORM_PARTS,
        )
    }

    fn field(name: &str, value: &str) -> (Option<String>, String) {
        (Some(name.to_owned()), value.to_owned())
    }

    #[test]
    fn browser_shape() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a b.txt\"\r\nContent-Type: text/plain\r\n\r\nisi\r\nbaris2\r\n--XyZ\r\nContent-Disposition: form-data; name=\"is_private\"\r\n\r\n1\r\n--XyZ\r\nContent-Disposition: form-data; name=\"folder\"\r\n\r\nHome/Attachments\r\n--XyZ--\r\n";
        let f = run(body).unwrap();
        assert_eq!(
            f.fields,
            vec![
                field("is_private", "1"),
                field("folder", "Home/Attachments")
            ]
        );
        let file = f.file("file").unwrap();
        assert_eq!(file.filename, "a b.txt");
        assert_eq!(file.content_type.as_deref(), Some("text/plain"));
        assert_eq!(file.bytes.as_ref(), b"isi\r\nbaris2");
    }

    #[test]
    fn empty_value_and_missing_blank_line() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n\r\n--XyZ\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n--XyZ--";
        let f = run(body).unwrap();
        assert_eq!(f.fields, vec![field("a", ""), field("b", "")]);
    }

    #[test]
    fn value_error_empties_everything() {
        // A last part without a closing boundary.
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--XyZ\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\npotong";
        assert_eq!(run(body).unwrap(), FormData::default());
        // Without Content-Disposition.
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--XyZ\r\nX-A: b\r\n\r\n2\r\n--XyZ--\r\n";
        assert_eq!(run(body).unwrap(), FormData::default());
        // Headers that are not UTF-8.
        let body =
            b"--XyZ\r\nContent-Disposition: form-data; name=\"\xff\"\r\n\r\n1\r\n--XyZ--\r\n";
        assert_eq!(run(body).unwrap(), FormData::default());
        // Garbage and no boundary.
        assert_eq!(run(b"sampah").unwrap(), FormData::default());
        let f = parse(
            &params("multipart/form-data"),
            &Bytes::from_static(b"--XyZ--"),
            1000,
        );
        assert_eq!(f.unwrap(), FormData::default());
        let f = parse(
            &params("multipart/form-data; boundary=\"\u{e9}\""),
            &Bytes::from_static(b"x"),
            1000,
        );
        assert_eq!(f.unwrap(), FormData::default());
    }

    #[test]
    fn part_limit() {
        let part = b"--XyZ\r\nContent-Disposition: form-data; name=\"k\"\r\n\r\nv\r\n";
        let mut body = part.repeat(1000);
        body.extend_from_slice(b"--XyZ--\r\n");
        assert_eq!(run(&body).unwrap().fields.len(), 1000);
        let mut body = part.repeat(1001);
        body.extend_from_slice(b"--XyZ--\r\n");
        assert_eq!(run(&body), Err(MultipartError::TooManyParts));
        // Still 413 although the body after it is broken.
        let body = part.repeat(1001);
        assert_eq!(run(&body), Err(MultipartError::TooManyParts));
    }

    /// The header block of one part exactly at the limit is accepted; one more byte gives 413 (DEV-82). Without the
    /// closing empty line it is still a `ValueError` as upstream, whatever the length.
    #[test]
    fn part_header_limit() {
        let head = "Content-Disposition: form-data; name=\"k\"\r\nX-Isi: ";
        let body = |n: usize| {
            let fill = "x".repeat(n - head.len());
            format!("--XyZ\r\n{head}{fill}\r\n\r\nv\r\n--XyZ--\r\n").into_bytes()
        };
        let ok = run(&body(PART_HEADER_BYTES)).unwrap();
        assert_eq!(ok.fields, vec![field("k", "v")]);
        assert_eq!(
            run(&body(PART_HEADER_BYTES + 1)),
            Err(MultipartError::PartHeaderTooLarge)
        );
        let open = format!("--XyZ\r\n{head}{}", "x".repeat(2 * PART_HEADER_BYTES));
        assert_eq!(run(open.as_bytes()).unwrap(), FormData::default());
    }

    /// The cost is linear in the number of parameters and in the body times the length of the boundary. The sizes are
    /// chosen so that a quadratic implementation takes minutes; the time limit is generous for a busy machine.
    #[test]
    fn linear_cost() {
        let start = std::time::Instant::now();
        let n = 100_000;
        let mut header = String::from("form-data");
        for i in 0..n {
            header.push_str(&format!(";a{i}=1;b{i}*0=2"));
        }
        let (_, options) = parse_options_header(&header);
        assert_eq!(options.len(), 2 * n);
        assert_eq!(options[0], ("a0".to_owned(), "1".to_owned()));
        assert_eq!(options[n], ("b0".to_owned(), "2".to_owned()));

        let boundary = format!("{}x", "-".repeat(200_000));
        let body = Bytes::from(vec![b'-'; 4 << 20]);
        let form = parse(&[("boundary".into(), boundary)], &body, MAX_FORM_PARTS);
        assert_eq!(form.unwrap(), FormData::default());
        let elapsed = start.elapsed();
        assert!(elapsed.as_secs() < 20, "{elapsed:?}");
    }

    /// Overlapping occurrences of the boundary are all found, from left to right.
    #[test]
    fn overlapping_search() {
        let at = |pat: &str, text: &str, from: usize| -> Vec<usize> {
            Needle::new(pat.into())
                .matches(text.as_bytes(), from)
                .collect()
        };
        assert_eq!(at("--a", "--a--b---a", 0), [0, 7]);
        assert_eq!(at("----", "-------", 0), [0, 1, 2, 3]);
        assert_eq!(at("----", "-------", 2), [2, 3]);
        assert_eq!(at("abab", "abababcabab", 1), [2, 7]);
        assert_eq!(at("--a", "--", 0), Vec::<usize>::new());
        // Content with the same prefix as the boundary: a match without a valid ending is skipped.
        let body = b"-----\r\nContent-Disposition: form-data; name=a\r\n\r\n------x\r\n-------\r\n";
        let f = parse(
            &[("boundary".into(), "---".into())],
            &Bytes::from_static(body),
            1000,
        );
        assert_eq!(f.unwrap().fields, vec![field("a", "------x")]);
    }

    #[test]
    fn part_charset_and_invalid_utf8() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n\xffx\r\n--XyZ\r\nContent-Disposition: form-data; name=\"b\"\r\nContent-Type: text/plain; charset=ISO-8859-1\r\n\r\n\xe9\r\n--XyZ\r\nContent-Disposition: form-data; name=\"c\"\r\nContent-Type: text/plain; charset=ascii\r\n\r\n\xe9z\r\n--XyZ\r\nContent-Disposition: form-data; name=\"d\"\r\nContent-Type: text/plain; charset=cp1252\r\n\r\n\xe9\r\n--XyZ--";
        let f = run(body).unwrap();
        assert_eq!(
            f.fields,
            vec![
                field("a", "\u{fffd}x"),
                field("b", "\u{e9}"),
                field("c", "\u{fffd}z"),
                field("d", "\u{fffd}"),
            ]
        );
    }

    #[test]
    fn mixed_line_breaks_and_preamble() {
        let body = b"preamble\n--XyZ  \nContent-Disposition: form-data;\n\tname=a\n\nv1\r--XyZ\rContent-Disposition: form-data; name=b\r\rv2\n--XyZ--  \r\nepilog";
        let f = run(body).unwrap();
        assert_eq!(f.fields, vec![field("a", "v1"), field("b", "v2")]);
    }

    #[test]
    fn boundary_inside_content_without_line_break() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"f\"; filename=\"x\"\r\n\r\nab--XyZcd\r\n--XyZx\r\n--XyZ--\r\n";
        let f = run(body).unwrap();
        assert_eq!(f.files[0].bytes.as_ref(), b"ab--XyZcd\r\n--XyZx");
    }

    #[test]
    fn without_name_and_empty_filename() {
        let body = b"--XyZ\r\nContent-Disposition: form-data\r\n\r\nv\r\n--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"\"\r\n\r\n\r\n--XyZ--";
        let f = run(body).unwrap();
        assert_eq!(f.fields, vec![(None, "v".to_owned())]);
        assert_eq!(f.files[0].filename, "");
        assert_eq!(f.files[0].bytes.as_ref(), b"");
    }

    #[test]
    fn options_header_matches_werkzeug() {
        assert_eq!(
            parse_options_header("text/html; charset=UTF-8"),
            ("text/html".into(), vec![("charset".into(), "UTF-8".into())])
        );
        assert_eq!(parse_options_header(""), (String::new(), vec![]));
        assert_eq!(
            parse_options_header("form-data"),
            ("form-data".into(), vec![])
        );
        // Quotes, escapes, %22, lowercase keys, invalid parts skipped.
        let (v, o) =
            parse_options_header(r#"form-data; NAME="a\"b"; filename="x%22y.txt"; bad; k=v"#);
        assert_eq!(v, "form-data");
        assert_eq!(
            o,
            vec![
                ("name".into(), "a\"b".into()),
                ("filename".into(), "x\"y.txt".into()),
                ("k".into(), "v".into()),
            ]
        );
        // RFC 2231 charset and continuations.
        let (_, o) = parse_options_header(
            "attachment; filename*=UTF-8''r%C3%A9sum%C3%A9.txt; title*0*=us-ascii'en'a%20; title*1=b",
        );
        assert_eq!(
            o,
            vec![
                ("filename".into(), "r\u{e9}sum\u{e9}.txt".into()),
                ("title".into(), "a b".into()),
            ]
        );
        // Unknown charset: the charset prefix is dropped, the value stays percent-encoded.
        let (_, o) = parse_options_header("a; f*=cp1252''x%20y");
        assert_eq!(o, vec![("f".into(), "x%20y".into())]);
        // The quote is not closed: stop.
        let (_, o) = parse_options_header("a; x=1; y=\"abc; z=2");
        assert_eq!(o, vec![("x".into(), "1".into())]);
    }

    #[test]
    fn content_is_not_copied() {
        let body = Bytes::from_static(
            b"--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"b\"\r\n\r\n0123456789\r\n--XyZ--",
        );
        let f = parse(&params("multipart/form-data; boundary=XyZ"), &body, 10).unwrap();
        let slice = &f.files[0].bytes;
        let base = body.as_ptr() as usize;
        let at = slice.as_ptr() as usize;
        assert!(at >= base && at + slice.len() <= base + body.len());
    }
}
