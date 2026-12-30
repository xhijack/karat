//! JSON encoders (D-11). Three families of upstream encoders whose output is visible from outside:
//!
//! | Function | Upstream | Used for |
//! | --- | --- | --- |
//! | [`orjson_dumps`] | `frappe/utils/data.py:orjson_dumps` (orjson, `OPT_PASSTHROUGH_DATETIME \| OPT_NON_STR_KEYS`) | API responses (`utils/response.py:as_json`), boot (`www/desk.html`), `_server_messages` |
//! | [`as_json_compact`] | `frappe/__init__.py:as_json(obj, indent=None, separators=(",", ":"))` | `tabSessions.sessiondata`, `Version.data` |
//! | [`as_json`] | `frappe/__init__.py:as_json(obj)` (indent 1) | other places that use the default |
//! | [`py_json_dumps`] | `json.dumps(obj)` default | `user_settings`, `last_known_versions` |
//!
//! Rules tested against the output of the oracle's Python (`tests/data/json_fixtures.json`):
//!
//! - orjson: compact, insertion order, raw UTF-8, floats in ryu format with `+` on a positive exponent
//!   (`1e+16`, `0.00001`, `1e-6`), NaN and Infinity become `null`.
//! - `json.dumps`/`frappe.as_json`: `ensure_ascii` (`\uXXXX` in lower case, surrogate pairs above the BMP), floats as
//!   Python's `repr()` (`1e-05`, `1e+16`), `sort_keys` only for `frappe.as_json`.
//!
//! Decoders: [`orjson_loads`] and [`parse_json`] (`frappe/utils/data.py:parse_json`), with yyjson-style
//! `orjson.JSONDecodeError` messages for the common errors (DEV-16).
//!
//! The input is a `serde_json::Value`, which with the feature `preserve_order` (active workspace-wide) keeps insertion
//! order like a Python dict. `Value` cannot hold NaN; a NaN from [`crate::Value::Float`] has already become
//! `null` in `Value::to_json`, as in orjson.

use crate::error::{ExcType, FrappeError};
use crate::limits::{JSON_INDENT, JSON_VALUES};
use serde_json::{Number, Value as Json};

