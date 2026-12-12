//! Parser `multipart/form-data` gaya Werkzeug 3.1.9 tanpa crate (M4-D9, FR-API-7): port
//! `werkzeug/sansio/multipart.py:MultipartDecoder` dan `werkzeug/formparser.py:MultiPartParser.parse` /
//! `FormDataParser.parse`, plus `werkzeug/http.py:parse_options_header` untuk `Content-Type` dan
//! `Content-Disposition`. Versi di image oracle: Werkzeug 3.1.9, Python 3.14 (docs/m4/files.md 2.2).
//!
//! Perilaku yang ditiru:
//!
//! - `Request.max_form_parts = 1000`: bagian ke-1001 menghasilkan `RequestEntityTooLarge` (413), juga bila body
//!   sesudahnya rusak (`MultipartDecoder.next_event` menghitung bagian saat header bagian selesai dibaca).
//! - `max_form_memory_size = None` (dipatch `frappe/app.py:Request`): field besar hanya dibatasi
//!   `max_content_length` (ditegakkan pipeline sebelum parse).
//! - `ValueError` apa pun (boundary tidak ada, header bagian tanpa `Content-Disposition`, header bukan UTF-8,
//!   bagian terakhir tanpa boundary penutup, sampah) ditelan `FormDataParser.parse(silent=True)`: form **dan** files
//!   kosong, termasuk bagian yang sudah ter-parse sebelumnya.
//! - Nilai field di-decode dengan charset bagian bila salah satu dari `ascii`, `us-ascii`, `utf-8`, `iso-8859-1`
//!   (`MultiPartParser.get_part_charset`), selain itu UTF-8; galat diganti U+FFFD (`errors="replace"`).
//! - Bagian ber-`filename` masuk `request.files`, sisanya `request.form`; urutan kiriman dipertahankan.
//!
//! Karat membaca body utuh sebelum parse (pipeline), lalu menjalankan mesin status yang sama atas seluruh buffer
//! dengan "data selesai" sudah diketahui. Hasilnya sama dengan pemrosesan per potongan 64 KiB Werkzeug, karena
//! setiap kecocokan boundary di buffer penuh juga ditemukan pada pemrosesan bertahap (3.1.4 menangani `\r\n` yang
//! terbelah potongan). Isi berkas tidak disalin: [`FilePart::bytes`] adalah slice [`Bytes`] dari body request
//! (files.md J16).

use axum::body::Bytes;

/// `werkzeug.wrappers.Request.max_form_parts`.
pub const MAX_FORM_PARTS: usize = 1000;

/// Satu bagian ber-`filename` (`werkzeug.datastructures.FileStorage`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePart {
    /// Parameter `name` `Content-Disposition`; None bila tidak ada (Werkzeug menyimpan key `None`).
    pub field: Option<String>,
    /// `FileStorage.filename` (parameter `filename`, sesudah `parse_options_header`).
    pub filename: String,
    /// Header `Content-Type` bagian apa adanya.
    pub content_type: Option<String>,
    /// Isi bagian (slice body request, tanpa salinan).
    pub bytes: Bytes,
}

/// `request.form` dan `request.files` (urutan kiriman).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormData {
    /// Field teks; nama None = bagian tanpa parameter `name`.
    pub fields: Vec<(Option<String>, String)>,
    pub files: Vec<FilePart>,
}

impl FormData {
    /// `files[name]` (`MultiDict.__getitem__`: nilai pertama).
    pub fn file(&self, name: &str) -> Option<&FilePart> {
        self.files.iter().find(|f| f.field.as_deref() == Some(name))
    }
}

/// Galat parse yang tidak ditelan Werkzeug.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MultipartError {
    /// `RequestEntityTooLarge` dari `max_form_parts` (413 halaman Werkzeug).
    #[error("multipart melewati max_form_parts")]
    TooManyParts,
}

