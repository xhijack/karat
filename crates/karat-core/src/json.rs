//! Encoder JSON (D-11). Tiga keluarga encoder upstream yang keluarannya terlihat dari luar:
//!
//! | Fungsi | Upstream | Dipakai untuk |
//! | --- | --- | --- |
//! | [`orjson_dumps`] | `frappe/utils/data.py:orjson_dumps` (orjson, `OPT_PASSTHROUGH_DATETIME \| OPT_NON_STR_KEYS`) | respons API (`utils/response.py:as_json`), boot (`www/desk.html`), `_server_messages` |
//! | [`as_json_compact`] | `frappe/__init__.py:as_json(obj, indent=None, separators=(",", ":"))` | `tabSessions.sessiondata`, `Version.data` |
//! | [`as_json`] | `frappe/__init__.py:as_json(obj)` (indent 1) | tempat lain yang memakai default |
//! | [`py_json_dumps`] | `json.dumps(obj)` default | `user_settings`, `last_known_versions` |
//!
//! Aturan yang diuji terhadap keluaran Python oracle (`tests/data/json_fixtures.json`):
//!
//! - orjson: kompak, urutan sisip, UTF-8 mentah, float format ryu dengan `+` pada pangkat positif
//!   (`1e+16`, `0.00001`, `1e-6`), NaN dan Infinity menjadi `null`.
//! - `json.dumps`/`frappe.as_json`: `ensure_ascii` (`\uXXXX` huruf kecil, pasangan surrogate di atas BMP), float
//!   `repr()` Python (`1e-05`, `1e+16`), `sort_keys` hanya untuk `frappe.as_json`.
//!
//! Decoder: [`orjson_loads`] dan [`parse_json`] (`frappe/utils/data.py:parse_json`), dengan pesan
//! `orjson.JSONDecodeError` gaya yyjson untuk kesalahan yang umum (DEV-16).
//!
//! Input berupa `serde_json::Value`, yang dengan fitur `preserve_order` (aktif workspace-wide) menyimpan urutan
//! sisip seperti dict Python. `Value` tidak bisa memuat NaN; NaN dari [`crate::Value::Float`] sudah menjadi
//! `null` di `Value::to_json`, seperti orjson.

use crate::error::{ExcType, FrappeError};
use serde_json::{Number, Value as Json};

#[derive(Clone, Copy)]
enum FloatStyle {
    /// orjson: ryu, pangkat positif dengan `+`, desimal biasa untuk -5 <= e10 <= 15.
    Orjson,
    /// `float.__repr__` Python.
    PyRepr,
}

#[derive(Clone, Copy)]
struct Style {
    item_sep: &'static str,
    key_sep: &'static str,
    indent: Option<usize>,
    sort_keys: bool,
    ensure_ascii: bool,
    float: FloatStyle,
}

const ORJSON: Style = Style {
    item_sep: ",",
    key_sep: ":",
    indent: None,
    sort_keys: false,
    ensure_ascii: false,
    float: FloatStyle::Orjson,
};

const AS_JSON_COMPACT: Style = Style {
    item_sep: ",",
    key_sep: ":",
    indent: None,
    sort_keys: true,
    ensure_ascii: true,
    float: FloatStyle::PyRepr,
};

const AS_JSON: Style = Style {
    item_sep: ",",
    key_sep: ": ",
    indent: Some(1),
    sort_keys: true,
    ensure_ascii: true,
    float: FloatStyle::PyRepr,
};

const PY_JSON_DUMPS: Style = Style {
    item_sep: ", ",
    key_sep: ": ",
    indent: None,
    sort_keys: false,
    ensure_ascii: true,
    float: FloatStyle::PyRepr,
};

/// Kontainer bersarang terdalam yang masih diterima `orjson.dumps` (orjson 3.11.9, `RECURSION_LIMIT`): diukur di
/// oracle 11 Des 2026, `{"a": [[...253 list...]]}` (254 kontainer) lolos, satu tingkat lagi `JSONEncodeError:
/// Recursion limit reached`.
pub const ORJSON_DUMPS_MAX_DEPTH: usize = 254;

/// `frappe.utils.orjson_dumps(obj, default=json_handler)`: encoder respons API dan boot. `orjson.JSONEncodeError`
/// (nilai lebih dalam dari [`ORJSON_DUMPS_MAX_DEPTH`]) jatuh ke `json.dumps(obj, default=default)` seperti
/// `utils/data.py:orjson_dumps` (temuan review L1d-32): `", "`/`": "`, `ensure_ascii`, `repr` float Python.
pub fn orjson_dumps(v: &Json) -> String {
    if exceeds_depth(v, ORJSON_DUMPS_MAX_DEPTH) {
        return encode(v, PY_JSON_DUMPS);
    }
    encode(v, ORJSON)
}

/// Nilai memuat kontainer (list/dict) bersarang lebih dari `max` tingkat (dipindai iteratif). Hanya kontainer yang
/// masuk tumpukan, karena skalar tidak menambah kedalaman (B11, K-G1-1: tanpa `Box<dyn Iterator>` per kontainer dan
/// tanpa satu entri tumpukan per sel).
fn exceeds_depth(v: &Json, max: usize) -> bool {
    fn is_container(v: &Json) -> bool {
        matches!(v, Json::Array(_) | Json::Object(_))
    }
    let mut stack: Vec<(&Json, usize)> = Vec::new();
    if is_container(v) {
        stack.push((v, 0));
    }
    while let Some((v, depth)) = stack.pop() {
        if depth + 1 > max {
            return true;
        }
        match v {
            Json::Array(a) => {
                stack.extend(a.iter().filter(|c| is_container(c)).map(|c| (c, depth + 1)))
            }
            Json::Object(m) => stack.extend(
                m.values()
                    .filter(|c| is_container(c))
                    .map(|c| (c, depth + 1)),
            ),
            _ => {}
        }
    }
    false
}