#[derive(Clone, Copy)]
enum FloatStyle {
    /// orjson: ryu, positive exponent with `+`, plain decimal for -5 <= e10 <= 15.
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

/// Deepest container nesting that `orjson.dumps` still accepts (orjson 3.11.9, `RECURSION_LIMIT`): measured on the
/// oracle on 11 Dec 2026, `{"a": [[...253 list...]]}` (254 containers) passes, one more level gives `JSONEncodeError:
/// Recursion limit reached`.
pub const ORJSON_DUMPS_MAX_DEPTH: usize = 254;

/// `frappe.utils.orjson_dumps(obj, default=json_handler)`: the encoder of API responses and boot. An
/// `orjson.JSONEncodeError` (a value deeper than [`ORJSON_DUMPS_MAX_DEPTH`]) falls back to
/// `json.dumps(obj, default=default)` like `utils/data.py:orjson_dumps` (review finding L1d-32): `", "`/`": "`,
/// `ensure_ascii`, Python float `repr`.
pub fn orjson_dumps(v: &Json) -> String {
    if exceeds_depth(v, ORJSON_DUMPS_MAX_DEPTH) {
        return encode(v, PY_JSON_DUMPS);
    }
    encode(v, ORJSON)
}

/// Whether the value contains containers (list/dict) nested deeper than `max` levels (scanned iteratively). Only
/// containers go on the stack, because scalars do not add depth (B11, K-G1-1: no `Box<dyn Iterator>` per container and
/// no stack entry per cell).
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

/// `frappe.as_json(obj, indent=None, separators=(",", ":"))`: sorted keys, compact, `ensure_ascii`.
pub fn as_json_compact(v: &Json) -> String {
    encode(v, AS_JSON_COMPACT)
}

/// `frappe.as_json(obj)` with upstream defaults: `indent=1`, `separators=(",", ": ")`, sorted keys,
/// `ensure_ascii`.
pub fn as_json(v: &Json) -> String {
    encode(v, AS_JSON)
}

/// Length in bytes of [`as_json`]`(v)`, or None if over `max`. Computed without building the text, and it stops
/// as soon as the limit is exceeded: with deep nesting, indentation makes the output much longer than the value.
pub fn as_json_len(v: &Json, max: usize) -> Option<usize> {
    let mut left = max;
    count_value(v, 0, &mut left).then(|| max - left)
}

/// Subtract the length of [`write_value`] in the [`AS_JSON`] style from `left`; false if there is not enough.
fn count_value(v: &Json, level: usize, left: &mut usize) -> bool {
    fn take(left: &mut usize, n: usize) -> bool {
        match left.checked_sub(n) {
            Some(rest) => {
                *left = rest;
                true
            }
            None => false,
        }
    }
    fn text(left: &mut usize, s: &str) -> bool {
        let mut n = 2;
        for c in s.chars() {
            n += match c {
                '"' | '\\' | '\n' | '\r' | '\t' | '\x08' | '\x0c' => 2,
                ' '..='~' => 1,
                c => 6 * c.len_utf16(),
            };
        }
        take(left, n)
    }
    match v {
        Json::Array(a) if a.is_empty() => take(left, 2),
        Json::Object(m) if m.is_empty() => take(left, 2),
        // Brackets, commas, and indented lines: one per element at `level + 1`, one for the closing bracket at `level`.
        Json::Array(a) => {
            take(left, 2 + level + a.len() * (level + 3))
                && a.iter().all(|x| count_value(x, level + 1, left))
        }
        Json::Object(m) => {
            take(left, 2 + level + m.len() * (level + 5))
                && m.iter()
                    .all(|(k, x)| text(left, k) && count_value(x, level + 1, left))
        }
        Json::String(s) => text(left, s),
        scalar => {
            let mut out = String::new();
            write_value(&mut out, scalar, AS_JSON, level);
            take(left, out.len())
        }
    }
}

/// Python's `json.dumps(obj)` with default arguments: `", "`/`": "`, insertion order, `ensure_ascii`.
pub fn py_json_dumps(v: &Json) -> String {
    encode(v, PY_JSON_DUMPS)
}

/// `orjson.loads(s)` (orjson 3.x, yyjson parser). Error = the message of `orjson.JSONDecodeError`:
/// `<message>: line L column C (char P)`. Message and position are derived from the serde_json error category and match
/// the oracle's output for an empty document, an unexpected character, end of data, content after the document, a
/// trailing comma, and an invalid escape; other cases (infinite number, leading zero, lone surrogate) differ (DEV-16).
pub fn orjson_loads(s: &str) -> Result<Json, String> {
    if s.is_empty() {
        return Err(orjson_message(
            "Input is a zero-length, empty document",
            s,
            0,
        ));
    }
    loads_depth_limited(s).map_err(|e| deep_message(s, e))
}

/// `orjson.JSONDecodeError` message for text that [`loads_depth_limited`] rejects.
fn deep_message(s: &str, e: DeepError) -> String {
    match e {
        DeepError::Syntax(e) => orjson_error(s, &e),
        // yyjson points to the character after the opening bracket that exceeds the limit (checked on the oracle:
        // `[`×1025 -> `(char 1025)`).
        DeepError::TooDeep { at } => {
            orjson_message("array and object recursion depth exceeded", s, at + 1)
        }
        DeepError::TooLarge { at } => orjson_message(TOO_LARGE, s, at),
        DeepError::Thread(e) => e,
    }
}

/// Message for JSON text over [`JSON_VALUES`] or [`JSON_INDENT`] (DEV-82; no upstream equivalent).
pub const TOO_LARGE: &str = "document has too many values";

/// Maximum array/object depth that `orjson.loads` accepts (yyjson in orjson 3.x): checked on the oracle, 1024
/// levels pass and level 1025 is rejected, for arrays as well as objects.
pub const ORJSON_MAX_DEPTH: usize = 1024;

/// Depth that is parsed directly on the caller's thread: serde_json's default recursion limit, in use since
/// M1 on the stack of a tokio worker.
const INLINE_MAX_DEPTH: usize = 127;

/// Stack of the parser thread for text deeper than [`INLINE_MAX_DEPTH`]. serde_json recurses several frames
/// per level; a debug build needs 2-4 MiB for 1024 levels (measured by `maximum_depth_fits_on_stack`), more
/// than the stack of a tokio worker (2 MiB).
const DEEP_STACK_BYTES: usize = 32 * 1024 * 1024;

/// Failure of [`loads_depth_limited`].
#[derive(Debug)]
pub enum DeepError {
    /// The text is not JSON (the first error according to serde_json).
    Syntax(serde_json::Error),
    /// The opening bracket at byte offset `at` opens level 1025, and there is no syntax error before it.
    TooDeep { at: usize },
    /// The value at byte offset `at` exceeds [`JSON_VALUES`] or [`JSON_INDENT`] (DEV-82).
    TooLarge { at: usize },
    /// The parser thread for deep text could not be created, or it panicked (internal error).
    Thread(String),
}

/// Parse JSON with orjson's depth limit ([`ORJSON_MAX_DEPTH`]), not serde_json's default recursion limit of 128
/// (RF2-6: the oracle accepts a body `{"x":[[...]]}` 128 deep). Depth is first checked with a linear scan.
/// Text of at most 127 levels is parsed as before; deeper text is parsed by serde_json without a recursion
/// limit (feature `unbounded_depth`) on a thread with a large stack, once its depth is proven to be at most
/// 1024. If a level is too deep, the prefix before that bracket is parsed to look for an earlier syntax error
/// (yyjson reads in order and reports the first one).
///
/// The same scan rejects text whose value tree would take a multiple of the memory of the text itself
/// ([`JSON_VALUES`]) before a single value is built.
pub fn loads_depth_limited(s: &str) -> Result<Json, DeepError> {
    let scan = scan_depth(s, ORJSON_MAX_DEPTH);
    if let Some(at) = scan.too_large_at {
        return Err(DeepError::TooLarge { at });
    }
    let normalized = normalize_neg_zero(s);
    let s: &str = &normalized;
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

/// `serde_json::from_str` without a recursion limit on a thread with a stack of [`DEEP_STACK_BYTES`]. Only for text
/// whose depth [`scan_depth`] has already limited.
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
            .map_err(|e| {
                DeepError::Thread(format!("failed to create the JSON parser thread: {e}"))
            })?;
        handle
            .join()
            .map_err(|_| DeepError::Thread("the JSON parser thread panicked".into()))
    })
}