/// `FormDataParser.parse` untuk mimetype `multipart/form-data` (`mimetype`/`mimetype_params` dari `Content-Type`
/// lewat [`parse_options_header`]). `ValueError` Werkzeug menjadi [`FormData`] kosong.
pub fn parse(
    params: &[(String, String)],
    body: &Bytes,
    max_parts: usize,
) -> Result<FormData, MultipartError> {
    // `options.get("boundary", "").encode("ascii")`: kosong -> ValueError; bukan ASCII -> UnicodeEncodeError
    // (subkelas ValueError).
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
        Err(Fail::TooManyParts) => Err(MultipartError::TooManyParts),
    }
}

enum Fail {
    /// `ValueError` (ditelan `silent=True`).
    Value,
    TooManyParts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Preamble,
    Part,
    Data,
    Epilogue,
}

/// Bagian yang sedang dibaca.
struct Current {
    name: Option<String>,
    filename: Option<String>,
    content_type: Option<String>,
    charset: Charset,
}

/// Mesin status `MultipartDecoder` atas buffer penuh, digabung dengan pengumpul `MultiPartParser.parse`.
fn decode(boundary: &[u8], body: &Bytes, max_parts: usize) -> Result<FormData, Fail> {
    let buf: &[u8] = body.as_ref();
    let mut marker = Vec::with_capacity(boundary.len() + 2);
    marker.extend_from_slice(b"--");
    marker.extend_from_slice(boundary);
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
                let headers = parse_headers(&buf[pos..start])?;
                // Header terakhir diakhiri satu CRLF; baris kosong menandai awal body, jadi akhirnya di tengah.
                pos = (start + end) / 2;
                let disposition = header(&headers, "content-disposition").ok_or(Fail::Value)?;
                let (_, extra) = parse_options_header(disposition);
                let name = option(&extra, "name").map(str::to_owned);
                let filename = option(&extra, "filename").map(str::to_owned);
                let content_type = header(&headers, "content-type").map(str::to_owned);
                let charset = part_charset(content_type.as_deref());
                parts += 1;
                if parts > max_parts {
                    return Err(Fail::TooManyParts);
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
                // `_parse_data(start=True)`: body bagian dimulai dengan line break.
                let data_start = pos + line_break_len(buf, pos).ok_or(Fail::Value)?;
                // Seluruh data sudah diterima: tanpa kecocokan `boundary_re`, Werkzeug akhirnya meminta data lagi
                // pada stream yang sudah habis -> ValueError.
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

/// `(?:\r\n|\n|\r)` di `buf[i..]`: panjang kecocokan (alternatif pertama yang cocok).
fn line_break_len(buf: &[u8], i: usize) -> Option<usize> {
    match buf.get(i..)? {
        [b'\r', b'\n', ..] => Some(2),
        [b'\n' | b'\r', ..] => Some(1),
        _ => None,
    }
}

/// `[^\S\n\r]` Python (bytes): spasi, tab, form feed, vertical tab.
fn is_hspace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0b | 0x0c)
}

/// Ekor boundary `(--[^\S\n\r]*LB?|[^\S\n\r]*LB)` mulai `i`: `(akhir, epilogue)`.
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

/// `preamble_re.search(buffer, pos)` (`lb_required = false`, line break di depan opsional) atau
/// `boundary_re.search(data)` (`lb_required = true`): kecocokan paling kiri sebagai `((awal, akhir), epilogue)`.
fn find_boundary(
    buf: &[u8],
    from: usize,
    marker: &[u8],
    lb_required: bool,
) -> Option<((usize, usize), bool)> {
    let mut k = from;
    while k + marker.len() <= buf.len() {
        let at = k + find(&buf[k..], marker)?;
        // Awal kecocokan paling kiri untuk kemunculan ini: `\r\n`, lalu `\n`/`\r` tepat sebelum `--boundary`.
        let start = if at >= from + 2 && &buf[at - 2..at] == b"\r\n" {
            Some(at - 2)
        } else if at > from && matches!(buf[at - 1], b'\n' | b'\r') {
            Some(at - 1)
        } else if lb_required {
            None
        } else {
            Some(at)
        };
        if let Some(start) = start
            && let Some((end, epilogue)) = boundary_suffix(buf, at + marker.len())
        {
            return Some(((start, end), epilogue));
        }
        k = at + 1;
    }
    None
}

