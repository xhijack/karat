//! `utils/pdf.py:pdf_contains_js` (486-541) without pypdf (U5 b, DEV-36): a minimal PDF token scanner. A `/JS` key
//! in any object outside strings and streams counts as JavaScript; name tokens are first `#xx`-decoded like
//! `pypdf.generic.NameObject.unnumber` (`/J#53`, `/#4AS` = `/JS`, review G2 C-3).
//!
//! Object streams (`/Type /ObjStm`, PDF 1.5+; K-G3-1, review G3 B-4): pypdf resolves the objects inside them
//! through `_reader.py:_get_object_from_stream` → `StreamObject.get_data` → `filters.py:decode_stream_data`, so
//! their contents are decoded by `/Filter` and then scanned with the same scanner. Filters decoded like pypdf
//! 6.21.4 (oracle container): no filter, `FlateDecode`/`Fl` (including `/DecodeParms` with predictor TIFF 2 and PNG
//! 10-15), `ASCIIHexDecode`/`AHx`, `ASCII85Decode`/`A85`, `RunLengthDecode`/`RL`, `LZWDecode`/`LZW`, `/Crypt`
//! without `/Name`/`/Type` (identity), `DCTDecode`/`DCT` and `JPXDecode` (identity in pypdf), in chains of up to 16
//! filters. The output and work limits follow `pypdf/_configuration.py:Configuration` (see the constants) and are
//! reported as `pypdf.errors.LimitReachedError` (against decompression bombs, pypdf behaviour). Other filters
//! (`CCITTFaxDecode`, `JBIG2Decode`, `BrotliDecode`, unknown names), data that fails to decode, and an object
//! stream dictionary that cannot be read count as containing JavaScript (fail-closed, DEV-36): every `/ObjStm` name
//! token outside strings and streams must match one object stream that was decoded and scanned.
//!
//! Other differences from pypdf (DEV-36): the scanner does not follow the xref, so objects (and object streams)
//! that are not reachable from `/Root` or a page are scanned too; the `/Parent` exception does not apply; encrypted
//! PDFs are not recognised; xref streams (`/Type /XRef`) are not decoded. Because pypdf reads objects at xref
//! offsets, structures that can hide objects from a linear scan (an unclosed string, `stream` outside an object, an
//! object header `n g obj` inside stream data/comments/strings, an indirect `/Type` of a stream, object/stream
//! keywords in the contents of an object stream) are answered fail-closed (review G4 B-1; details in [`scan`]). The
//! scan is linear in the size of the file (review G4 B-2). A scanner per object from the xref remains an M7 plan
//! (`docs/m4/interfaces.md` section 14).

use karat_core::{ExcType, FrappeError, FrappeResult};

/// `Configuration.zlib_maximum_output_length` (`pypdf/_configuration.py`, pypdf 6.21.4 in the oracle container;
/// also `filters.py:ZLIB_MAX_OUTPUT_LENGTH`): `FlateDecode` output per stream.
const ZLIB_MAXIMUM_OUTPUT_LENGTH: usize = 75_000_000;
/// `Configuration.lzw_maximum_output_length` (`_codecs/_codecs.py:LzwCodec.max_output_length`).
const LZW_MAXIMUM_OUTPUT_LENGTH: usize = 75_000_000;
/// `Configuration.run_length_maximum_output_length` (`filters.py:RunLengthDecode.decode`).
const RUN_LENGTH_MAXIMUM_OUTPUT_LENGTH: usize = 75_000_000;
/// `Configuration.stream_filters_maximum_length` (`filters.py:decode_stream_data`).
const STREAM_FILTERS_MAXIMUM_LENGTH: usize = 16;
/// `Configuration.stream_decoding_work_maximum_length` (`filters.py:decode_stream_data._check_decoding_work`):
/// the sum of the input and output lengths of every filter in one stream.
const STREAM_DECODING_WORK_MAXIMUM_LENGTH: usize = 300_000_000;
/// `Configuration.flate_maximum_columns` (`FlateDecode._get_parameters`).
const FLATE_MAXIMUM_COLUMNS: i64 = 250_000;
/// `Configuration.flate_maximum_row_length` (`FlateDecode.decode`).
const FLATE_MAXIMUM_ROW_LENGTH: i64 = 4_000_000;
/// `filters.py:decompress` `max_tail_cut_off_bytes`: zlib fails → cut a tail of 1..8 bytes and try again.
const ZLIB_MAX_TAIL_CUT_OFF: usize = 8;

/// `pypdf/_utils.py:WHITESPACES_AS_BYTES`.
const PDF_WS: &[u8] = b"\x00\t\n\x0c\r ";

/// Failure to decode an object stream.
#[derive(Debug, PartialEq, Eq)]
enum Fail {
    /// `pypdf.errors.LimitReachedError` (pypdf message).
    Limit(String),
    /// Unsupported filter/dictionary or broken data: fail-closed (counts as containing JavaScript, DEV-36).
    Unsupported,
}

/// True when there is a `/JS` key (exactly that name token after `#xx` decoding, not the prefix of `/JSON`),
/// including inside object streams. `LimitReachedError` when decoding an object stream exceeds pypdf's limits.
/// CPU-heavy for large files: async callers run it in a blocking thread.
pub fn pdf_contains_js(bytes: &[u8]) -> FrappeResult<bool> {
    match scan(bytes, true) {
        Ok(found) => Ok(found),
        Err(Fail::Unsupported) => Ok(true),
        Err(Fail::Limit(m)) => Err(FrappeError::new(ExcType::LimitReachedError, m)),
    }
}