/// One JSON number literal in value position (see [`number_literals`]): its starting byte offset and text.
struct NumberLiteral<'a> {
    start: usize,
    text: &'a str,
}

impl NumberLiteral<'_> {
    /// Integer literal (no fraction/exponent): an `int` in `json.loads`/`orjson.loads`.
    fn is_integer(&self) -> bool {
        !self.text.contains(['.', 'e', 'E'])
    }
}

/// Number literals in value position (start of text, after `[`, `,`, or `:` outside a string), scanned linearly without
/// validating the JSON. A literal: an optional `-` and then consecutive characters `0-9 . e E + -`.
fn number_literals(s: &str) -> impl Iterator<Item = NumberLiteral<'_>> {
    let bytes = s.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut value_pos = true;
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < bytes.len() {
            let b = bytes[i];
            i += 1;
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
                b'"' => {
                    in_string = true;
                    value_pos = false;
                }
                b'[' | b',' | b':' => value_pos = true,
                b' ' | b'\t' | b'\n' | b'\r' => {}
                b'-' | b'0'..=b'9' if value_pos => {
                    let start = i - 1;
                    while i < bytes.len()
                        && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                    {
                        i += 1;
                    }
                    value_pos = false;
                    return Some(NumberLiteral {
                        start,
                        text: &s[start..i],
                    });
                }
                _ => value_pos = false,
            }
        }
        None
    })
}

/// The JSON integer literal `-0` becomes int `0` in both `json.loads` and `orjson.loads` (`int("-0") == 0`), while
/// serde_json reads it as the float `-0.0`. The `-` sign is replaced with a space (length and other error positions
/// stay), only for a literal that is exactly `-0` in value position; `-0.0`/`-0e0` stay floats (review finding L1d-23).
pub fn normalize_neg_zero(s: &str) -> std::borrow::Cow<'_, str> {
    let mut out: Option<Vec<u8>> = None;
    for n in number_literals(s).filter(|n| n.text == "-0") {
        out.get_or_insert_with(|| s.as_bytes().to_vec())[n.start] = b' ';
    }
    // Only an ASCII `-` byte is replaced with an ASCII space, so the UTF-8 stays valid.
    match out.map(String::from_utf8) {
        Some(Ok(text)) => std::borrow::Cow::Owned(text),
        _ => std::borrow::Cow::Borrowed(s),
    }
}