/// Posisi pertama `needle` di `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let first = *needle.first()?;
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        i += hay[i..].iter().position(|&b| b == first)?;
        if i + needle.len() > hay.len() {
            return None;
        }
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `BLANK_LINE_RE.search(buffer, pos)`: `(?:\r\n\r\n|\r\r|\n\n)` paling kiri.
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

/// `MultipartDecoder._parse_headers`: sambungan `LB[ \t]` menjadi spasi, `splitlines()`, `strip(" \t")`,
/// `line.decode()` ketat (UnicodeDecodeError = ValueError), `partition(":")`.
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

/// `bytes.splitlines()`: pemisah `\r\n`, `\r`, `\n`.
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

/// `Headers.get(name)`: tanpa beda huruf, nilai pertama.
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// `dict.get(key)` atas hasil [`parse_options_header`] (key sudah huruf kecil; nilai terakhir menang seperti dict).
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

/// `[\w!#$%&'*+\-.^`|~]` dengan `re.ASCII`.
fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_!#$%&'*+-.^`|~".contains(c)
}

/// `werkzeug.http.parse_options_header(value)`: `(value, options)`; key huruf kecil, urutan sisip seperti dict
/// (key yang sama ditimpa di tempat; [`option`] mengambil nilai terakhir).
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
        // `_parameter_key_re.match(rest, scan_pos)`: token lalu `=`.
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
        // `_parameter_delimiter_re.search(rest, scan_pos)`: `;[ \t]*` berikutnya.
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
    let mut options: Vec<(String, String)> = Vec::new();
    let mut continuations: Vec<(String, Vec<String>)> = Vec::new();
    let mut continuation_encodings: Vec<(String, String)> = Vec::new();
    for (pk, pv) in parts {
        let (key, has_continuation, has_charset) = split_mark(&pk);
        let mut pv = pv;
        let mut encoding: Option<String> = None;
        if has_charset {
            if let Some((enc, val)) = charset_value(&pv) {
                encoding = Some(enc.to_lowercase());
                pv = val.to_owned();
            }
            if encoding.as_deref().is_none_or(str::is_empty) && has_continuation {
                encoding = continuation_encodings
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, e)| e.clone());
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
            options.retain(|(k, _)| *k != key);
            match continuations.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push(pv),
                None => continuations.push((key.clone(), vec![pv])),
            }
            if let Some(enc) = encoding.filter(|e| !e.is_empty()) {
                match continuation_encodings.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, e)) => *e = enc,
                    None => continuation_encodings.push((key.clone(), enc)),
                }
            }
        } else {
            continuations.retain(|(k, _)| *k != key);
            continuation_encodings.retain(|(k, _)| *k != key);
            match options.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => *v = pv,
                None => options.push((key, pv)),
            }
        }
    }
    for (key, list) in continuations {
        let joined = list.concat();
        match options.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => *v = joined,
            None => options.push((key, joined)),
        }
    }
    (head, options)
}

/// `_parameter_mark_re = (?:\*(\d+))?(\*)?$` di akhir key: `(key tanpa penanda, lanjutan, charset)`.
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

/// `_charset_value_re`: `charset'lang'value` (charset/lang token tanpa `'`, value token minimal satu karakter).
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