/// Token scanner. `top`: file level (tracks `obj` .. `endobj` objects, decodes object streams); `false` for the
/// contents of a decoded object stream (without nested object streams, so the call depth is at most 2).
///
/// This scanner is linear and does not follow the xref like pypdf (`_reader.py:PdfReader.get_object` reads objects
/// at xref offsets). So that no object is visible to pypdf but hidden from the scanner (false negative, review G4
/// B-1), structures that can hide text from a linear scan are answered fail-closed (`Fail::Unsupported`, DEV-36):
/// - a string literal `(` that is not closed before the end of the data (both levels);
/// - the keyword `stream` outside an object, a second stream in one object, or a stream dictionary that cannot be
///   read completely (there is a token other than whitespace/comments between `>>` and `stream`);
/// - `stream` without `endstream`;
/// - normal stream data (not an object stream), a comment, or a string literal that contains an object header
///   `n g obj`: pypdf can read an object at an xref offset that points into it; in the contents of an object stream
///   (objects without a header, found by offset) a `/JS` token inside a comment/string counts as JavaScript;
/// - a stream dictionary `/Type` that is an indirect reference or not a name (pypdf resolves `obj_stm["/Type"]`, so
///   it may be an object stream);
/// - in the contents of an object stream: the keywords `obj`, `endobj`, `stream`, `endstream`, or the name
///   `/ObjStm` (an object stream may not contain a stream, and nested contents are not decoded).
///
/// The cost is linear in the size of the file (review G4 B-2): an object dictionary is parsed at most once, by the
/// first `stream` after `obj` (before, every `stream` parsed the region from the last `obj` again, quadratic for a
/// dictionary that is not closed).
fn scan(b: &[u8], top: bool) -> Result<bool, Fail> {
    let n = b.len();
    let mut i = 0usize;
    // Inside a file-level object (`obj` .. `endobj`), and the start of its dictionary while no `stream` has used it.
    let mut in_obj = false;
    let mut dict_start: Option<usize> = None;
    let mut objstm_names = 0usize;
    let mut objstm_scanned = 0usize;
    while i < n {
        match b[i] {
            b'%' => {
                let start = i;
                while i < n && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                if hidden_region(&b[start..i], top) {
                    return if top {
                        Err(Fail::Unsupported)
                    } else {
                        Ok(true)
                    };
                }
            }
            b'(' => {
                // No `i += 1` afterwards: the character right after `)` (e.g. the `/` of `(x)/JS`) is scanned too.
                let e = skip_string(b, i).ok_or(Fail::Unsupported)?;
                if hidden_region(&b[i..e], top) {
                    return if top {
                        Err(Fail::Unsupported)
                    } else {
                        Ok(true)
                    };
                }
                i = e;
                continue;
            }
            b'/' => {
                let start = i + 1;
                let mut j = start;
                while j < n && !is_delim(b[j]) {
                    j += 1;
                }
                let name = unnumber(&b[start..j]);
                if name == b"JS" {
                    return Ok(true);
                }
                if name == b"ObjStm" {
                    if !top {
                        return Err(Fail::Unsupported);
                    }
                    objstm_names += 1;
                }
                i = j;
                continue;
            }
            b'o' if is_keyword(b, i, b"obj") => {
                if !top {
                    return Err(Fail::Unsupported);
                }
                in_obj = true;
                dict_start = Some(i + 3);
                i += 3;
                continue;
            }
            b'e' if is_keyword(b, i, b"endobj") => {
                if !top {
                    return Err(Fail::Unsupported);
                }
                in_obj = false;
                dict_start = None;
                i += 6;
                continue;
            }
            b'e' if !top && is_keyword(b, i, b"endstream") => return Err(Fail::Unsupported),
            b's' if b[i..].starts_with(b"stream") && (i == 0 || is_delim(b[i - 1])) => {
                if !top || !in_obj {
                    return Err(Fail::Unsupported);
                }
                let ds = dict_start.take().ok_or(Fail::Unsupported)?;
                let dict = StreamDict::parse_whole(&b[ds..i]).ok_or(Fail::Unsupported)?;
                let data_start = after_eol(b, i + 6);
                let data_end = stream_end(b, data_start, Some(&dict)).ok_or(Fail::Unsupported)?;
                let data = &b[data_start..data_end];
                if dict.is_objstm()? {
                    let decoded = decode_stream(&dict, data)?;
                    objstm_scanned += 1;
                    if scan(&decoded, false)? {
                        return Ok(true);
                    }
                } else if has_object_header(data) {
                    return Err(Fail::Unsupported);
                }
                // Jump over the stream contents to just after `endstream`.
                let e = find(b, data_end, b"endstream").ok_or(Fail::Unsupported)?;
                i = e + 9;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(objstm_names > objstm_scanned)
}

/// A comment or string literal that the scanner jumps over but that pypdf can read as an object, because pypdf
/// reads objects at an offset (xref at file level, `/First` + the offset in the object stream header) no matter
/// whether that offset falls inside a comment/string (review G4 B-1, overlap class c4). File level: an object needs
/// the header `n g obj`, so a region that contains an object header is fail-closed (a string with the text `/JS`
/// but no object header is still not a key, like pypdf). Contents of an object stream: objects have no header, so a
/// `/JS` name token inside a comment/string counts as JavaScript.
fn hidden_region(region: &[u8], top: bool) -> bool {
    if top {
        return has_object_header(region);
    }
    let mut from = 0usize;
    while let Some(p) = region[from..].iter().position(|&c| c == b'/') {
        let start = from + p + 1;
        let mut j = start;
        while j < region.len() && !is_delim(region[j]) {
            j += 1;
        }
        if unnumber(&region[start..j]) == b"JS" {
            return true;
        }
        from = j.max(start);
    }
    false
}

/// An object header `n g obj` (`_reader.py:PdfReader.read_object_header`: number, whitespace, number, then `obj`)
/// anywhere in `data`. A loose superset: no delimiter is required before the number or after `obj`, because pypdf
/// reads from the exact xref offset. Linear: every occurrence of `obj` only checks the whitespace/digit run right
/// before it.
fn has_object_header(data: &[u8]) -> bool {
    let mut from = 0usize;
    while let Some(p) = find(data, from, b"obj") {
        from = p + 3;
        let mut k = p;
        while k > 0 && PDF_WS.contains(&data[k - 1]) {
            k -= 1;
        }
        let gen_end = k;
        while k > 0 && data[k - 1].is_ascii_digit() {
            k -= 1;
        }
        if k == gen_end {
            continue;
        }
        let ws_end = k;
        while k > 0 && PDF_WS.contains(&data[k - 1]) {
            k -= 1;
        }
        if k == ws_end {
            continue;
        }
        if k > 0 && data[k - 1].is_ascii_digit() {
            return true;
        }
    }
    false
}

/// Keyword `kw` at `i` with delimiters on both sides.
fn is_keyword(b: &[u8], i: usize, kw: &[u8]) -> bool {
    b[i..].starts_with(kw)
        && (i == 0 || is_delim(b[i - 1]))
        && b.get(i + kw.len()).is_none_or(|c| is_delim(*c))
}

/// Start index of the stream data: after `stream`, then `\r\n`, `\n`, or `\r`.
fn after_eol(b: &[u8], i: usize) -> usize {
    if b[i.min(b.len())..].starts_with(b"\r\n") {
        i + 2
    } else if matches!(b.get(i), Some(b'\n' | b'\r')) {
        i + 1
    } else {
        i.min(b.len())
    }
}

/// End of the stream data: a direct `/Length` when `endstream` follows it (after spaces), otherwise the position of
/// `endstream` minus one EOL (`\r\n`, `\n`, `\r`). None when there is no `endstream`.
fn stream_end(b: &[u8], data_start: usize, dict: Option<&StreamDict<'_>>) -> Option<usize> {
    if let Some(len) = dict.and_then(StreamDict::length) {
        let end = data_start.checked_add(len)?;
        if end <= b.len() {
            let mut k = end;
            while k < b.len() && PDF_WS.contains(&b[k]) {
                k += 1;
            }
            if b[k..].starts_with(b"endstream") {
                return Some(end);
            }
        }
    }
    let e = find(b, data_start, b"endstream")?;
    let mut end = e;
    if end > data_start && b[end - 1] == b'\n' {
        end -= 1;
    }
    if end > data_start && b[end - 1] == b'\r' {
        end -= 1;
    }
    Some(end)
}

/// The top-level stream dictionary keys that are used (`/Type`, `/Filter`, `/DecodeParms`, `/Length`; raw values).
#[derive(Debug, Default)]
struct StreamDict<'a> {
    ty: Option<&'a [u8]>,
    filter: Option<&'a [u8]>,
    parms: Option<&'a [u8]>,
    length: Option<&'a [u8]>,
    /// A used key appears more than once: fail-closed.
    duplicate: bool,
}

impl<'a> StreamDict<'a> {
    /// A `<< ... >>` dictionary that fills the whole `region` (the text between `obj` and `stream`; after `>>` only
    /// whitespace and comments). None when it is not a completely readable dictionary (review G4 B-1: a token between
    /// `>>` and `stream` can hide text from the linear scanner).
    fn parse_whole(region: &'a [u8]) -> Option<Self> {
        let (d, end) = Self::parse(region)?;
        (skip_ws(region, end) == region.len()).then_some(d)
    }

    /// A `<< ... >>` dictionary at the start of `region` with the index after `>>`. None when it is not a readable
    /// dictionary.
    fn parse(region: &'a [u8]) -> Option<(Self, usize)> {
        let mut i = skip_ws(region, 0);
        if !region[i..].starts_with(b"<<") {
            return None;
        }
        i += 2;
        let mut d = StreamDict::default();
        loop {
            i = skip_ws(region, i);
            if i >= region.len() {
                return None;
            }
            if region[i..].starts_with(b">>") {
                return Some((d, i + 2));
            }
            if region[i] != b'/' {
                return None;
            }
            let ks = i + 1;
            let mut key_end = ks;
            while key_end < region.len() && !is_delim(region[key_end]) {
                key_end += 1;
            }
            let key = unnumber(&region[ks..key_end]);
            let vs = skip_ws(region, key_end);
            let ve = skip_value(region, vs)?;
            let slot = match key.as_slice() {
                b"Type" => Some(&mut d.ty),
                b"Filter" => Some(&mut d.filter),
                b"DecodeParms" => Some(&mut d.parms),
                b"Length" => Some(&mut d.length),
                _ => None,
            };
            if let Some(slot) = slot {
                if slot.is_some() {
                    d.duplicate = true;
                }
                *slot = Some(&region[vs..ve]);
            }
            i = ve;
        }
    }

    /// `/Type /ObjStm` (name after `unnumber`). A `/Type` that is not a single name token (an indirect reference
    /// `n g R`, an array, etc.) is fail-closed: pypdf resolves `obj_stm["/Type"]`
    /// (`_reader.py:_get_object_from_stream`), so the stream may be an object stream (review G4 B-1, case c5).
    fn is_objstm(&self) -> Result<bool, Fail> {
        match self.ty {
            None => Ok(false),
            Some(v) => name_of(v).map(|n| n == b"ObjStm").ok_or(Fail::Unsupported),
        }
    }

    /// `/Length` as a direct integer (not an indirect reference).
    fn length(&self) -> Option<usize> {
        let v = self.length?;
        let v = trim_ws(v);
        if !v.is_empty() && v.iter().all(u8::is_ascii_digit) {
            std::str::from_utf8(v).ok()?.parse().ok()
        } else {
            None
        }
    }
}

/// `/DecodeParms` parameters of one filter.
#[derive(Debug, Default, Clone)]
struct Parms {
    /// Dictionary entries (key after `unnumber`, raw value); empty for `null`/not a dictionary.
    entries: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Parms {
    fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.entries
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_slice())
    }

    /// `parameters.get(key, NumberObject(default)).get_object()`, which must be an integer ≥ 1
    /// (`FlateDecode._get_parameters`); otherwise `PdfReadError` (fail-closed).
    fn positive(&self, key: &[u8], default: i64) -> Result<i64, Fail> {
        match self.get(key) {
            None => Ok(default),
            Some(v) => match int_of(v) {
                Some(x) if x >= 1 => Ok(x),
                _ => Err(Fail::Unsupported),
            },
        }
    }

    /// A raw `<< ... >>` dictionary; None when it is not a dictionary.
    fn from_dict(v: &[u8]) -> Option<Parms> {
        let v = trim_ws(v);
        if !v.starts_with(b"<<") {
            return None;
        }
        let mut i = 2;
        let mut out = Parms::default();
        loop {
            i = skip_ws(v, i);
            if i >= v.len() {
                return None;
            }
            if v[i..].starts_with(b">>") {
                return Some(out);
            }
            if v[i] != b'/' {
                return None;
            }
            let ks = i + 1;
            let mut key_end = ks;
            while key_end < v.len() && !is_delim(v[key_end]) {
                key_end += 1;
            }
            let vs = skip_ws(v, key_end);
            let ve = skip_value(v, vs)?;
            out.entries
                .push((unnumber(&v[ks..key_end]), v[vs..ve].to_vec()));
            i = ve;
        }
    }
}

/// PDF integer (`NumberObject`; a real such as `12.0` is not an integer).
fn int_of(v: &[u8]) -> Option<i64> {
    let v = trim_ws(v);
    let digits = v
        .strip_prefix(b"+")
        .or_else(|| v.strip_prefix(b"-"))
        .unwrap_or(v);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(v).ok()?.parse().ok()
}

/// Name (`/X`, after `unnumber`) when the value is a single name token.
fn name_of(v: &[u8]) -> Option<Vec<u8>> {
    let v = trim_ws(v);
    let rest = v.strip_prefix(b"/")?;
    if rest.iter().any(|c| is_delim(*c)) {
        return None;
    }
    Some(unnumber(rest))
}

/// List of filters and their parameters like `decode_stream_data`: `/Filter` is a name or an array of names;
/// `/DecodeParms` is a dictionary, `null`, or an array (dictionary/`null`); when absent, one empty parameter per
/// filter. Python's `zip(filters, decode_parms)` cuts to the shorter one. An indirect reference: fail-closed.
fn filters_of(d: &StreamDict<'_>) -> Result<Vec<(Vec<u8>, Parms)>, Fail> {
    if d.duplicate {
        return Err(Fail::Unsupported);
    }
    let names: Vec<Vec<u8>> = match d.filter.map(trim_ws) {
        None => Vec::new(),
        Some(v) if v.starts_with(b"[") => array_items(v)?
            .into_iter()
            .map(|it| name_of(it).ok_or(Fail::Unsupported))
            .collect::<Result<_, _>>()?,
        Some(v) => vec![name_of(v).ok_or(Fail::Unsupported)?],
    };
    if names.len() > STREAM_FILTERS_MAXIMUM_LENGTH {
        return Err(Fail::Limit(format!(
            "Maximum filter count {STREAM_FILTERS_MAXIMUM_LENGTH} exceeded: {}",
            names.len()
        )));
    }
    let parms: Vec<Parms> = match d.parms.map(trim_ws) {
        None => vec![Parms::default(); names.len()],
        Some(v) if v.starts_with(b"[") => array_items(v)?
            .into_iter()
            .map(parm_of)
            .collect::<Result<_, _>>()?,
        Some(v) => vec![parm_of(v)?],
    };
    Ok(names.into_iter().zip(parms).collect())
}

/// One `/DecodeParms` element: a dictionary, `null` (empty dictionary), or another value that pypdf ignores
/// (warning `Ignoring invalid DecodeParms`); an indirect reference is fail-closed.
fn parm_of(v: &[u8]) -> Result<Parms, Fail> {
    let v = trim_ws(v);
    if v.starts_with(b"<<") {
        return Parms::from_dict(v).ok_or(Fail::Unsupported);
    }
    if v.ends_with(b"R") {
        return Err(Fail::Unsupported);
    }
    Ok(Parms::default())
}

/// Elements of an array `[ ... ]` (raw values).
fn array_items(v: &[u8]) -> Result<Vec<&[u8]>, Fail> {
    let mut out = Vec::new();
    let mut i = 1;
    loop {
        i = skip_ws(v, i);
        if i >= v.len() {
            return Err(Fail::Unsupported);
        }
        if v[i] == b']' {
            return Ok(out);
        }
        let e = skip_value(v, i).ok_or(Fail::Unsupported)?;
        if e == i {
            return Err(Fail::Unsupported);
        }
        out.push(&v[i..e]);
        i = e;
    }
}

/// `decode_stream_data(stream)` for an object stream.
fn decode_stream(d: &StreamDict<'_>, raw: &[u8]) -> Result<Vec<u8>, Fail> {
    let filters = filters_of(d)?;
    let mut data = raw.to_vec();
    if data.is_empty() {
        return Ok(data);
    }
    let mut work = 0usize;
    let mut check_work = |amount: usize| -> Result<(), Fail> {
        work = work.saturating_add(amount);
        if work > STREAM_DECODING_WORK_MAXIMUM_LENGTH {
            return Err(Fail::Limit(format!(
                "Stream decoding exceeded the maximum accumulated decoding work of \
                 {STREAM_DECODING_WORK_MAXIMUM_LENGTH} bytes."
            )));
        }
        Ok(())
    };
    for (name, parms) in filters {
        check_work(data.len())?;
        data = match name.as_slice() {
            b"ASCIIHexDecode" | b"AHx" => ascii_hex_decode(&data)?,
            b"ASCII85Decode" | b"A85" => ascii85_decode(&data)?,
            b"LZWDecode" | b"LZW" => lzw_decode(&data)?,
            b"FlateDecode" | b"Fl" => flate_decode(&data, &parms)?,
            b"RunLengthDecode" | b"RL" => run_length_decode(&data)?,
            // `DCTDecode.decode`/`JPXDecode.decode` return the data as is.
            b"DCTDecode" | b"DCT" | b"JPXDecode" => data,
            b"Crypt" => {
                if parms.get(b"Name").is_some() || parms.get(b"Type").is_some() {
                    return Err(Fail::Unsupported);
                }
                data
            }
            _ => return Err(Fail::Unsupported),
        };
        check_work(data.len())?;
    }
    Ok(data)
}

/// `ASCIIHexDecode.decode`: stop at the first `>`, drop whitespace (`bytes.split()`), an odd length gets a `0`,
/// then `binascii.unhexlify` (other characters `PdfStreamError`: fail-closed).
fn ascii_hex_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    let hex = match data.iter().position(|&c| c == b'>') {
        Some(e) => &data[..e],
        None => data,
    };
    let mut digits: Vec<u8> = hex
        .iter()
        .copied()
        .filter(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c'))
        .collect();
    if digits.len() % 2 == 1 {
        digits.push(b'0');
    }
    digits
        .chunks(2)
        .map(|p| {
            let hi = char::from(p[0]).to_digit(16).ok_or(Fail::Unsupported)?;
            let lo = char::from(p[1]).to_digit(16).ok_or(Fail::Unsupported)?;
            u8::try_from(hi * 16 + lo).map_err(|_| Fail::Unsupported)
        })
        .collect()
}

/// `ASCII85Decode.decode`: strip pypdf whitespace, tidy the final `>`, then `base64.a85decode(adobe=True)`; when
/// the end marker `~>` is missing, retry with `adobe=False`. Other `ValueError`s: fail-closed.
fn ascii85_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    let mut d = strip_set(data, PDF_WS).to_vec();
    if d.len() > 2 && d.ends_with(b">") {
        let head = rstrip_set(&d[..d.len() - 1], PDF_WS).to_vec();
        d = head;
        d.push(b'>');
    }
    match a85decode(&d, true) {
        Ok(v) => Ok(v),
        Err(A85::MissingEnd) => a85decode(&d, false).map_err(|_| Fail::Unsupported),
        Err(A85::Invalid) => Err(Fail::Unsupported),
    }
}