/// `frappe.as_json(obj, indent=None, separators=(",", ":"))`: key terurut, kompak, `ensure_ascii`.
pub fn as_json_compact(v: &Json) -> String {
    encode(v, AS_JSON_COMPACT)
}

/// `frappe.as_json(obj)` dengan default upstream: `indent=1`, `separators=(",", ": ")`, key terurut,
/// `ensure_ascii`.
pub fn as_json(v: &Json) -> String {
    encode(v, AS_JSON)
}

/// `json.dumps(obj)` Python dengan argumen default: `", "`/`": "`, urutan sisip, `ensure_ascii`.
pub fn py_json_dumps(v: &Json) -> String {
    encode(v, PY_JSON_DUMPS)
}

/// `orjson.loads(s)` (orjson 3.x, parser yyjson). Error = isi pesan `orjson.JSONDecodeError`:
/// `<pesan>: line L column C (char P)`. Pesan dan posisi diturunkan dari kategori error serde_json dan dicocokkan
/// dengan keluaran oracle untuk dokumen kosong, karakter tak terduga, akhir data, isi setelah dokumen, koma akhir,
/// dan escape tidak valid; kasus lain (angka tak hingga, nol di depan, surrogate tunggal) berbeda (DEV-16).
pub fn orjson_loads(s: &str) -> Result<Json, String> {
    if s.is_empty() {
        return Err(orjson_message(
            "Input is a zero-length, empty document",
            s,
            0,
        ));
    }
    match loads_depth_limited(s) {
        Ok(v) => Ok(v),
        Err(DeepError::Syntax(e)) => Err(orjson_error(s, &e)),
        // yyjson menunjuk karakter setelah kurung pembuka yang melewati batas (dicek di oracle: `[`×1025 ->
        // `(char 1025)`).
        Err(DeepError::TooDeep { at }) => Err(orjson_message(
            "array and object recursion depth exceeded",
            s,
            at + 1,
        )),
        Err(DeepError::Thread(e)) => Err(e),
    }
}

/// Kedalaman array/objek maksimum yang diterima `orjson.loads` (yyjson di orjson 3.x): dicek di oracle, 1024
/// tingkat lolos dan tingkat ke-1025 ditolak, untuk array maupun objek.
pub const ORJSON_MAX_DEPTH: usize = 1024;

/// Kedalaman yang di-parse langsung di thread pemanggil: batas rekursi bawaan serde_json, yang sudah dipakai sejak
/// M1 di stack worker tokio.
const INLINE_MAX_DEPTH: usize = 127;

/// Stack thread parser untuk teks yang lebih dalam dari [`INLINE_MAX_DEPTH`]. serde_json merekursi beberapa frame
/// per tingkat; build debug butuh 2-4 MiB untuk 1024 tingkat (diukur `kedalaman_maksimum_muat_di_stack`), lebih
/// dari stack worker tokio (2 MiB).
const DEEP_STACK_BYTES: usize = 32 * 1024 * 1024;

/// Kegagalan [`loads_depth_limited`].
#[derive(Debug)]
pub enum DeepError {
    /// Teks bukan JSON (kesalahan pertama menurut serde_json).
    Syntax(serde_json::Error),
    /// Kurung pembuka di offset byte `at` membuka tingkat ke-1025, dan tidak ada kesalahan sintaks sebelumnya.
    TooDeep { at: usize },
    /// Thread parser untuk teks dalam gagal dibuat atau panik (error internal).
    Thread(String),
}

/// Parse JSON dengan batas kedalaman orjson ([`ORJSON_MAX_DEPTH`]), bukan batas rekursi 128 bawaan serde_json
/// (RF2-6: body `{"x":[[...]]}` sedalam 128 diterima oracle). Kedalaman diperiksa dulu dengan pemindaian linear.
/// Teks yang paling dalam 127 tingkat di-parse seperti sebelumnya; teks yang lebih dalam di-parse serde_json tanpa
/// batas rekursi (fitur `unbounded_depth`) di thread ber-stack besar, setelah kedalamannya terbukti paling banyak
/// 1024. Bila ada tingkat yang terlalu dalam, awalan sebelum kurung itu di-parse untuk mencari kesalahan sintaks
/// yang lebih awal (yyjson membaca berurutan dan melaporkan yang pertama).
pub fn loads_depth_limited(s: &str) -> Result<Json, DeepError> {
    let normalized = normalize_neg_zero(s);
    let s: &str = &normalized;
    let scan = scan_depth(s, ORJSON_MAX_DEPTH);
    let region = match scan.too_deep_at {
        Some(at) => &s[..at],
        None => s,
    };
    let parsed = if scan.max_depth <= INLINE_MAX_DEPTH {
        serde_json::from_str::<Json>(region)
    } else {
        parse_on_deep_stack(region)?
    };
    match (scan.too_deep_at, parsed) {
        (None, r) => r.map_err(DeepError::Syntax),
        (Some(_), Err(e)) if e.classify() != serde_json::error::Category::Eof => {
            Err(DeepError::Syntax(e))
        }
        (Some(at), _) => Err(DeepError::TooDeep { at }),
    }
}