/// `unquote_header_value`: kutip ganda dibuang dan `\\(.)` menjadi karakternya (titik tanpa DOTALL).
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
    fn bentuk_browser() {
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
    fn nilai_kosong_dan_tanpa_baris_kosong() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n\r\n--XyZ\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n--XyZ--";
        let f = run(body).unwrap();
        assert_eq!(f.fields, vec![field("a", ""), field("b", "")]);
    }

    #[test]
    fn value_error_mengosongkan_semua() {
        // Bagian terakhir tanpa boundary penutup.
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--XyZ\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\npotong";
        assert_eq!(run(body).unwrap(), FormData::default());
        // Tanpa Content-Disposition.
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--XyZ\r\nX-A: b\r\n\r\n2\r\n--XyZ--\r\n";
        assert_eq!(run(body).unwrap(), FormData::default());
        // Header bukan UTF-8.
        let body =
            b"--XyZ\r\nContent-Disposition: form-data; name=\"\xff\"\r\n\r\n1\r\n--XyZ--\r\n";
        assert_eq!(run(body).unwrap(), FormData::default());
        // Sampah dan boundary tidak ada.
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
    fn batas_bagian() {
        let part = b"--XyZ\r\nContent-Disposition: form-data; name=\"k\"\r\n\r\nv\r\n";
        let mut body = part.repeat(1000);
        body.extend_from_slice(b"--XyZ--\r\n");
        assert_eq!(run(&body).unwrap().fields.len(), 1000);
        let mut body = part.repeat(1001);
        body.extend_from_slice(b"--XyZ--\r\n");
        assert_eq!(run(&body), Err(MultipartError::TooManyParts));
        // 413 tetap walau body sesudahnya rusak.
        let body = part.repeat(1001);
        assert_eq!(run(&body), Err(MultipartError::TooManyParts));
    }

    #[test]
    fn charset_bagian_dan_utf8_rusak() {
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
    fn line_break_campuran_dan_preamble() {
        let body = b"preamble\n--XyZ  \nContent-Disposition: form-data;\n\tname=a\n\nv1\r--XyZ\rContent-Disposition: form-data; name=b\r\rv2\n--XyZ--  \r\nepilog";
        let f = run(body).unwrap();
        assert_eq!(f.fields, vec![field("a", "v1"), field("b", "v2")]);
    }

    #[test]
    fn boundary_di_dalam_isi_tanpa_line_break() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"f\"; filename=\"x\"\r\n\r\nab--XyZcd\r\n--XyZx\r\n--XyZ--\r\n";
        let f = run(body).unwrap();
        assert_eq!(f.files[0].bytes.as_ref(), b"ab--XyZcd\r\n--XyZx");
    }

    #[test]
    fn tanpa_name_dan_filename_kosong() {
        let body = b"--XyZ\r\nContent-Disposition: form-data\r\n\r\nv\r\n--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"\"\r\n\r\n\r\n--XyZ--";
        let f = run(body).unwrap();
        assert_eq!(f.fields, vec![(None, "v".to_owned())]);
        assert_eq!(f.files[0].filename, "");
        assert_eq!(f.files[0].bytes.as_ref(), b"");
    }

    #[test]
    fn options_header_seperti_werkzeug() {
        assert_eq!(
            parse_options_header("text/html; charset=UTF-8"),
            ("text/html".into(), vec![("charset".into(), "UTF-8".into())])
        );
        assert_eq!(parse_options_header(""), (String::new(), vec![]));
        assert_eq!(
            parse_options_header("form-data"),
            ("form-data".into(), vec![])
        );
        // Kutip, escape, %22, key huruf kecil, bagian tidak sah dilewati.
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
        // RFC 2231 charset dan lanjutan.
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
        // Charset tidak dikenal: prefiks charset dibuang, nilai tetap ter-percent-encode.
        let (_, o) = parse_options_header("a; f*=cp1252''x%20y");
        assert_eq!(o, vec![("f".into(), "x%20y".into())]);
        // Kutip tidak ditutup: berhenti.
        let (_, o) = parse_options_header("a; x=1; y=\"abc; z=2");
        assert_eq!(o, vec![("x".into(), "1".into())]);
    }

    #[test]
    fn isi_tidak_disalin() {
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