enum A85 {
    MissingEnd,
    Invalid,
}

/// `base64.a85decode(b, adobe=..., ignorechars=WHITESPACES_AS_BYTES)` (Python 3.14).
fn a85decode(b: &[u8], adobe: bool) -> Result<Vec<u8>, A85> {
    let body: &[u8] = if adobe {
        if !b.ends_with(b"~>") {
            return Err(A85::MissingEnd);
        }
        // Python slices `b[2:-2]` / `b[:-2]` (`<~>` becomes empty).
        let end = b.len() - 2;
        if b.starts_with(b"<~") {
            &b[2.min(end)..end]
        } else {
            &b[..end]
        }
    } else {
        b
    };
    let mut out = Vec::with_capacity(body.len() / 5 * 4 + 4);
    let mut curr: Vec<u8> = Vec::with_capacity(5);
    for &x in body.iter().chain(b"uuuu".iter()) {
        if (b'!'..=b'u').contains(&x) {
            curr.push(x);
            if curr.len() == 5 {
                let mut acc: u64 = 0;
                for &c in &curr {
                    acc = 85 * acc + u64::from(c - 33);
                }
                let v = u32::try_from(acc).map_err(|_| A85::Invalid)?;
                out.extend_from_slice(&v.to_be_bytes());
                curr.clear();
            }
        } else if x == b'z' {
            if !curr.is_empty() {
                return Err(A85::Invalid);
            }
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if PDF_WS.contains(&x) {
            continue;
        } else {
            return Err(A85::Invalid);
        }
    }
    let padding = 4 - curr.len();
    if padding > 0 {
        out.truncate(out.len().saturating_sub(padding));
    }
    Ok(out)
}

/// `RunLengthDecode.decode` with pypdf's output limit.
fn run_length_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    let mut out = Vec::new();
    let mut index = 0usize;
    let mut total = 0usize;
    // Data ends without EOD: pypdf gives a warning and stops.
    while let Some(&length) = data.get(index) {
        index += 1;
        if length == 128 {
            break;
        }
        let run = if length < 128 {
            let l = usize::from(length) + 1;
            let end = (index + l).min(data.len());
            out.extend_from_slice(&data[index..end]);
            index += l;
            l
        } else {
            let Some(&byte) = data.get(index) else {
                break;
            };
            let l = 257 - usize::from(length);
            out.extend(std::iter::repeat_n(byte, l));
            index += 1;
            l
        };
        total += run;
        if total > RUN_LENGTH_MAXIMUM_OUTPUT_LENGTH {
            return Err(Fail::Limit("Limit reached while decompressing.".into()));
        }
    }
    Ok(out)
}