/// The first integer literal outside the range i64..u64 (a Python int is unlimited in `json.loads`; serde_json
/// reads it as a float). Used by the stdlib `json.loads` path to answer D-4 (review finding L1d-02).
pub fn big_int_literal(s: &str) -> Option<&str> {
    number_literals(s)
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

/// Result of [`scan_depth`].
struct DepthScan {
    /// Byte offset of the first `[`/`{` bracket that opens level `max + 1`.
    too_deep_at: Option<usize>,
    /// Greatest depth before `too_deep_at` (or in the whole text).
    max_depth: usize,
    /// Byte offset of the first value that exceeds [`JSON_VALUES`] or [`JSON_INDENT`].
    too_large_at: Option<usize>,
}

/// Whether the value tree of a client's JSON text stays within [`JSON_VALUES`] and [`JSON_INDENT`]. For paths that
/// parse on their own; [`loads_depth_limited`], [`orjson_loads`], and [`parse_json`] already check it.
pub fn within_limits(s: &str) -> bool {
    scan_depth(s, usize::MAX).too_large_at.is_none()
}

/// Whether [`loads_depth_limited`] rejects the text for its size ([`DeepError::TooLarge`]), not for its content.
pub fn too_large(s: &str) -> bool {
    scan_depth(s, ORJSON_MAX_DEPTH).too_large_at.is_some()
}

/// Valid JSON that is rejected for its size. Large text that is not JSON at all is not included.
pub fn is_json_too_large(s: &str) -> bool {
    use crate::html::{JsonCheck, check_json_py};
    too_large(s) && !matches!(check_json_py(s), JsonCheck::Invalid)
}

/// `frappe.parse_json(s)` in a `try` block that swallows `ValueError`: `None` = `s` is not JSON. JSON over the limits
/// (DEV-82) and a failure of the parser itself stay errors, because the caller's fallback value would hide that the
/// client's input is not used.
pub fn loads_if_json(s: &str) -> Result<Option<Json>, FrappeError> {
    match loads_depth_limited(s) {
        Ok(v) => Ok(Some(v)),
        Err(e) => unless_invalid(s, e),
    }
}

fn unless_invalid(s: &str, e: DeepError) -> Result<Option<Json>, FrappeError> {
    match e {
        DeepError::Thread(e) => Err(FrappeError::internal(e)),
        DeepError::TooLarge { .. } if is_json_too_large(s) => {
            let message = deep_message(s, e);
            Err(FrappeError::new(ExcType::OrjsonJSONDecodeError, message))
        }
        _ => Ok(None),
    }
}

/// Weight of one array and one object relative to one scalar value in [`JSON_VALUES`]: serde_json reserves room for
/// four elements, and an object also a hash table.
pub const ARRAY_WEIGHT: usize = 3;
pub const OBJECT_WEIGHT: usize = 6;

/// Linear scan of the brackets outside strings. For a valid prefix, the string state and depth here equal those
/// serde_json reads, so serde_json never recurses deeper than `max_depth`.
///
/// The number of values is counted from commas and opening brackets, and the amount of `as_json` indentation from the
/// depth of every line it would write; for valid text both are exact or slightly high.
fn scan_depth(s: &str, max: usize) -> DepthScan {
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    let mut values = 0usize;
    let mut indent = 0usize;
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
            b'"' => {
                in_string = true;
                continue;
            }
            b'[' | b'{' => {
                depth += 1;
                if depth > max {
                    return DepthScan {
                        too_deep_at: Some(i),
                        max_depth,
                        too_large_at: None,
                    };
                }
                max_depth = max_depth.max(depth);
                values += if b == b'[' {
                    ARRAY_WEIGHT
                } else {
                    OBJECT_WEIGHT
                };
                // The line of the first element and the line of the closing bracket.
                indent += 2 * depth;
            }
            b',' => {
                values += 1;
                indent += depth;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                continue;
            }
            _ => continue,
        }
        if values > JSON_VALUES || indent > JSON_INDENT {
            return DepthScan {
                too_deep_at: None,
                max_depth,
                too_large_at: Some(i),
            };
        }
    }
    DepthScan {
        too_deep_at: None,
        max_depth,
        too_large_at: None,
    }
}