/// `serde_json::from_str` tanpa batas rekursi di thread dengan stack [`DEEP_STACK_BYTES`]. Hanya untuk teks yang
/// kedalamannya sudah dibatasi [`scan_depth`].
fn parse_on_deep_stack(s: &str) -> Result<serde_json::Result<Json>, DeepError> {
    std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .name("karat-json-deep".into())
            .stack_size(DEEP_STACK_BYTES)
            .spawn_scoped(scope, || {
                use serde::Deserialize;
                let mut de = serde_json::Deserializer::from_str(s);
                de.disable_recursion_limit();
                let v = Json::deserialize(&mut de)?;
                de.end()?;
                Ok(v)
            })
            .map_err(|e| DeepError::Thread(format!("thread parser JSON gagal dibuat: {e}")))?;
        handle
            .join()
            .map_err(|_| DeepError::Thread("thread parser JSON panik".into()))
    })
}

/// Satu literal angka JSON di posisi nilai (lihat [`number_literals`]): offset byte awal dan teksnya.
struct NumberLiteral<'a> {
    start: usize,
    text: &'a str,
}

impl NumberLiteral<'_> {
    /// Literal bilangan bulat (tanpa pecahan/eksponen): `int` di `json.loads`/`orjson.loads`.
    fn is_integer(&self) -> bool {
        !self.text.contains(['.', 'e', 'E'])
    }
}

/// Literal angka di posisi nilai (awal teks, setelah `[`, `,`, atau `:` di luar string), dipindai linear tanpa
/// memvalidasi JSON. Literal: `-` opsional lalu karakter `0-9 . e E + -` berurutan.
fn number_literals(s: &str) -> Vec<NumberLiteral<'_>> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    let mut value_pos = true;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                in_string = true;
                value_pos = false;
            }
            b'[' | b',' | b':' => value_pos = true,
            b' ' | b'\t' | b'\n' | b'\r' => {}
            b'-' | b'0'..=b'9' if value_pos => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                out.push(NumberLiteral {
                    start,
                    text: &s[start..i],
                });
                value_pos = false;
                continue;
            }
            _ => value_pos = false,
        }
        i += 1;
    }
    out
}

/// Literal integer JSON `-0` menjadi int `0` di `json.loads` maupun `orjson.loads` (`int("-0") == 0`), sedangkan
/// serde_json membacanya sebagai float `-0.0`. Tanda `-` diganti spasi (panjang dan posisi error lain tetap), hanya
/// untuk literal persis `-0` di posisi nilai; `-0.0`/`-0e0` tetap float (temuan review L1d-23).
pub fn normalize_neg_zero(s: &str) -> std::borrow::Cow<'_, str> {
    let targets: Vec<usize> = number_literals(s)
        .into_iter()
        .filter(|n| n.text == "-0")
        .map(|n| n.start)
        .collect();
    if targets.is_empty() {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = s.as_bytes().to_vec();
    for at in targets {
        out[at] = b' ';
    }
    // Hanya byte ASCII `-` yang diganti spasi ASCII, jadi UTF-8 tetap sah.
    std::borrow::Cow::Owned(String::from_utf8(out).unwrap_or_else(|_| s.to_owned()))
}

/// Literal integer pertama yang di luar rentang i64..u64 (int Python tak terbatas di `json.loads`; serde_json
/// membacanya sebagai float). Dipakai jalur `json.loads` stdlib untuk menjawab D-4 (temuan review L1d-02).
pub fn big_int_literal(s: &str) -> Option<&str> {
    number_literals(s)
        .into_iter()
        .filter(|n| n.is_integer())
        .find(|n| {
            let digits = n.text.trim_start_matches('-');
            !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && n.text.parse::<i64>().is_err()
                && n.text.parse::<u64>().is_err()
        })
        .map(|n| n.text)
}

/// Hasil [`scan_depth`].
struct DepthScan {
    /// Offset byte kurung `[`/`{` pertama yang membuka tingkat ke-`max + 1`.
    too_deep_at: Option<usize>,
    /// Kedalaman terdalam sebelum `too_deep_at` (atau di seluruh teks).
    max_depth: usize,
}

/// Pemindaian linear kurung di luar string. Untuk awalan yang valid, status string dan kedalaman di sini sama dengan
/// pembacaan serde_json, jadi serde_json tidak pernah merekursi lebih dalam dari `max_depth`.
fn scan_depth(s: &str, max: usize) -> DepthScan {
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, b) in s.bytes().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > max {
                    return DepthScan {
                        too_deep_at: Some(i),
                        max_depth,
                    };
                }
                max_depth = max_depth.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    DepthScan {
        too_deep_at: None,
        max_depth,
    }
}

/// `frappe.parse_json(val)`: string -> `orjson.loads` (gagal: `orjson.JSONDecodeError` 500), selain itu nilai
/// apa adanya (dict menjadi `frappe._dict`, tidak terlihat dari luar).
pub fn parse_json(v: &Json) -> Result<Json, FrappeError> {
    match v {
        Json::String(s) => {
            orjson_loads(s).map_err(|m| FrappeError::new(ExcType::OrjsonJSONDecodeError, m))
        }
        other => Ok(other.clone()),
    }
}

fn is_json_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn orjson_error(s: &str, e: &serde_json::Error) -> String {
    if s.chars().all(is_json_ws) {
        return orjson_message("input data is empty", s, 0);
    }
    if e.classify() == serde_json::error::Category::Eof {
        return orjson_message("unexpected end of data", s, s.len());
    }
    let full = e.to_string();
    let msg = full.split(" at line ").next().unwrap_or(&full);
    let at = byte_offset(s, e.line(), e.column());
    match msg {
        "trailing characters" => orjson_message("unexpected content after document", s, at),
        "trailing comma" => {
            // serde_json menunjuk kurung penutup; yyjson menunjuk koma.
            let comma = s[..at].rfind(',').unwrap_or(at);
            orjson_message("trailing comma is not allowed", s, comma)
        }
        "invalid escape" => orjson_message("invalid escaped character in string", s, at),
        _ => orjson_message("unexpected character", s, at),
    }
}