/// `_codecs/_codecs.py:LzwCodec.decode` (a port of PDFsharp; pypdf ignores `/DecodeParms`).
fn lzw_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    const CLEAR: usize = 256;
    const EOD: usize = 257;
    const MAX_CODE: usize = 4095;
    const AND_TABLE: [u64; 4] = [511, 1023, 2047, 4095];
    struct Bits<'a> {
        data: &'a [u8],
        ptr: usize,
        next_data: u64,
        next_bits: u32,
    }
    impl Bits<'_> {
        /// `_next_code_decode`: out of data = EOD.
        fn next(&mut self, bits: u32) -> usize {
            while self.next_bits < bits {
                let Some(&byte) = self.data.get(self.ptr) else {
                    return EOD;
                };
                self.next_data = (self.next_data << 8) | u64::from(byte);
                self.ptr += 1;
                self.next_bits += 8;
            }
            let idx = usize::try_from(bits - 9).unwrap_or(0).min(3);
            let code = (self.next_data >> (self.next_bits - bits)) & AND_TABLE[idx];
            self.next_bits -= bits;
            self.next_data &= 0xFFFFF;
            usize::try_from(code).unwrap_or(EOD)
        }
    }
    let init = || -> Vec<Vec<u8>> {
        let mut t: Vec<Vec<u8>> = (0..=255u8).map(|i| vec![i]).collect();
        t.resize(MAX_CODE + 1, Vec::new());
        t
    };
    let mut table = init();
    let mut table_index = EOD + 1;
    let mut bits_to_get = 9u32;
    let mut bits = Bits {
        data,
        ptr: 0,
        next_data: 0,
        next_bits: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut old_code = CLEAR;
    // `_add_entry_decode`.
    let add =
        |table: &mut Vec<Vec<u8>>, index: &mut usize, bits: &mut u32, mut s: Vec<u8>, c: u8| {
            if *index > MAX_CODE {
                return;
            }
            s.push(c);
            table[*index] = s;
            *index += 1;
            match *index {
                511 => *bits = 10,
                1023 => *bits = 11,
                2047 => *bits = 12,
                _ => {}
            }
        };
    loop {
        let mut code = bits.next(bits_to_get);
        if code == EOD {
            break;
        }
        if code == CLEAR {
            table = init();
            table_index = EOD + 1;
            bits_to_get = 9;
            code = bits.next(bits_to_get);
            if code == EOD {
                break;
            }
            out.extend_from_slice(&table[code]);
        } else if code < table_index {
            let first = *table[code].first().ok_or(Fail::Unsupported)?;
            out.extend_from_slice(&table[code]);
            if old_code != CLEAR {
                let base = table[old_code].clone();
                add(&mut table, &mut table_index, &mut bits_to_get, base, first);
            }
        } else {
            // Code outside the table: `base + base[:1]`.
            let base = table[old_code].clone();
            let Some(&first) = base.first() else {
                // `PdfStreamError("LZW code ... out of range with empty base ...")`.
                return Err(Fail::Unsupported);
            };
            out.extend_from_slice(&base);
            out.push(first);
            add(&mut table, &mut table_index, &mut bits_to_get, base, first);
        }
        old_code = code;
        // `output_length += len(decoded)`: equals the output length so far.
        if out.len() > LZW_MAXIMUM_OUTPUT_LENGTH {
            return Err(Fail::Limit(format!(
                "Limit reached while decompressing: {} > {LZW_MAXIMUM_OUTPUT_LENGTH}",
                out.len()
            )));
        }
    }
    Ok(out)
}