/// `frappe.parse_json(val)`: string -> `orjson.loads` (failure: `orjson.JSONDecodeError` 500), otherwise the value
/// as is (a dict becomes a `frappe._dict`, not visible from outside).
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
            // serde_json points to the closing bracket; yyjson points to the comma.
            let comma = s[..at].rfind(',').unwrap_or(at);
            orjson_message("trailing comma is not allowed", s, comma)
        }
        "invalid escape" => orjson_message("invalid escaped character in string", s, at),
        _ => orjson_message("unexpected character", s, at),
    }
}

/// Byte offset of a serde_json position (line and column 1-based; the column points to the failing character).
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

/// `<message>: line L column C (char P)` for byte offset `at` (character positions, like `json.JSONDecodeError`).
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
                // UTF-8 byte order equals code point order (Python str comparison).
                entries.sort_by(|a, b| a.0.cmp(b.0));
                write_entries(out, entries.into_iter(), style, level);
            } else {
                // B11 (K-G1-1): insertion order straight from the map, without a Vec of entries per object.
                write_entries(out, map.iter(), style, level);
            }
            newline_indent(out, style, level);
            out.push('}');
        }
    }
}

/// Object content `key<sep>value` separated by `item_sep`, without the braces.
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
    // `fmt::Write` for `String` never fails; written directly without a temporary `String` (B11).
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