/// Offset byte untuk posisi serde_json (baris dan kolom 1-based; kolom menunjuk karakter yang gagal).
fn byte_offset(s: &str, line: usize, column: usize) -> usize {
    let mut start = 0;
    for _ in 1..line {
        match s[start..].find('\n') {
            Some(i) => start += i + 1,
            None => break,
        }
    }
    let line_end = s[start..].find('\n').map_or(s.len(), |i| start + i);
    match s[start..line_end]
        .char_indices()
        .nth(column.saturating_sub(1))
    {
        Some((i, _)) => start + i,
        None => line_end,
    }
}

/// `<pesan>: line L column C (char P)` untuk offset byte `at` (posisi karakter, seperti `json.JSONDecodeError`).
fn orjson_message(msg: &str, s: &str, at: usize) -> String {
    let at = at.min(s.len());
    let before = s.get(..at).unwrap_or(s);
    let line = before.matches('\n').count() + 1;
    let col_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before[col_start..].chars().count() + 1;
    let pos = before.chars().count();
    format!("{msg}: line {line} column {column} (char {pos})")
}

fn encode(v: &Json, style: Style) -> String {
    let mut out = String::new();
    write_value(&mut out, v, style, 0);
    out
}

fn newline_indent(out: &mut String, style: Style, level: usize) {
    if let Some(width) = style.indent {
        out.push('\n');
        for _ in 0..width * level {
            out.push(' ');
        }
    }
}

fn write_value(out: &mut String, v: &Json, style: Style, level: usize) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(n) => write_number(out, n, style.float),
        Json::String(s) => write_str(out, s, style.ensure_ascii),
        Json::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(style.item_sep);
                }
                newline_indent(out, style, level + 1);
                write_value(out, item, style, level + 1);
            }
            newline_indent(out, style, level);
            out.push(']');
        }
        Json::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            if style.sort_keys {
                let mut entries: Vec<(&String, &Json)> = map.iter().collect();
                // Urutan byte UTF-8 sama dengan urutan code point (perbandingan str Python).
                entries.sort_by(|a, b| a.0.cmp(b.0));
                write_entries(out, entries.into_iter(), style, level);
            } else {
                // B11 (K-G1-1): urutan sisip langsung dari map, tanpa Vec entri per objek.
                write_entries(out, map.iter(), style, level);
            }
            newline_indent(out, style, level);
            out.push('}');
        }
    }
}

/// Isi objek `key<sep>nilai` dipisah `item_sep`, tanpa kurung kurawal.
fn write_entries<'a>(
    out: &mut String,
    entries: impl Iterator<Item = (&'a String, &'a Json)>,
    style: Style,
    level: usize,
) {
    for (i, (k, item)) in entries.enumerate() {
        if i > 0 {
            out.push_str(style.item_sep);
        }
        newline_indent(out, style, level + 1);
        write_str(out, k, style.ensure_ascii);
        out.push_str(style.key_sep);
        write_value(out, item, style, level + 1);
    }
}

fn write_number(out: &mut String, n: &Number, float: FloatStyle) {
    use std::fmt::Write as _;
    // `fmt::Write` untuk `String` tidak pernah gagal; ditulis langsung tanpa `String` sementara (B11).
    if let Some(i) = n.as_i64() {
        let _ = write!(out, "{i}");
    } else if let Some(u) = n.as_u64() {
        let _ = write!(out, "{u}");
    } else if let Some(f) = n.as_f64() {
        match float {
            FloatStyle::Orjson => out.push_str(&orjson_float(f)),
            FloatStyle::PyRepr => out.push_str(&py_float_repr(f)),
        }
    }
}

/// Escape string seperti orjson (`ensure_ascii = false`) atau `json.dumps` (`ensure_ascii = true`).
/// Keduanya memakai bentuk pendek `\b \t \n \f \r` dan `\u00XX` huruf kecil untuk kontrol lain.
///
/// B11 (K-G1-1): potongan tanpa escape disalin sekaligus (`push_str`), bukan per karakter. Untuk orjson
/// (`ensure_ascii = false`) pemindaian per byte cukup, karena byte yang perlu escape (`"`, `\`, < 0x20) selalu ASCII
/// dan tidak pernah muncul di dalam urutan UTF-8 multi-byte.
fn write_str(out: &mut String, s: &str, ensure_ascii: bool) {
    out.push('"');
    let mut start = 0;
    if ensure_ascii {
        for (i, c) in s.char_indices() {
            // json.dumps(ensure_ascii=True): semua di luar ' '..'~' di-escape, termasuk DEL (0x7f).
            if c != '"' && c != '\\' && (' '..='~').contains(&c) {
                continue;
            }
            out.push_str(&s[start..i]);
            start = i + c.len_utf8();
            if (c as u32) < 0x80 {
                push_ascii_escape(out, c as u8);
            } else {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    push_u_escape(out, u32::from(*unit));
                }
            }
        }
    } else {
        for (i, &b) in s.as_bytes().iter().enumerate() {
            if b >= 0x20 && b != b'"' && b != b'\\' {
                continue;
            }
            out.push_str(&s[start..i]);
            start = i + 1;
            push_ascii_escape(out, b);
        }
    }
    out.push_str(&s[start..]);
    out.push('"');
}