/// `FlateDecode.decode`: `decompress(data)`, then the `/DecodeParms` predictor.
fn flate_decode(data: &[u8], parms: &Parms) -> Result<Vec<u8>, Fail> {
    let mut out = decompress(data)?;
    let predictor = match parms.get(b"Predictor") {
        None => 1,
        Some(v) => int_of(v).ok_or(Fail::Unsupported)?,
    };
    if predictor == 1 {
        return Ok(out);
    }
    // `_get_parameters`: pypdf's order and messages.
    let columns = parms.positive(b"Columns", 1)?;
    if columns > FLATE_MAXIMUM_COLUMNS {
        return Err(Fail::Limit(format!(
            "Number of columns {columns} exceeds defined limit of {FLATE_MAXIMUM_COLUMNS}."
        )));
    }
    let colors = parms.positive(b"Colors", 1)?;
    if colors > 16 {
        return Err(Fail::Limit(format!(
            "Color value {colors} exceeds limit of 16. Please open an issue if this limits valid use cases."
        )));
    }
    let bpc = parms.positive(b"BitsPerComponent", 8)?;
    if bpc > 16 {
        return Err(Fail::Unsupported);
    }
    // `math.ceil(columns * colors * bits_per_component / 8) + 1`.
    let row_length = (columns * colors * bpc + 7) / 8 + 1;
    if row_length > FLATE_MAXIMUM_ROW_LENGTH {
        return Err(Fail::Limit(format!(
            "Row length of {row_length} exceeds defined limit of {FLATE_MAXIMUM_ROW_LENGTH}."
        )));
    }
    let row_length = usize::try_from(row_length).map_err(|_| Fail::Unsupported)?;
    let columns = usize::try_from(columns).map_err(|_| Fail::Unsupported)?;
    if predictor == 2 {
        // TIFF.
        let rl = row_length - 1;
        let bpp = rl / columns;
        for i in 0..out.len() {
            if i % rl >= bpp {
                out[i] = out[i].wrapping_add(out[i - bpp]);
            }
        }
        Ok(out)
    } else if (10..=15).contains(&predictor) {
        png_prediction(out, columns, row_length)
    } else {
        Err(Fail::Unsupported)
    }
}