/// Escape a string like orjson (`ensure_ascii = false`) or `json.dumps` (`ensure_ascii = true`).
/// Both use the short forms `\b \t \n \f \r` and lower-case `\u00XX` for other control characters.
///
/// B11 (K-G1-1): a piece without escapes is copied in one go (`push_str`), not per character. For orjson
/// (`ensure_ascii = false`) a scan per byte is enough, because bytes that need escaping (`"`, `\`, < 0x20) are always
/// ASCII and never occur inside a multi-byte UTF-8 sequence.
fn write_str(out: &mut String, s: &str, ensure_ascii: bool) {
    out.push('"');
    let mut start = 0;
    if ensure_ascii {
        for (i, c) in s.char_indices() {
            // json.dumps(ensure_ascii=True): everything outside ' '..'~' is escaped, including DEL (0x7f).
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

/// Escape one ASCII character that must be escaped: the short forms `\" \\ \b \t \n \f \r`, otherwise `\u00XX`
/// (other control characters, and DEL for `ensure_ascii`).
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

/// Lower-case `\uXXXX` for one UTF-16 unit (always <= 0xFFFF), without `format!`.
fn push_u_escape(out: &mut String, unit: u32) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push_str("\\u");
    for shift in [12, 8, 4, 0] {
        out.push(char::from(HEX[((unit >> shift) & 0xf) as usize]));
    }
}

/// The shortest digits that round-trip and their decimal exponent for `|f|`: `v = 0.d1d2… × 10^decpt` (`0.0` ->
/// `("0", 1)`). One implementation for CPython's `repr(float)` (`Python/dtoa.c:_Py_dg_dtoa` mode 0), orjson (ryu), and
/// `Number.prototype.toString` in JS (V8; ECMA-262 `Number::toString` step 5): the number of digits comes from Rust's
/// `{:e}` (the shortest digits that round-trip), and if the exact value lies right between two candidates of that
/// length that both round-trip, the candidate with an even last digit is chosen (G1D-3 review G1). Rust's `{:e}` rounds
/// ties up: `1893768855040000.25` -> `1.8937688550400003e15`, while Python, orjson, and V8 give `…0.2`.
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

/// The even candidate if `a` (positive, finite) lies exactly between `I × 10^q` and `(I + 1) × 10^q` with
/// `q = decpt - len(digits)` and `digits` being one of them; None if there is no tie, the even candidate is already
/// chosen, or the even candidate does not round-trip or has another length.
fn even_tie_digits(a: f64, digits: &str, decpt: i32) -> Option<String> {
    let n = i32::try_from(digits.len()).ok()?;
    let q = decpt - n;
    // a = m × 2^e (m a 53-bit integer), m = m_odd × 2^t.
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
    // 2a / 10^q = m_odd × 2^(t + e - q + 1) × 5^(-q) must be an odd number (= 2I + 1): the power of two is exactly
    // zero, and for q > 0 m_odd is divisible by 5^q.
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
    // The even candidate must convert back to the same value (ulp asymmetry at a power-of-two boundary).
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

/// Float as in orjson 3.11 (ryu): `1e+16`, `0.00001`, `1e-6`, `100.0`; non-finite becomes `null`.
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
    // ryu pretty::format64: plain decimal if -5 < decpt <= 16.
    if -5 < decpt && decpt <= 16 {
        push_fixed(&mut out, &digits, decpt);
    } else {
        push_sci(&mut out, &digits, decpt, true, 1);
    }
    out
}

/// Python's `float.__repr__`: scientific notation if `decpt <= -4` or `decpt > 16`, exponent of at least two digits
/// (`1e-05`, `1e+16`), `.0` for whole numbers, `nan`/`inf`/`-inf`.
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

    /// Limit on the number of values (DEV-82): exactly at the limit is parsed, one more is rejected before the tree is
    /// built, and commas inside strings do not count.
    #[test]
    fn value_count_limit() {
        let list = |n: usize| format!("[0{}]", ",0".repeat(n));
        let v = loads_depth_limited(&list(JSON_VALUES - ARRAY_WEIGHT)).unwrap();
        assert_eq!(v.as_array().unwrap().len(), JSON_VALUES - ARRAY_WEIGHT + 1);
        let over = list(JSON_VALUES - ARRAY_WEIGHT + 1);
        assert!(
            matches!(loads_depth_limited(&over), Err(DeepError::TooLarge { at }) if at == over.len() - 3)
        );
        assert!(!within_limits(&over));
        let e = parse_json(&Json::String(over)).unwrap_err();
        assert_eq!(e.exc, ExcType::OrjsonJSONDecodeError);
        assert!(e.message.starts_with(TOO_LARGE), "{}", e.message);
        let objects = |n: usize| format!("[{}0]", "{},".repeat(n));
        let fit = (JSON_VALUES - ARRAY_WEIGHT) / (OBJECT_WEIGHT + 1);
        assert!(within_limits(&objects(fit)));
        assert!(!within_limits(&objects(fit + 1)));
        let text = format!("[\"{}\"]", ",[{".repeat(JSON_VALUES));
        assert!(loads_depth_limited(&text).is_ok());
    }

    /// The fallback value is only for text that is not JSON at all; JSON over the limits is an error.
    #[test]
    fn only_non_json_is_swallowed() {
        assert_eq!(loads_if_json("[1]").unwrap(), Some(json!([1])));
        let commas = ",0".repeat(JSON_VALUES);
        for text in [
            "",
            "a=1",
            "[1",
            "[1] x",
            &"[".repeat(2000),
            &commas,
            &format!("a=[{commas}"),
        ] {
            assert_eq!(loads_if_json(text).unwrap(), None, "{:.10}", text);
        }
        let over = format!("[0{commas}]");
        let e = loads_if_json(&over).unwrap_err();
        assert_eq!(e.exc, ExcType::OrjsonJSONDecodeError);
        assert!(e.message.starts_with(TOO_LARGE), "{}", e.message);
        assert!(too_large(&over) && !too_large("[0"));
        // A parser thread that could not be created does not mean that the text is not JSON.
        let failed = DeepError::Thread("failed".into());
        assert_eq!(unless_invalid("[1]", failed).unwrap_err().message, "failed");
    }

    /// Indentation limit (DEV-82): its amount bounds the length of `as_json` for text that is both deep and long.
    #[test]
    fn indentation_limit() {
        let text = |n: usize| {
            format!(
                "{}0{}{}",
                "[".repeat(1000),
                ",0".repeat(n),
                "]".repeat(1000)
            )
        };
        // Brackets: 2 x (1 + ... + 1000); every comma at depth 1000.
        let fit = (JSON_INDENT - 1000 * 1001) / 1000;
        let v = loads_depth_limited(&text(fit)).unwrap();
        let out = as_json(&v);
        let spaces = out.bytes().filter(|&b| b == b' ').count();
        assert!(
            spaces <= JSON_INDENT && spaces > JSON_INDENT / 10 * 9,
            "{spaces}"
        );
        assert!(!within_limits(&text(fit + 1)));
    }

    #[test]
    fn as_json_length_without_writing() {
        for v in [
            json!(null),
            json!(-1.5e300),
            json!([]),
            json!({}),
            json!([[], {}, [1, "a"], {"b": [true, {"c": null}], "a": 2.0}]),
            json!({"é\n\u{7f}": "\u{1f600}\"\\\u{1}\t", "": [[[{"x": u64::MAX}]]]}),
            nest(50),
        ] {
            let len = as_json(&v).len();
            assert_eq!(as_json_len(&v, len), Some(len), "{v}");
            assert_eq!(as_json_len(&v, usize::MAX), Some(len), "{v}");
            assert_eq!(as_json_len(&v, len - 1), None, "{v}");
        }
    }

    /// The per-character string encoder from before B11, used as reference.
    fn write_str_reference(s: &str, ensure_ascii: bool) -> String {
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

    /// B11: the piece-based string encoder equals the per-character reference for all ASCII, DEL, Latin-1, BMP,
    /// and above the BMP, in both `ensure_ascii` modes.
    #[test]
    fn write_str_matches_reference() {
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
                    write_str_reference(s, ensure_ascii),
                    "{s:?} {ensure_ascii}"
                );
            }
        }
    }

    /// B11: depth only counts containers; scalars and empty containers at the deepest level.
    #[test]
    fn exceeds_depth_boundary() {
        assert!(!exceeds_depth(&json!(1), 0));
        assert!(exceeds_depth(&json!([]), 0));
        assert!(!exceeds_depth(&json!([]), 1));
        assert!(!exceeds_depth(&json!({"a": [1, "x", null]}), 2));
        assert!(exceeds_depth(&json!({"a": [1, {}]}), 2));
        assert!(!exceeds_depth(&nest(254), ORJSON_DUMPS_MAX_DEPTH));
        assert!(exceeds_depth(&nest(255), ORJSON_DUMPS_MAX_DEPTH));
    }

    /// B11: integers are written without a temporary `String`, the result equals `to_string`.
    #[test]
    fn orjson_whole_numbers() {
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

    /// Review finding L1d-32: `orjson.dumps` fails from container 255 on, then `utils/data.py:orjson_dumps` uses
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

    /// L1d-23: the integer literal `-0` = int 0 (oracle: `orjson.loads(b'-0')` and `json.loads('-0')` -> 0), `-0.0`
    /// stays a float; text inside strings and error positions do not change.
    #[test]
    fn neg_zero_becomes_int_zero() {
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
        // `-01` (leading zero) is not rewritten: its error still belongs to the original literal.
        assert_eq!(normalize_neg_zero("[-01]"), "[-01]");
        assert_eq!(normalize_neg_zero("{\"a\" -0}"), "{\"a\" -0}");
    }

    /// L1d-02: integer literals outside i64..u64 (Python's unlimited `int`) are detected; floats and u64 are not.
    #[test]
    fn large_int_literals() {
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

    /// G1D-3 (review G1): an exact value right between the two shortest candidates takes the even digit, like CPython's
    /// `repr` (`_Py_dg_dtoa` mode 0), orjson (ryu), and V8; other values keep the digits of Rust's `{:e}`. A tie
    /// literal needs 18 significant digits (the exact value of a double with ulp 0.25), so `excessive_precision` is
    /// switched off in this test only.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn shortest_digits_tie_to_even() {
        assert_eq!(
            shortest_digits(1893768855040000.25),
            ("18937688550400002".to_owned(), 16)
        );
        assert_eq!(orjson_float(1893768855040000.25), "1893768855040000.2");
        assert_eq!(py_float_repr(-1728000000001000.25), "-1728000000001000.2");
        assert_eq!(py_float_repr(1396716305402148.75), "1396716305402148.8");
        assert_eq!(py_float_repr(1396716305402148.25), "1396716305402148.2");
        // Not a tie: unchanged.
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
    fn float_orjson_and_repr() {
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
    fn orjson_loads_messages_like_oracle() {
        // Output of `orjson.loads` in the oracle container (orjson 3.x, 7 Dec 2026).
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

    /// RF2-6: yyjson's depth limit of 1024 (arrays and objects), not serde_json's recursion limit of 128. Messages and
    /// positions are from `orjson.loads` on the oracle.
    #[test]
    fn depth_like_orjson() {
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
        // Brackets inside strings do not count; a syntax error before a level that is too deep is reported first.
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

    /// Text of 1024 levels is parsed on a thread with a large stack, so a caller on a small thread (512 KiB, debug
    /// build; tokio worker 2 MiB) does not run out of stack, also when the resulting `Value` is dropped. serde_json
    /// without a recursion limit needs 2-4 MiB by itself in a debug build.
    #[test]
    fn maximum_depth_fits_on_stack() {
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
    fn parse_json_like_frappe() {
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
    fn insertion_order_and_sort_keys() {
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