/// Escape satu karakter ASCII yang wajib di-escape: bentuk pendek `\" \\ \b \t \n \f \r`, selain itu `\u00XX`
/// (kontrol lain dan DEL untuk `ensure_ascii`).
fn push_ascii_escape(out: &mut String, b: u8) {
    match b {
        b'"' => out.push_str("\\\""),
        b'\\' => out.push_str("\\\\"),
        b'\n' => out.push_str("\\n"),
        b'\r' => out.push_str("\\r"),
        b'\t' => out.push_str("\\t"),
        0x08 => out.push_str("\\b"),
        0x0c => out.push_str("\\f"),
        b => push_u_escape(out, u32::from(b)),
    }
}

/// `\uXXXX` huruf kecil untuk satu unit UTF-16 (selalu <= 0xFFFF), tanpa `format!`.
fn push_u_escape(out: &mut String, unit: u32) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push_str("\\u");
    for shift in [12, 8, 4, 0] {
        out.push(char::from(HEX[((unit >> shift) & 0xf) as usize]));
    }
}

/// Digit terpendek yang round-trip dan pangkat desimalnya untuk `|f|`: `v = 0.d1d2… × 10^decpt` (`0.0` -> `("0",
/// 1)`). Satu implementasi untuk `repr(float)` CPython (`Python/dtoa.c:_Py_dg_dtoa` mode 0), orjson (ryu), dan
/// `Number.prototype.toString` JS (V8; ECMA-262 `Number::toString` langkah 5): panjang digit dari `{:e}` Rust (digit
/// terpendek yang round-trip), lalu bila nilai eksak tepat di tengah dua kandidat sepanjang itu yang sama-sama
/// round-trip, kandidat ber-digit akhir genap yang dipilih (G1D-3 review G1). `{:e}` Rust membulatkan tie ke atas:
/// `1893768855040000.25` -> `1.8937688550400003e15`, sedangkan Python, orjson, dan V8 memberi `…0.2`.
pub fn shortest_digits(f: f64) -> (String, i32) {
    let a = f.abs();
    let s = format!("{a:e}");
    let (mantissa, exp) = s.split_once('e').unwrap_or((s.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let decpt = exp.parse::<i32>().unwrap_or(0) + 1;
    if a == 0.0 || !a.is_finite() {
        return (digits, decpt);
    }
    match even_tie_digits(a, &digits, decpt) {
        Some(even) => (even, decpt),
        None => (digits, decpt),
    }
}

/// Kandidat genap bila `a` (positif, hingga) tepat di tengah `I × 10^q` dan `(I + 1) × 10^q` dengan `q = decpt -
/// len(digits)` dan `digits` salah satunya; None bila bukan tie, kandidat genap sudah terpilih, atau kandidat genap tidak
/// round-trip atau panjangnya lain.
fn even_tie_digits(a: f64, digits: &str, decpt: i32) -> Option<String> {
    let n = i32::try_from(digits.len()).ok()?;
    let q = decpt - n;
    // a = m × 2^e (m bulat 53 bit), m = m_odd × 2^t.
    let bits = a.to_bits();
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e) = if raw_exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), raw_exp - 1075)
    };
    let t = m.trailing_zeros() as i32;
    let m_odd = m >> t;
    // 2a / 10^q = m_odd × 2^(t + e - q + 1) × 5^(-q) harus bilangan ganjil (= 2I + 1): pangkat dua tepat nol, dan
    // untuk q > 0 m_odd habis dibagi 5^q.
    if t + e - q + 1 != 0 {
        return None;
    }
    let w: u64 = if q > 0 {
        let p = 5u64.checked_pow(u32::try_from(q).ok()?)?;
        if !m_odd.is_multiple_of(p) {
            return None;
        }
        m_odd / p
    } else {
        m_odd.checked_mul(5u64.checked_pow(u32::try_from(-q).ok()?)?)?
    };
    let lower = (w - 1) / 2;
    let chosen: u64 = digits.parse().ok()?;
    if chosen != lower && chosen != lower + 1 {
        return None;
    }
    let even = if lower.is_multiple_of(2) {
        lower
    } else {
        lower + 1
    };
    if even == chosen {
        return None;
    }
    let text = even.to_string();
    if text.len() != digits.len() {
        return None;
    }
    // Kandidat genap harus kembali ke nilai yang sama (asimetri ulp di batas pangkat dua).
    let back: f64 = format!("0.{text}e{decpt}").parse().ok()?;
    if back != a {
        return None;
    }
    Some(text.trim_end_matches('0').to_owned())
}

fn push_fixed(out: &mut String, digits: &str, decpt: i32) {
    let len = digits.len() as i32;
    if decpt <= 0 {
        out.push_str("0.");
        for _ in 0..-decpt {
            out.push('0');
        }
        out.push_str(digits);
    } else if decpt >= len {
        out.push_str(digits);
        for _ in 0..decpt - len {
            out.push('0');
        }
        out.push_str(".0");
    } else {
        let (int, frac) = digits.split_at(decpt as usize);
        out.push_str(int);
        out.push('.');
        out.push_str(frac);
    }
}

fn push_sci(out: &mut String, digits: &str, decpt: i32, plus: bool, min_exp_digits: usize) {
    let (first, rest) = digits.split_at(1);
    out.push_str(first);
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out.push('e');
    let e = decpt - 1;
    if e < 0 {
        out.push('-');
    } else if plus {
        out.push('+');
    }
    out.push_str(&format!("{:0min_exp_digits$}", e.unsigned_abs()));
}