/// `FlateDecode._decode_png_prediction`.
fn png_prediction(mut data: Vec<u8>, columns: usize, row_length: usize) -> Result<Vec<u8>, Fail> {
    let rem = data.len() % row_length;
    if rem != 0 {
        data.resize(data.len() + (row_length - rem), 0);
    }
    let bpp = (row_length - 1) / columns;
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row_length];
    for row in data.chunks(row_length) {
        let mut r = row.to_vec();
        match r[0] {
            0 => {}
            1 => {
                for i in bpp + 1..row_length {
                    r[i] = r[i].wrapping_add(r[i - bpp]);
                }
            }
            2 => {
                for i in 1..row_length {
                    r[i] = r[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 1..(bpp + 1).min(row_length) {
                    r[i] = r[i].wrapping_add(prev[i] / 2);
                }
                for i in bpp + 1..row_length {
                    let floor = (u16::from(r[i - bpp]) + u16::from(prev[i])) / 2;
                    r[i] = r[i].wrapping_add(u8::try_from(floor).unwrap_or(0));
                }
            }
            4 => {
                for i in 1..(bpp + 1).min(row_length) {
                    r[i] = r[i].wrapping_add(prev[i]);
                }
                for i in bpp + 1..row_length {
                    let left = i32::from(r[i - bpp]);
                    let up = i32::from(prev[i]);
                    let up_left = i32::from(prev[i - bpp]);
                    let p = left + up - up_left;
                    let (dl, du, dul) = ((p - left).abs(), (p - up).abs(), (p - up_left).abs());
                    let paeth = if dl <= du && dl <= dul {
                        left
                    } else if du <= dul {
                        up
                    } else {
                        up_left
                    };
                    r[i] = r[i].wrapping_add(u8::try_from(paeth).unwrap_or(0));
                }
            }
            // `PdfReadError("Unsupported PNG filter ...")`.
            _ => return Err(Fail::Unsupported),
        }
        out.extend_from_slice(&r[1..]);
        prev = r;
    }
    Ok(out)
}

/// `filters.py:decompress`: `_decompress_with_limit` (`zlib.decompressobj().decompress(data, max_length=...)`,
/// leftover input = `LimitReachedError`); when zlib fails, retry with a tail of 1..8 bytes cut off (broken
/// checksum/trailing garbage). pypdf's subsequent byte-by-byte recovery is not replicated: fail-closed (DEV-36).
fn decompress(data: &[u8]) -> Result<Vec<u8>, Fail> {
    match decompress_with_limit(data) {
        Err(Zlib::Error) => {}
        other => return other.map_err(Zlib::into_fail),
    }
    for cut in 1..=ZLIB_MAX_TAIL_CUT_OFF.min(data.len().saturating_sub(1)) {
        match decompress_with_limit(&data[..data.len() - cut]) {
            Err(Zlib::Error) => {}
            other => return other.map_err(Zlib::into_fail),
        }
    }
    Err(Fail::Unsupported)
}

enum Zlib {
    Error,
    Limit(usize),
}

impl Zlib {
    fn into_fail(self) -> Fail {
        match self {
            Zlib::Error => Fail::Unsupported,
            Zlib::Limit(rest) => Fail::Limit(format!(
                "Limit reached while decompressing. {rest} bytes remaining."
            )),
        }
    }
}

/// Inflate zlib (zlib header, `MAX_WBITS`) with an output limit; a truncated stream gives partial output
/// without an error and garbage after the end of the stream is ignored, like `decompressobj().decompress`.
fn decompress_with_limit(data: &[u8]) -> Result<Vec<u8>, Zlib> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut z = Decompress::new(true);
    let mut out: Vec<u8> = Vec::new();
    // Fixed chunk buffer: the output never exceeds the limit even when the capacity of the `Vec` grows larger.
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let consumed = usize::try_from(z.total_in())
            .unwrap_or(data.len())
            .min(data.len());
        if out.len() >= ZLIB_MAXIMUM_OUTPUT_LENGTH {
            if consumed < data.len() {
                return Err(Zlib::Limit(data.len() - consumed));
            }
            return Ok(out);
        }
        let room = (ZLIB_MAXIMUM_OUTPUT_LENGTH - out.len()).min(buf.len());
        let before_out = z.total_out();
        let status = z
            .decompress(&data[consumed..], &mut buf[..room], FlushDecompress::None)
            .map_err(|_| Zlib::Error)?;
        let produced = usize::try_from(z.total_out() - before_out)
            .unwrap_or(0)
            .min(room);
        out.extend_from_slice(&buf[..produced]);
        let progressed = produced > 0 || usize::try_from(z.total_in()).unwrap_or(0) > consumed;
        match status {
            Status::StreamEnd => return Ok(out),
            Status::Ok | Status::BufError if progressed => {}
            Status::Ok | Status::BufError => return Ok(out),
        }
    }
}