/// Float seperti orjson 3.11 (ryu): `1e+16`, `0.00001`, `1e-6`, `100.0`; non-finite menjadi `null`.
pub fn orjson_float(f: f64) -> String {
    if !f.is_finite() {
        return "null".to_owned();
    }
    let mut out = String::new();
    if f.is_sign_negative() {
        out.push('-');
    }
    if f == 0.0 {
        out.push_str("0.0");
        return out;
    }
    let (digits, decpt) = shortest_digits(f);
    // ryu pretty::format64: desimal biasa bila -5 < decpt <= 16.
    if -5 < decpt && decpt <= 16 {
        push_fixed(&mut out, &digits, decpt);
    } else {
        push_sci(&mut out, &digits, decpt, true, 1);
    }
    out
}

/// `float.__repr__` Python: notasi ilmiah bila `decpt <= -4` atau `decpt > 16`, pangkat minimal dua digit
/// (`1e-05`, `1e+16`), `.0` untuk bilangan bulat, `nan`/`inf`/`-inf`.
pub fn py_float_repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".to_owned();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    let mut out = String::new();
    if f.is_sign_negative() {
        out.push('-');
    }
    if f == 0.0 {
        out.push_str("0.0");
        return out;
    }
    let (digits, decpt) = shortest_digits(f);
    if decpt <= -4 || decpt > 16 {
        push_sci(&mut out, &digits, decpt, true, 2);
    } else {
        push_fixed(&mut out, &digits, decpt);
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn nest(n: usize) -> Json {
        (0..n).fold(json!(1), |v, _| json!([v]))
    }

    /// Encoder string per karakter sebelum B11, dipakai sebagai rujukan.
    fn write_str_rujukan(s: &str, ensure_ascii: bool) -> String {
        let mut out = String::from('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{08}' => out.push_str("\\b"),
                '\u{0c}' => out.push_str("\\f"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c if ensure_ascii && !(' '..='~').contains(&c) => {
                    let mut buf = [0u16; 2];
                    for unit in c.encode_utf16(&mut buf) {
                        out.push_str(&format!("\\u{unit:04x}"));
                    }
                }
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    /// B11: encoder string berbasis potongan sama dengan rujukan per karakter untuk semua ASCII, DEL, Latin-1, BMP,
    /// dan di atas BMP, di kedua mode `ensure_ascii`.
    #[test]
    fn write_str_sama_dengan_rujukan() {
        let mut inputs: Vec<String> = (0u32..0x100)
            .filter_map(char::from_u32)
            .map(|c| format!("a{c}b{c}"))
            .collect();
        inputs.extend(
            [
                "",
                "polos",
                "\"\\\"",
                "é€😀\u{7f}\u{1f}x",
                "\u{ffff}\u{10000}\u{10ffff}",
                "akhir\n",
                "\tawal",
            ]
            .map(String::from),
        );
        for s in &inputs {
            for ensure_ascii in [false, true] {
                let mut out = String::new();
                write_str(&mut out, s, ensure_ascii);
                assert_eq!(
                    out,
                    write_str_rujukan(s, ensure_ascii),
                    "{s:?} {ensure_ascii}"
                );
            }
        }
    }

    /// B11: kedalaman hanya dihitung dari kontainer; skalar dan kontainer kosong di tingkat terdalam.
    #[test]
    fn exceeds_depth_batas() {
        assert!(!exceeds_depth(&json!(1), 0));
        assert!(exceeds_depth(&json!([]), 0));
        assert!(!exceeds_depth(&json!([]), 1));
        assert!(!exceeds_depth(&json!({"a": [1, "x", null]}), 2));
        assert!(exceeds_depth(&json!({"a": [1, {}]}), 2));
        assert!(!exceeds_depth(&nest(254), ORJSON_DUMPS_MAX_DEPTH));
        assert!(exceeds_depth(&nest(255), ORJSON_DUMPS_MAX_DEPTH));
    }

    /// B11: angka bulat ditulis tanpa `String` sementara, hasil sama dengan `to_string`.
    #[test]
    fn angka_bulat_orjson() {
        assert_eq!(
            orjson_dumps(&json!([0, -1, i64::MIN, i64::MAX, u64::MAX, 1.5])),
            format!("[0,-1,{},{},{},1.5]", i64::MIN, i64::MAX, u64::MAX)
        );
        assert_eq!(
            orjson_dumps(&json!({"b": 1, "a": {"y": [], "x": {}}})),
            r#"{"b":1,"a":{"y":[],"x":{}}}"#
        );
        assert_eq!(
            as_json_compact(&json!({"b": 1, "a": {"y": [], "x": {}}})),
            r#"{"a":{"x":{},"y":[]},"b":1}"#
        );
    }

    /// Temuan review L1d-32: `orjson.dumps` gagal mulai kontainer ke-255, lalu `utils/data.py:orjson_dumps` memakai
    /// `json.dumps` (oracle: `{"data": {"t": "\u00e9", "r": 1e-07, ...}}`).
    #[test]
    fn orjson_dumps_fallback_json_dumps() {
        let ok = json!({"a": nest(253)});
        assert!(!orjson_dumps(&ok).contains(' '));
        assert_eq!(orjson_dumps(&nest(254)), encode(&nest(254), ORJSON));
        let deep = json!({"data": {"t": "é", "r": 1e-7, "x": nest(3), "n": null, "b": true, "d": nest(253)}});
        let out = orjson_dumps(&deep);
        assert!(
            out.starts_with(r#"{"data": {"t": "\u00e9", "r": 1e-07, "x": [[[1]]], "n": null, "b": true, "d": [["#),
            "{out}"
        );
        assert_eq!(out, py_json_dumps(&deep));
        assert_eq!(orjson_dumps(&nest(255)), py_json_dumps(&nest(255)));
    }

    /// L1d-23: literal integer `-0` = int 0 (oracle: `orjson.loads(b'-0')` dan `json.loads('-0')` -> 0), `-0.0` tetap
    /// float; teks dalam string dan posisi error tidak berubah.
    #[test]
    fn neg_zero_menjadi_int_nol() {
        assert_eq!(orjson_loads("-0").unwrap(), serde_json::json!(0));
        let v = orjson_loads(r#"{"a":-0,"b":-0.0,"c":"-0","d":[-0, -0e0, 1e-0],"e": -01}"#);
        assert!(v.is_err());
        let v = orjson_loads(r#"{"a":-0,"b":-0.0,"c":"-0","d":[-0, -0e0, 1e-0]}"#).unwrap();
        assert_eq!(v["a"], serde_json::json!(0));
        assert!(v["a"].is_i64() || v["a"].is_u64());
        assert_eq!(v["b"].as_f64().map(f64::is_sign_negative), Some(true));
        assert_eq!(v["c"], serde_json::json!("-0"));
        assert_eq!(v["d"][0], serde_json::json!(0));
        assert!(v["d"][1].is_f64());
        assert_eq!(normalize_neg_zero("[\"-0\", -0]"), "[\"-0\",  0]");
        // `-01` (nol di depan) tidak ditulis ulang: errornya tetap milik literal aslinya.
        assert_eq!(normalize_neg_zero("[-01]"), "[-01]");
        assert_eq!(normalize_neg_zero("{\"a\" -0}"), "{\"a\" -0}");
    }

    /// L1d-02: literal integer di luar i64..u64 (Python `int` tak terbatas) dideteksi; float dan u64 tidak.
    #[test]
    fn literal_int_besar() {
        assert_eq!(
            big_int_literal(r#"{"a": 100000000000000000000}"#),
            Some("100000000000000000000")
        );
        assert_eq!(
            big_int_literal("[-9223372036854775809]"),
            Some("-9223372036854775809")
        );
        assert_eq!(
            big_int_literal("[18446744073709551615, -9223372036854775808]"),
            None
        );
        assert_eq!(
            big_int_literal(r#"[1e20, 1.0e30, "100000000000000000000"]"#),
            None
        );
    }

    /// G1D-3 (review G1): nilai eksak tepat di tengah dua kandidat terpendek memilih digit genap seperti `repr` CPython
    /// (`_Py_dg_dtoa` mode 0), orjson (ryu), dan V8; nilai lain tetap digit `{:e}` Rust. Literal tie butuh 18 digit
    /// bermakna (nilai eksak double ber-ulp 0,25), jadi `excessive_precision` dimatikan di uji ini saja.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn digit_terpendek_tie_genap() {
        assert_eq!(
            shortest_digits(1893768855040000.25),
            ("18937688550400002".to_owned(), 16)
        );
        assert_eq!(orjson_float(1893768855040000.25), "1893768855040000.2");
        assert_eq!(py_float_repr(-1728000000001000.25), "-1728000000001000.2");
        assert_eq!(py_float_repr(1396716305402148.75), "1396716305402148.8");
        assert_eq!(py_float_repr(1396716305402148.25), "1396716305402148.2");
        // Bukan tie: tidak berubah.
        for (f, want) in [
            (0.1, "0.1"),
            (2.5, "2.5"),
            (0.30000000000000004, "0.30000000000000004"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (9007199254740993.0, "9007199254740992.0"),
            (1893768855040000.5, "1893768855040000.5"),
        ] {
            assert_eq!(py_float_repr(f), want, "{f:e}");
        }
        assert_eq!(shortest_digits(0.0), ("0".to_owned(), 1));
        assert_eq!(even_tie_digits(2.5, "25", 1), None);
    }

    #[test]
    fn float_orjson_dan_repr() {
        for (f, orj, repr) in [
            (1e16, "1e+16", "1e+16"),
            (1e-5, "0.00001", "1e-05"),
            (1e-6, "1e-6", "1e-06"),
            (0.0001, "0.0001", "0.0001"),
            (100.0, "100.0", "100.0"),
            (-0.0, "-0.0", "-0.0"),
            (1e15, "1000000000000000.0", "1000000000000000.0"),
            (
                1.2345678901234568e17,
                "1.2345678901234568e+17",
                "1.2345678901234568e+17",
            ),
            (5e-324, "5e-324", "5e-324"),
            (1000.5, "1000.5", "1000.5"),
        ] {
            assert_eq!(orjson_float(f), orj, "orjson {f:e}");
            assert_eq!(py_float_repr(f), repr, "repr {f:e}");
        }
        assert_eq!(orjson_float(f64::NAN), "null");
        assert_eq!(py_float_repr(f64::NEG_INFINITY), "-inf");
    }

    #[test]
    fn orjson_loads_pesan_seperti_oracle() {
        // Keluaran `orjson.loads` di container oracle (orjson 3.x, 7 Des 2026).
        for (input, expected) in [
            ("abc", "unexpected character: line 1 column 1 (char 0)"),
            (
                "",
                "Input is a zero-length, empty document: line 1 column 1 (char 0)",
            ),
            (" ", "input data is empty: line 1 column 1 (char 0)"),
            ("[1,", "unexpected end of data: line 1 column 4 (char 3)"),
            ("{", "unexpected end of data: line 1 column 2 (char 1)"),
            (
                "[1]x",
                "unexpected content after document: line 1 column 4 (char 3)",
            ),
            ("\"abc", "unexpected end of data: line 1 column 5 (char 4)"),
            ("{'a':1}", "unexpected character: line 1 column 2 (char 1)"),
            ("nul", "unexpected end of data: line 1 column 4 (char 3)"),
            ("[1 2]", "unexpected character: line 1 column 4 (char 3)"),
            (
                "{\"a\" 1}",
                "unexpected character: line 1 column 6 (char 5)",
            ),
            (
                "{\"a\":1,}",
                "trailing comma is not allowed: line 1 column 7 (char 6)",
            ),
            (
                "[1,]",
                "trailing comma is not allowed: line 1 column 3 (char 2)",
            ),
            ("\n\nx", "unexpected character: line 3 column 1 (char 2)"),
            (
                "\"\\x\"",
                "invalid escaped character in string: line 1 column 3 (char 2)",
            ),
            ("NaN", "unexpected character: line 1 column 1 (char 0)"),
            ("tru", "unexpected end of data: line 1 column 4 (char 3)"),
            ("[", "unexpected end of data: line 1 column 2 (char 1)"),
            ("]", "unexpected character: line 1 column 1 (char 0)"),
            (
                "{\"a\":1}}",
                "unexpected content after document: line 1 column 8 (char 7)",
            ),
            (
                "[{\"route\":\"x\"},",
                "unexpected end of data: line 1 column 16 (char 15)",
            ),
        ] {
            assert_eq!(
                orjson_loads(input).unwrap_err(),
                expected,
                "input {input:?}"
            );
        }
        assert_eq!(orjson_loads("[{}]").unwrap(), json!([{}]));
    }

    /// RF2-6: batas kedalaman yyjson 1024 (array dan objek), bukan batas rekursi 128 serde_json. Pesan dan posisi
    /// dari `orjson.loads` oracle.
    #[test]
    fn kedalaman_seperti_orjson() {
        let arrays = |d: usize| format!("{}{}", "[".repeat(d), "]".repeat(d));
        assert!(orjson_loads(&arrays(128)).is_ok());
        assert!(orjson_loads(&arrays(1024)).is_ok());
        assert_eq!(
            orjson_loads(&arrays(1025)).unwrap_err(),
            "array and object recursion depth exceeded: line 1 column 1026 (char 1025)"
        );
        let objects = |d: usize| format!("{}1{}", "{\"a\":".repeat(d), "}".repeat(d));
        assert!(orjson_loads(&objects(1024)).is_ok());
        assert_eq!(
            orjson_loads(&objects(1025)).unwrap_err(),
            "array and object recursion depth exceeded: line 1 column 5122 (char 5121)"
        );
        // Kurung di dalam string tidak dihitung; kesalahan sintaks sebelum tingkat terlalu dalam dilaporkan lebih dulu.
        let quoted = format!("[\"{}\\\"{}\"]", "[".repeat(2000), "{".repeat(2000));
        assert!(orjson_loads(&quoted).is_ok());
        assert_eq!(
            orjson_loads(&format!("[1 {}", arrays(1100))).unwrap_err(),
            "unexpected character: line 1 column 4 (char 3)"
        );
        assert!(matches!(
            loads_depth_limited(&arrays(100_000)),
            Err(DeepError::TooDeep { at: 1024 })
        ));
    }

    /// Teks 1024 tingkat di-parse di thread ber-stack besar, jadi pemanggil di thread kecil (512 KiB, build debug;
    /// worker tokio 2 MiB) tidak kehabisan stack, termasuk saat `Value` hasilnya di-drop. serde_json tanpa batas
    /// rekursi sendiri butuh 2-4 MiB di build debug.
    #[test]
    fn kedalaman_maksimum_muat_di_stack() {
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| {
                let deep = format!(
                    "{}1{}",
                    "[{\"a\":".repeat(ORJSON_MAX_DEPTH / 2),
                    "}]".repeat(ORJSON_MAX_DEPTH / 2)
                );
                let v = loads_depth_limited(&deep);
                let ok = v.is_ok();
                drop(v);
                ok
            })
            .unwrap();
        assert!(handle.join().unwrap());
    }

    #[test]
    fn parse_json_seperti_frappe() {
        assert_eq!(parse_json(&json!("[1]")).unwrap(), json!([1]));
        assert_eq!(parse_json(&json!([1])).unwrap(), json!([1]));
        assert_eq!(parse_json(&Json::Null).unwrap(), Json::Null);
        let e = parse_json(&json!("abc")).unwrap_err();
        assert_eq!(e.exc, ExcType::OrjsonJSONDecodeError);
        assert_eq!(
            e.exception_line(),
            "orjson.JSONDecodeError: unexpected character: line 1 column 1 (char 0)"
        );
    }

    #[test]
    fn urutan_sisip_dan_sort_keys() {
        let v: Json = serde_json::from_str(r#"{"b":1,"a":[1,2.5],"é":"x"}"#).unwrap();
        assert_eq!(orjson_dumps(&v), r#"{"b":1,"a":[1,2.5],"é":"x"}"#);
        assert_eq!(as_json_compact(&v), r#"{"a":[1,2.5],"b":1,"\u00e9":"x"}"#);
        assert_eq!(
            py_json_dumps(&v),
            r#"{"b": 1, "a": [1, 2.5], "\u00e9": "x"}"#
        );
        assert_eq!(as_json(&json!({"a": []})), "{\n \"a\": []\n}");
    }
}