/// `NameObject.unnumber`: every `#` followed by two hexadecimal digits becomes that byte; other `#` are left alone.
/// The decoded result is not decoded again (`#2353` = `#53`, not `S`).
fn unnumber(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut i = 0;
    while i < name.len() {
        let hex = |k: usize| name.get(k).and_then(|c| char::from(*c).to_digit(16));
        match (name[i], hex(i + 1), hex(i + 2)) {
            (b'#', Some(hi), Some(lo)) => {
                out.push(u8::try_from(hi * 16 + lo).unwrap_or(0));
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | b'\x0c'
            | b'\0'
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

/// Skip PDF whitespace and `%...` comments.
fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() {
        if PDF_WS.contains(&b[i]) {
            i += 1;
        } else if b[i] == b'%' {
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    i
}

fn trim_ws(v: &[u8]) -> &[u8] {
    strip_set(v, PDF_WS)
}

fn strip_set<'a>(v: &'a [u8], set: &[u8]) -> &'a [u8] {
    let s = v.iter().position(|c| !set.contains(c)).unwrap_or(v.len());
    rstrip_set(&v[s..], set)
}

fn rstrip_set<'a>(v: &'a [u8], set: &[u8]) -> &'a [u8] {
    let e = v
        .iter()
        .rposition(|c| !set.contains(c))
        .map_or(0, |p| p + 1);
    &v[..e]
}

/// End of one PDF value that starts at `i` (after whitespace): name, string, hex string, dictionary/array
/// (nested, iterative with a depth counter), or token (number, keyword, including an `n g R`
/// reference). None when it does not end within `b`.
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    let n = b.len();
    if i >= n {
        return None;
    }
    match b[i] {
        b'/' => {
            let mut j = i + 1;
            while j < n && !is_delim(b[j]) {
                j += 1;
            }
            Some(j)
        }
        b'(' => skip_string(b, i),
        b'<' if b.get(i + 1) != Some(&b'<') => {
            b[i..].iter().position(|&c| c == b'>').map(|p| i + p + 1)
        }
        b'<' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < n {
                match b[j] {
                    b'(' => {
                        j = skip_string(b, j)?;
                        continue;
                    }
                    b'%' => {
                        j = skip_ws(b, j);
                        continue;
                    }
                    b'<' if b.get(j + 1) == Some(&b'<') => {
                        depth += 1;
                        j += 2;
                        continue;
                    }
                    b'<' => {
                        j = j + b[j..].iter().position(|&c| c == b'>')? + 1;
                        continue;
                    }
                    b'>' if b.get(j + 1) == Some(&b'>') => {
                        depth = depth.checked_sub(1)?;
                        j += 2;
                        if depth == 0 {
                            return Some(j);
                        }
                        continue;
                    }
                    b'[' => depth += 1,
                    b']' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let token_end = |k: usize| {
                let mut e = k;
                while e < n && !is_delim(b[e]) {
                    e += 1;
                }
                e
            };
            let e = token_end(i);
            if e == i {
                return None;
            }
            // `n g R`: number, number, `R`.
            let is_int = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
            if is_int(&b[i..e]) {
                let g = skip_ws(b, e);
                let ge = token_end(g);
                if ge > g && is_int(&b[g..ge]) {
                    let r = skip_ws(b, ge);
                    if b.get(r) == Some(&b'R') && token_end(r) == r + 1 {
                        return Some(r + 1);
                    }
                }
            }
            Some(e)
        }
    }
}

/// Index after a string literal `( ... )` (nested parentheses, `\` escapes); None when it is not closed before the
/// end of `b` (review G4 B-1: formerly `b.len()`, so that the rest of the file silently counted as string
/// contents).
fn skip_string(b: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn js(b: &[u8]) -> bool {
        pdf_contains_js(b).unwrap()
    }

    #[test]
    fn js_keys_outside_strings_and_streams() {
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript /JS (app.alert(1)) >> >> endobj"
        ));
        assert!(!js(
            b"%PDF-1.4\n1 0 obj << /Title (x /JS y) /JSON 1 >> endobj"
        ));
        assert!(!js(
            b"%PDF-1.4\n1 0 obj << /Length 5 >> stream\n/JS 1\nendstream endobj"
        ));
        assert!(!js(b"%PDF-1.4 % /JS komentar\n"));
        // A name right after a string literal (before, the character after `)` was missed).
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /S /JavaScript /T (x)/JS (y) >> endobj"
        ));
    }

    /// Review G2 C-3: a name with `#xx` escapes (PDF 1.2+) is decoded like pypdf before it is compared.
    #[test]
    fn escaped_names_are_decoded() {
        for name in ["/J#53", "/#4AS", "/#4a#53", "/#4A#53"] {
            let pdf = format!(
                "%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript {name} (app.alert(1)) >> >> endobj"
            );
            assert!(js(pdf.as_bytes()), "{name}");
        }
        for name in ["/J#5", "/J#5G", "/JS#20", "/J#2353", "/#JS"] {
            let pdf = format!(
                "%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript {name} (x) >> >> endobj"
            );
            assert!(!js(pdf.as_bytes()), "{name}");
        }
        assert_eq!(unnumber(b"a#20b#2"), b"a b#2");
        assert_eq!(unnumber(b"#2353"), b"#53");
    }

    /// Test files of the G2 reviewer (`mkpdf.py`): OpenAction to a `/S /JavaScript` dictionary with a plain and an
    /// escaped `/JS` key; the oracle's pypdf 6.21.4 detects all three.
    #[test]
    fn pdf_reviewer_g2() {
        let pdf = |js_key: &str| {
            format!(
                "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R /OpenAction 4 0 R >>\nendobj\n2 0 obj\n<< /Type \
                 /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 \
                 10] >>\nendobj\n4 0 obj\n<< /S /JavaScript {js_key} (app.alert\\(1\\)) >>\nendobj\ntrailer\n<< \
                 /Root 1 0 R >>\n%%EOF\n"
            )
        };
        assert!(js(pdf("/JS").as_bytes()));
        assert!(js(pdf("/J#53").as_bytes()));
        assert!(js(pdf("/#4AS").as_bytes()));
        assert!(!js(pdf("/JSX").as_bytes()));
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// K-G3-1, review G3 B-4: `/JS` only in an object stream, for every filter that pypdf reads (no filter,
    /// AHx, A85, Flate/Fl, RL, LZW, the chain AHx+Flate, PNG predictor, escaped filter/type names), a clean object
    /// stream, and pypdf's bombs/limits (`LimitReachedError` with the pypdf message). Golden: an exact copy of
    /// `utils/pdf.py:pdf_contains_js` with pypdf 6.21.4 in the oracle container (`tests/data/pdf_objstm_gen.py`).
    /// Unknown filter: pypdf `NotImplementedError` (500), Karat fail-closed (counts as containing JS, DEV-36).
    #[test]
    fn object_stream_like_pypdf_oracle() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/data/pdf_objstm.oracle.json")).unwrap();
        let mut n = 0;
        for (name, case) in golden.as_object().unwrap() {
            let Some(hex) = case.get("hex").and_then(|h| h.as_str()) else {
                continue;
            };
            n += 1;
            let got = pdf_contains_js(&unhex(hex));
            match (case.get("pypdf"), case.get("exc").and_then(|e| e.as_str())) {
                (Some(want), _) => {
                    assert_eq!(got.unwrap(), want.as_bool().unwrap(), "{name}");
                }
                (None, Some("pypdf.errors.LimitReachedError")) => {
                    let err = got.err().unwrap_or_else(|| panic!("{name}: no error"));
                    assert_eq!(err.exc, ExcType::LimitReachedError, "{name}");
                    assert_eq!(err.message, case["msg"].as_str().unwrap(), "{name}");
                }
                (None, Some("builtins.NotImplementedError")) => assert!(got.unwrap(), "{name}"),
                other => panic!("{name}: unknown golden case {other:?}"),
            }
        }
        assert!(n >= 17, "{n}");
    }

    /// Fail-closed (DEV-36): an `/ObjStm` name token without an object stream that was decoded, an unreadable stream
    /// dictionary, an indirect `/Filter` reference, and broken Flate data count as containing JavaScript.
    #[test]
    fn unreadable_object_stream_fails_closed() {
        let objstm = |dict: &str, data: &[u8]| {
            let mut v = format!("%PDF-1.7\n5 0 obj\n{dict}\nstream\n").into_bytes();
            v.extend_from_slice(data);
            v.extend_from_slice(b"\nendstream\nendobj\n");
            v
        };
        let clean = b"4 0 << /S /URI /URI (x) >>";
        assert!(!js(&objstm("<< /Type /ObjStm /N 1 /First 4 >>", clean)));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter 7 0 R >>",
            clean
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter /FlateDecode >>",
            b"bukan zlib"
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /Type /ObjStm /N 1 /First 4 >>",
            clean
        )));
        assert!(js(
            b"%PDF-1.7\n5 0 obj\n<< /Type /ObjStm /N 1 /First 4 >>\nendobj\n"
        ));
        // `/Crypt` without `/Name`/`/Type` = identity; with `/Name` fail-closed.
        assert!(!js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter /Crypt >>",
            clean
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter /Crypt /DecodeParms << /Name /StdCF >> >>",
            clean
        )));
        // `zip(filters, decode_parms)`: a single DecodeParms for two filters -> only the first filter.
        let hex: Vec<u8> = clean
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            .into_bytes();
        assert!(!js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter [/AHx /FooDecode] /DecodeParms null >>",
            &[hex.as_slice(), b">"].concat()
        )));
    }

    /// Review G4 B-1: structures that can hide objects from the linear scanner (while pypdf reads them through the
    /// xref) are answered fail-closed (count as containing JavaScript, DEV-36). The complete PDF cases c0-c7 are in the
    /// pypdf golden (`g4b1_*`); here the minimal form per branch, plus controls that stay clean.
    #[test]
    fn concealing_structures_fail_closed() {
        // String literal not closed before the end of the file (c2).
        assert!(js(
            b"%PDF-1.4\njunk ( tak seimbang\n6 0 obj << /S /JavaScript >> endobj\n"
        ));
        assert!(js(b"%PDF-1.4\n1 0 obj << /T ((x) >> endobj\n"));
        // `stream` outside an object (c3), a second stream in one object, a stream without `endstream`.
        assert!(js(
            b"%PDF-1.4\n1 0 obj << >> endobj\nstream\n6 0 obj << /S /URI >> endobj\nendstream\n"
        ));
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /Length 1 >> stream\nx\nendstream stream\ny\nendstream endobj"
        ));
        assert!(js(b"%PDF-1.4\n1 0 obj << /Length 1 >> stream\nx"));
        // Stream dictionary not completely readable: a token between `>>` and `stream`, an unclosed dictionary, not a
        // dictionary.
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /Length 1 >> sampah stream\nx\nendstream endobj"
        ));
        assert!(js(b"%PDF-1.4\n1 0 obj << /K [ stream\nx\nendstream endobj"));
        assert!(js(b"%PDF-1.4\n1 0 obj 12 stream\nx\nendstream endobj"));
        // Object header inside normal stream data (c4: the xref offset of object 6 points into the data of object 5).
        assert!(js(
            b"%PDF-1.4\n5 0 obj << /Length 22 >> stream\n6 0 obj << >> endobj\n\nendstream endobj"
        ));
        // Stream dictionary `/Type` that is an indirect reference or not a name (c5).
        let objstm = |dict: &str, data: &[u8]| {
            let mut v = format!("%PDF-1.7\n5 0 obj\n{dict}\nstream\n").into_bytes();
            v.extend_from_slice(data);
            v.extend_from_slice(b"\nendstream\nendobj\n");
            v
        };
        let clean = b"4 0 << /S /URI /URI (x) >>";
        assert!(js(&objstm("<< /Type 9 0 R /N 1 /First 4 >>", clean)));
        assert!(js(&objstm("<< /Type [/ObjStm] /N 1 /First 4 >>", clean)));
        // Object stream contents: unbalanced `(` (c6), `stream` (c7), `endstream`, `obj`, `endobj`, nested `/ObjStm`.
        for junk in [
            "4 0 ( << /S /JavaScript >>",
            "4 0 stream << /S /URI >>",
            "4 0 endstream << /S /URI >>",
            "4 0 4 0 obj << /S /URI >>",
            "4 0 << /S /URI >> endobj",
            "4 0 << /Type /ObjStm >>",
        ] {
            let dict = format!("<< /Type /ObjStm /N 1 /First 4 /Length {} >>", junk.len());
            assert!(js(&objstm(&dict, junk.as_bytes())), "{junk}");
        }
        // An object inside a comment or string literal reached through an offset: a header `n g obj` at file level,
        // a `/JS` token in the contents of an object stream.
        assert!(js(
            b"%PDF-1.4\n% 6 0 obj << /S /JavaScript /JS (x) >> endobj\n1 0 obj << >> endobj\n"
        ));
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /T (6 0 obj << /S /JavaScript /JS 7 0 R >> endobj) >> endobj\n"
        ));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 >>",
            b"4 0 << /T (<< /S /JavaScript /JS (x) >>) >>"
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 >>",
            b"4 0 << /T 1 >> % << /J#53 (x) >>\n"
        )));
        // Clean controls: a comment between `>>` and `stream`, `stream\r\n`, a `/Type` name other than ObjStm, stream
        // data with numbers and operators but no object header, an `n g R` reference in a dictionary.
        assert!(!js(
            b"%PDF-1.4\n1 0 obj << /Length 3 >> % komentar\nstream\r\nabc\r\nendstream\r\nendobj\n"
        ));
        assert!(!js(&objstm(
            "<< /Type /XRef /N 1 /First 4 >>",
            b"\x01\x00\x0f"
        )));
        assert!(!js(
            b"%PDF-1.4\n4 0 obj << /Length 5 0 R >> stream\nBT 1 0 0 1 72 720 Tm (1 0 R) Tj ET\nendstream\nendobj\n"
        ));
        assert!(!js(&objstm("<< /Type /ObjStm /N 1 /First 4 >>", clean)));
    }

    #[test]
    fn object_header_in_data() {
        for (data, want) in [
            (&b"6 0 obj"[..], true),
            (b"x6 0 obj", true),
            (b"6 0obj<<", true),
            (b"1  2\r\n obj", true),
            (b"BT 1 0 0 1 72 720 Tm (12 0 obj) Tj", true),
            (b"60 obj", false),
            (b"0 obj", false),
            (b"obj", false),
            (b"6 x obj", false),
            (b"1 0 R 2 0 R", false),
            (b"", false),
        ] {
            assert_eq!(
                has_object_header(data),
                want,
                "{:?}",
                String::from_utf8_lossy(data)
            );
        }
    }

    /// Review G4 B-2: the scan cost is linear. The reviewer's file (`1 0 obj << /K [ ` + `stream\nendstream\n` ×
    /// 128000, ±2.1 MB) formerly took 88.5 s in release because the dictionary was parsed again for every `stream`; now
    /// an object dictionary is parsed at most once. Also the variants with many objects whose long dictionary region is
    /// unclosed and has no `stream`, and with many valid streams (similar size); each must finish well within the limit
    /// of a debug test.
    #[test]
    fn linear_scan_cost() {
        let n = 128_000;
        let mut cases: Vec<Vec<u8>> = Vec::new();
        let mut a = b"%PDF-1.4\n1 0 obj\n<< /K [ ".to_vec();
        a.extend(b"stream\nendstream\n".repeat(n));
        a.extend_from_slice(b"]>>\nendobj\n%%EOF\n");
        cases.push(a);
        let mut b = b"%PDF-1.4\n1 0 obj\n<< /K << ".to_vec();
        b.extend(b"stream\nendstream\n".repeat(n));
        cases.push(b);
        let mut c = b"%PDF-1.4\n".to_vec();
        for k in 0..n {
            c.extend_from_slice(format!("{k} 0 obj << /K [ 1 2 ").as_bytes());
        }
        cases.push(c);
        let mut d = b"%PDF-1.4\n".to_vec();
        for k in 0..n / 2 {
            d.extend_from_slice(
                format!("{k} 0 obj << /Length 1 /K [1 2] >> stream\nx\nendstream endobj\n")
                    .as_bytes(),
            );
        }
        cases.push(d);
        for (idx, pdf) in cases.iter().enumerate() {
            let t = std::time::Instant::now();
            let _ = pdf_contains_js(pdf);
            let secs = t.elapsed().as_secs_f64();
            assert!(secs < 10.0, "case {idx} ({} bytes): {secs:.2} s", pdf.len());
        }
        assert!(js(&cases[0]));
        assert!(!js(&cases[3]));
    }

    #[test]
    fn filter_decoders() {
        assert_eq!(ascii_hex_decode(b"4a 53\n4>zz").unwrap(), b"JS@");
        assert_eq!(ascii_hex_decode(b"4g>"), Err(Fail::Unsupported));
        assert_eq!(
            ascii85_decode(b"<~87cURD]i,\"Ebo7~>").unwrap(),
            b"Hello World"
        );
        assert_eq!(ascii85_decode(b"z~>").unwrap(), [0, 0, 0, 0]);
        assert_eq!(ascii85_decode(b"87cURD]i,\"Ebo7").unwrap(), b"Hello World");
        assert_eq!(ascii85_decode(b"s8W-\"~>"), Err(Fail::Unsupported));
        assert_eq!(
            run_length_decode(&[2, b'a', b'b', b'c', 254, b'x', 128]).unwrap(),
            b"abcxxx"
        );
        // LZW example from ISO 32000-1 7.4.4.2: 45 45 45 45 45 65 45 45 45 66.
        assert_eq!(
            lzw_decode(&[0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01]).unwrap(),
            b"-----A---B"
        );
        let mut p = Parms::default();
        p.entries.push((b"Predictor".to_vec(), b"12".to_vec()));
        p.entries.push((b"Columns".to_vec(), b"300000".to_vec()));
        let z = {
            use std::io::Write;
            let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(&[2, 1, 2]).unwrap();
            e.finish().unwrap()
        };
        assert_eq!(
            flate_decode(&z, &p),
            Err(Fail::Limit(
                "Number of columns 300000 exceeds defined limit of 250000.".into()
            ))
        );
        // Broken adler32 checksum: pypdf cuts the tail and decodes again.
        let mut bad = z.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        assert_eq!(decompress(&bad).unwrap(), [2, 1, 2]);
    }
}
