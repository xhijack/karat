//! Writes of documents to tables: port of `model/document.py:Document.db_insert`, `db_update`,
//! `_handle_hash_conflict`, `show_unique_validation_message`, `get_field_name_by_key_name`,
//! `get_label_from_fieldname` (FR-DOC-3, M3-D9). The SQL is built with `sea-query` (D-6); table and column names
//! come from `meta.get_valid_fields()` (FR-DB-4).

use crate::pyval;
use crate::serialize::{ValidDict, get_valid_dict};
use indexmap::IndexMap;
use karat_core::messages::MsgPrint;
use karat_core::pyrepr::{PyArg, py_repr, py_repr_args};
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use regex::Regex;
use sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::Value as Json;
use std::sync::LazyLock;

/// A document value as a sea-query bind value. A Python `bool` is sent as 0/1 (MySQLdb). Lists/dicts have already
/// been resolved by [`mysqldb_args`] before the statement is built; one that still reaches this point is an
/// internal error.
fn to_sea(v: &Value) -> FrappeResult<sea_query::Value> {
    use sea_query::Value as Q;
    Ok(match v {
        Value::Null => Q::String(None),
        Value::Int(i) => Q::BigInt(Some(*i)),
        Value::Float(f) => Q::Double(Some(*f)),
        Value::Str(s) => Q::String(Some(s.clone())),
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => Q::String(Some(pyval::cstr(v))),
        Value::Json(Json::Bool(b)) => Q::Bool(Some(*b)),
        Value::Json(Json::String(s)) => Q::String(Some(s.clone())),
        Value::Json(Json::Null) => Q::String(None),
        // Python int 2^63..2^64-1 (JSON number u64): MySQLdb `Connection.literal(int)` = `str(int)`, so a text column
        // stores all digits; bound as BIGINT UNSIGNED like `karat_db::bind_value` (review finding L1e-01/L1d-02).
        Value::Json(Json::Number(n)) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => Q::BigInt(Some(i)),
            (None, Some(u)) => Q::BigUnsigned(Some(u)),
            (None, None) => Q::Double(n.as_f64()),
        },
        Value::Json(_) => {
            return Err(FrappeError::internal(
                "a list/dict value reached bind without mysqldb_args",
            ));
        }
    })
}

/// An upstream `frappe.db.sql(query, values)` statement whose values are passed to MySQLdb as is (K13).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Upstream<'a> {
    /// `db_insert`: `INSERT INTO `tab<dt>` (<columns>)\n\t\t\t\t\tVALUES (%s, ...)`, arguments `list(d.values())`.
    Insert {
        doctype: &'a str,
        columns: &'a [&'a str],
    },
    /// `db_update`: `UPDATE `tab<dt>`\n\t\t\t\tSET `k`=%s, ... WHERE `name`=%s`, arguments
    /// `[*list(d.values()), name]` (`columns` without `name`).
    Update {
        doctype: &'a str,
        columns: &'a [&'a str],
    },
    /// `update_single`: `insert into `tabSingles` (doctype, field, value)\n\t\t\t\t\tvalues (%s, %s, %s)`, arguments
    /// the tuple `(doctype, field, value)`.
    Single,
}

impl Upstream<'_> {
    /// Query text after `.format(...)` and `query.strip()` in `Database.sql`.
    fn template(&self) -> String {
        let quoted = |cols: &[&str], suffix: &str| {
            cols.iter()
                .map(|c| format!("`{c}`{suffix}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match self {
            Upstream::Insert { doctype, columns } => format!(
                "INSERT INTO `tab{doctype}` ({})\n\t\t\t\t\tVALUES ({})",
                quoted(columns, ""),
                vec!["%s"; columns.len()].join(", ")
            ),
            Upstream::Update { doctype, columns } => format!(
                "UPDATE `tab{doctype}`\n\t\t\t\tSET {} WHERE `name`=%s",
                quoted(columns, "=%s")
            ),
            Upstream::Single => {
                "insert into `tabSingles` (doctype, field, value)\n\t\t\t\t\tvalues (%s, %s, %s)"
                    .to_owned()
            }
        }
    }

    /// `repr(values)` in the `Syntax error in query` log: a list for `db_insert`/`db_update`, a tuple for Single.
    fn args_repr(&self, args: &[PyArg]) -> String {
        match self {
            Upstream::Single => py_repr_args(args),
            _ => py_repr(&PyArg::List(args.to_vec())),
        }
    }
}

/// A column value as the Python object that reaches MySQLdb (dates are already `str()` from `get_valid_dict`).
pub(crate) fn py_arg(v: &Value) -> PyArg {
    match v {
        Value::Null => PyArg::None,
        Value::Int(i) => PyArg::Int(i128::from(*i)),
        Value::Float(f) => PyArg::Float(*f),
        Value::Str(s) => PyArg::Str(s.clone()),
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => PyArg::Str(pyval::cstr(v)),
        Value::Json(j) => PyArg::from_json(j),
    }
}

/// The first failure of mysqlclient's `connection.literal(arg)` (argument order, then list contents from left to
/// right through `_tuple_literal`).
fn literal_fail(v: &PyArg) -> Option<FrappeError> {
    match v {
        // `database/mariadb/mysqlclient.py:escape_dict` (CONVERSION_MAP `dict`).
        PyArg::Dict(_) => Some(FrappeError::new(
            ExcType::TypeError,
            "dict can not be used as parameter",
        )),
        // `MySQLdb/converters.py:Float2Str`, same as `karat_db::DbError::NonFiniteFloat`.
        PyArg::Float(f) if !f.is_finite() => Some(FrappeError::new(
            ExcType::ProgrammingError,
            format!(
                "{} can not be used with MySQL",
                karat_core::pyrepr::py_float_repr(*f)
            ),
        )),
        PyArg::List(items) | PyArg::Tuple(items) => items.iter().find_map(literal_fail),
        _ => None,
    }
}

fn has_list(v: &PyArg) -> bool {
    matches!(v, PyArg::List(_) | PyArg::Tuple(_))
}

/// There is an empty list at any depth: MySQLdb writes `()`, which the MariaDB parser rejects (1064).
fn has_empty_list(v: &PyArg) -> bool {
    match v {
        PyArg::List(items) | PyArg::Tuple(items) => {
            items.is_empty() || items.iter().any(has_empty_list)
        }
        _ => false,
    }
}

/// There is a list with more than one element: `(a,b)` is a row constructor, MariaDB answers 1241.
fn has_row_constructor(v: &PyArg) -> bool {
    match v {
        PyArg::List(items) | PyArg::Tuple(items) => {
            items.len() > 1 || items.iter().any(has_row_constructor)
        }
        _ => false,
    }
}

/// `(x)` = `x` for MariaDB: a one-element list is flattened down to a scalar.
fn flatten(v: &Value) -> Value {
    let Value::Json(j) = v else {
        return v.clone();
    };
    let mut cur = j;
    while let Json::Array(items) = cur {
        match items.as_slice() {
            [one] => cur = one,
            _ => break,
        }
    }
    Value::Json(cur.clone())
}

/// `MySQLdb.converters.Float2Str`: `repr(o)`, plus `e0` when it has no exponent.
fn float2str(f: f64) -> String {
    let s = karat_core::pyrepr::py_float_repr(f);
    if s.contains('e') { s } else { format!("{s}e0") }
}

/// `connection.string_literal`: `mysql_real_escape_string` (utf8mb4, without `NO_BACKSLASH_ESCAPES`), then quotes.
pub(crate) fn push_string_literal(out: &mut String, s: &str) {
    out.push('\'');
    for c in s.chars() {
        match c {
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '\u{1a}' => out.push_str("\\Z"),
            c => out.push(c),
        }
    }
    out.push('\'');
}

/// `connection.literal(o)` (mysqlclient 2.2.7): str is quoted, list/tuple `(a,b)` without spaces
/// (`_tuple_literal`), bool `1`/`0`, None `NULL`, float `Float2Str`. `err_at` records the position of `)` in the
/// first `()` (the parser error token).
fn push_literal(out: &mut String, v: &PyArg, err_at: &mut Option<usize>) {
    match v {
        PyArg::None => out.push_str("NULL"),
        PyArg::Bool(b) => out.push_str(if *b { "1" } else { "0" }),
        PyArg::Int(i) => out.push_str(&i.to_string()),
        PyArg::Float(f) => out.push_str(&float2str(*f)),
        PyArg::Str(s) => push_string_literal(out, s),
        PyArg::List(items) | PyArg::Tuple(items) => {
            out.push('(');
            if items.is_empty() && err_at.is_none() {
                *err_at = Some(out.len());
            }
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                push_literal(out, item, err_at);
            }
            out.push(')');
        }
        // Not reached: a dict is rejected earlier (`TypeError`).
        PyArg::Dict(_) | PyArg::Exc { .. } => out.push_str(&py_repr(v)),
    }
}

/// The 1064 message of MariaDB 11.8 (`THD::parse_error`, `ER_PARSE_ERROR` "... near '%-.80T' at line %d") for the
/// SQL text `sql` that is rejected at byte `at`. The text from the error token to the end of the query: characters
/// outside the BMP become `?` (conversion to the message charset), more than 80 bytes is cut at 77 bytes on a
/// character boundary plus `...`, then control characters (U+0000–U+001F except tab/LF/CR, U+007F–U+009F) are
/// written as `\HHHH`. Line = 1 + the number of LFs before the token. Observed in the oracle (MariaDB 11.8.9) with
/// multibyte, emoji, and control text (K13).
pub(crate) fn parse_error(sql: &str, at: usize) -> FrappeError {
    let rest = sql.get(at..).unwrap_or("");
    let line = 1 + sql.get(..at).unwrap_or("").matches('\n').count();
    let converted: String = rest
        .chars()
        .map(|c| if u32::from(c) > 0xFFFF { '?' } else { c })
        .collect();
    let near = if converted.len() > 80 {
        let mut end = 77;
        while !converted.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &converted[..end])
    } else {
        converted
    };
    let mut printable = String::with_capacity(near.len());
    for c in near.chars() {
        let cp = u32::from(c);
        if (cp < 0x20 && !matches!(c, '\t' | '\n' | '\r')) || (0x7F..=0x9F).contains(&cp) {
            printable.push_str(&format!("\\{cp:04X}"));
        } else {
            printable.push(c);
        }
    }
    let message = format!(
        "You have an error in your SQL syntax; check the manual that corresponds to your MariaDB server version for the right syntax to use near '{printable}' at line {line}"
    );
    mysqldb_error(1064, &message)
}

/// `MySQLdb.<Class>: (errno, 'message')` with the full Python `repr` (`isprintable`) for the message.
pub(crate) fn mysqldb_error(errno: u16, message: &str) -> FrappeError {
    FrappeError::new(
        ExcType::from_mysql_errno(errno),
        py_repr_args(&[PyArg::from(errno), PyArg::from(message)]),
    )
}

/// `Database.sql`: `frappe.log(f"Syntax error in query:\n{query} {values or ''}")` for 1064.
pub(crate) fn syntax_error_log(query: &str, values: &str) -> String {
    format!("Syntax error in query:\n{query} {values}")
}

/// Python's `repr(bytes)`/`ascii(bytes)`: `b'...'`, or `b"..."` when it contains `'` but no `"`; `\\`, quotes,
/// `\t`, `\n`, `\r` are escaped, other bytes outside 0x20–0x7E become `\xhh`.
pub(crate) fn py_bytes_repr(b: &[u8]) -> String {
    let quote = if b.contains(&b'\'') && !b.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(b.len() + 3);
    out.push('b');
    out.push(quote);
    for &c in b {
        match c {
            b'\\' => out.push_str("\\\\"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            c if char::from(c) == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7E => out.push(char::from(c)),
            c => out.push_str(&format!("\\x{c:02x}")),
        }
    }
    out.push(quote);
    out
}

/// The argument available for the next `%` specification in CPython 3.14's `bytes % mapping` (`_PyBytes_FormatEx`:
/// `args`/`argidx`). At first the mapping itself; `%(key)` replaces it with the value of the key, and once used
/// there is none left (`not enough arguments for format string`).
#[derive(Clone, Copy)]
enum FmtArg<'a> {
    Mapping,
    Bytes(&'a [u8]),
}

/// Errors of mysqlclient's `query % args`: `TypeError` is wrapped in `ProgrammingError(str(m))`
/// (`cursors.py:_mogrify`), other errors are passed on as is.
fn fmt_type_error(msg: impl Into<String>) -> FrappeError {
    FrappeError::new(ExcType::ProgrammingError, msg)
}

fn fmt_value_error(msg: impl Into<String>) -> FrappeError {
    FrappeError::new(ExcType::ValueError, msg)
}

/// Byte limit of the output after position `mark`: the 1064 message uses only 80 bytes, giant width padding need
/// not be built.
const MOGRIFY_TAIL: usize = 4096;

/// A `bytes % mapping` allocation that is certain to fail with `MemoryError` in the oracle (review finding L1e-33).
/// CPython 3.14's `_PyBytes_FormatEx` allocates `width` bytes per specification (`_PyBytesWriter_Prepare`): above
/// `PY_SSIZE_T_MAX` it is always `MemoryError`; below that, `malloc` is refused by the Linux overcommit heuristic
/// when it exceeds the host's RAM + swap. Measured 11 Dec 2026 in the oracle container (host 15 GiB RAM + 7 GiB
/// swap): widths 2^35 (32 GiB), 2^36, 2^46, 2^47, and 2^63-1 give `MemoryError`. Output from 1 GiB up to this limit
/// depends on the environment (DEV-30).
pub(crate) const MOGRIFY_ALLOC_LIMIT: u64 = 1 << 35;

/// Result of [`mogrify_named`].
#[derive(Debug)]
pub(crate) struct Mogrified {
    /// Output text, cut [`MOGRIFY_TAIL`] bytes after `mark`.
    pub text: String,
    /// Position of `mark` in `text`.
    pub mark: Option<usize>,
    /// Full output length (width padding is counted, not built): the size of the text statement that
    /// mysqlclient sends to MariaDB (`max_allowed_packet`, review finding L1e-41).
    pub len: u64,
}

/// mysqlclient's `query % args` for dict `args` (`cursors.py:_mogrify`, CPython 3.14 `bytes % mapping`), with the
/// `args` values already being literals (`connection.literal`). Used only for error message text (Karat's
/// statements are still bound, FR-DB-4). `mark` = a byte position in `query` whose position in the output is
/// returned (the error token of the MariaDB parser).
///
/// Replicated rules (observed in the oracle's Python 3.14.8, K13): `%%` -> `%`; `%(key)` (nested parentheses are
/// counted; without a closing one `ValueError: incomplete format key`; a missing key `KeyError: b'key'`); flags
/// `-+ #0`; width and precision as digits (`width too big` above `PY_SSIZE_T_MAX`, `prec too big` above `INT_MAX`)
/// or `*` (`* wants int`); one modifier `hlL`; end of text inside a specification `ValueError: incomplete format`;
/// no argument left `not enough arguments for format string`; conversions `s`/`b` (bytes as is), `r`/`a`
/// (`ascii()`), numbers and `c` fail with `TypeError`, other characters `ValueError: unsupported format character`
/// (byte >= 0x80: `OverflowError`, except the byte right after width/precision digits, which is read with
/// `Py_CHARMASK`: `ValueError` with the Latin-1 character).
pub(crate) fn mogrify_named(
    query: &str,
    args: &[(String, Vec<u8>)],
    mark: usize,
) -> FrappeResult<Mogrified> {
    let fmt = query.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(fmt.len() + 64);
    // Full output length; `out` stores only up to `cap`.
    let mut total: u64 = 0;
    let mut mapped = None;
    let mut avail = Some(FmtArg::Mapping);
    let mut i = 0;
    let incomplete = || fmt_value_error("incomplete format");
    while i < fmt.len() {
        // Before `mark` there are only short parameters (`%(paramN)s`); the 64 MiB limit is only a memory guard.
        let cap = mapped.map_or(64 << 20, |m: usize| m.saturating_add(MOGRIFY_TAIL));
        if i == mark {
            mapped = Some(out.len());
        }
        let c = fmt[i];
        i += 1;
        if c != b'%' {
            if out.len() < cap {
                out.push(c);
            }
            total = total.saturating_add(1);
            continue;
        }
        if fmt.get(i) == Some(&b'%') {
            if out.len() < cap {
                out.push(b'%');
            }
            total = total.saturating_add(1);
            i += 1;
            continue;
        }
        if fmt.get(i) == Some(&b'(') {
            let start = i + 1;
            let mut depth = 1;
            let mut j = start;
            while j < fmt.len() && depth > 0 {
                match fmt[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth > 0 {
                return Err(fmt_value_error("incomplete format key"));
            }
            let key = &fmt[start..j - 1];
            let Some((_, value)) = args.iter().find(|(k, _)| k.as_bytes() == key) else {
                return Err(FrappeError::new(ExcType::KeyError, py_bytes_repr(key)));
            };
            avail = Some(FmtArg::Bytes(value));
            i = j;
        }
        let mut next_arg = || {
            avail
                .take()
                .ok_or_else(|| fmt_type_error("not enough arguments for format string"))
        };
        let mut ljust = false;
        while let Some(&f) = fmt.get(i) {
            match f {
                b'-' => ljust = true,
                b'+' | b' ' | b'#' | b'0' => {}
                _ => break,
            }
            i += 1;
        }
        // `width` has type Py_ssize_t, `prec` has type int (`width too big` above PY_SSIZE_T_MAX, `prec too big` above
        // INT_MAX; review finding L1e-32).
        let mut number = |i: &mut usize, too_big: &str, max: i64| -> FrappeResult<Option<usize>> {
            if fmt.get(*i) == Some(&b'*') {
                *i += 1;
                next_arg()?;
                return Err(fmt_type_error("* wants int"));
            }
            let mut n: Option<i64> = None;
            while let Some(&d) = fmt.get(*i).filter(|d| d.is_ascii_digit()) {
                let v = n.unwrap_or(0);
                let d = i64::from(d - b'0');
                if v > (max - d) / 10 {
                    return Err(fmt_value_error(too_big));
                }
                n = Some(v * 10 + d);
                *i += 1;
            }
            Ok(n.map(|v| usize::try_from(v).unwrap_or(usize::MAX)))
        };
        // The byte after a run of width/precision digits is read with `Py_CHARMASK` (unsigned), other bytes as signed
        // `char` (review finding L1e-31): this decides `ValueError` vs `OverflowError` for a conversion byte >= 0x80.
        let before = i;
        let width = number(&mut i, "width too big", i64::MAX)?.unwrap_or(0);
        let mut masked = i > before;
        let mut prec = None;
        if fmt.get(i) == Some(&b'.') {
            i += 1;
            let before = i;
            prec = Some(number(&mut i, "prec too big", i64::from(i32::MAX))?.unwrap_or(0));
            masked = i > before;
        }
        if matches!(fmt.get(i), Some(b'h' | b'l' | b'L')) {
            i += 1;
            masked = false;
        }
        let Some(&conv) = fmt.get(i) else {
            return Err(incomplete());
        };
        let conv_at = i;
        i += 1;
        let arg = next_arg()?;
        let (type_name, len) = match arg {
            FmtArg::Mapping => ("dict", 0),
            FmtArg::Bytes(b) => ("bytes", b.len()),
        };
        let mut text = match (conv, arg) {
            (b's' | b'b', FmtArg::Bytes(b)) => b.to_vec(),
            (b's' | b'b', FmtArg::Mapping) => {
                return Err(fmt_type_error(
                    "%b requires a bytes-like object, or an object that implements __bytes__, not 'dict'",
                ));
            }
            (b'r' | b'a', FmtArg::Bytes(b)) => py_bytes_repr(b).into_bytes(),
            (b'r' | b'a', FmtArg::Mapping) => {
                let items: Vec<String> = args
                    .iter()
                    .map(|(k, v)| format!("{}: {}", py_bytes_repr(k.as_bytes()), py_bytes_repr(v)))
                    .collect();
                format!("{{{}}}", items.join(", ")).into_bytes()
            }
            (b'd' | b'i' | b'u', _) => {
                return Err(fmt_type_error(format!(
                    "%{} format: a real number is required, not {type_name}",
                    char::from(conv)
                )));
            }
            (b'x' | b'X' | b'o', _) => {
                return Err(fmt_type_error(format!(
                    "%{} format: an integer is required, not {type_name}",
                    char::from(conv)
                )));
            }
            (b'e' | b'E' | b'f' | b'F' | b'g' | b'G', _) => {
                return Err(fmt_type_error(format!(
                    "float argument required, not {type_name}"
                )));
            }
            (b'c', FmtArg::Bytes(b)) if b.len() == 1 => b.to_vec(),
            (b'c', FmtArg::Bytes(_)) => {
                return Err(fmt_type_error(format!(
                    "%c requires an integer in range(256) or a single byte, not a bytes object of length {len}"
                )));
            }
            (b'c', FmtArg::Mapping) => {
                return Err(fmt_type_error(
                    "%c requires an integer in range(256) or a single byte, not dict",
                ));
            }
            // `PyErr_Format(..., "%c", (char)c)`: a negative signed char is rejected by `PyUnicode_FromFormat`. A byte
            // read through `Py_CHARMASK` (after digits) falls to the `ValueError` below with the Latin-1 character.
            (c, _) if c >= 0x80 && !masked => {
                return Err(FrappeError::new(
                    ExcType::OverflowError,
                    "character argument not in range(0x110000)",
                ));
            }
            (c, _) => {
                return Err(fmt_value_error(format!(
                    "unsupported format character '{}' (0x{c:x}) at index {conv_at}",
                    char::from(c)
                )));
            }
        };
        if let Some(p) = prec {
            text.truncate(p);
        }
        // `alloc = max(width, len)`, then `_PyBytesWriter_Prepare`: above `PY_SSIZE_T_MAX - pos` always
        // `PyErr_NoMemory`, and an allocation of [`MOGRIFY_ALLOC_LIMIT`] fails on the oracle host (review finding
        // L1e-33).
        let piece = u64::try_from(width.max(text.len())).unwrap_or(u64::MAX);
        let room = u64::try_from(i64::MAX)
            .unwrap_or(u64::MAX)
            .saturating_sub(total);
        if piece > room || total.saturating_add(piece) >= MOGRIFY_ALLOC_LIMIT {
            return Err(FrappeError::new(ExcType::MemoryError, ""));
        }
        total += piece;
        let pad = width.saturating_sub(text.len());
        let mut push = |bytes: &mut dyn Iterator<Item = u8>| {
            let room = cap.saturating_sub(out.len());
            out.extend(bytes.take(room));
        };
        if ljust {
            push(&mut text.iter().copied());
            push(&mut std::iter::repeat_n(b' ', pad));
        } else {
            push(&mut std::iter::repeat_n(b' ', pad));
            push(&mut text.iter().copied());
        }
    }
    if mark >= fmt.len() && mapped.is_none() {
        mapped = Some(out.len());
    }
    Ok(Mogrified {
        text: String::from_utf8_lossy(&out).into_owned(),
        mark: mapped,
        len: total,
    })
}

/// The values of upstream statement `stmt` as MySQLdb and MariaDB experience them, without composing SQL that is
/// executed (FR-DB-4, NFR-1): Karat still binds the values, and only the error message text is built from literals.
///
/// Upstream order: `cursor.execute` -> `tuple(map(db.literal, args))` (a dict anywhere ->
/// `TypeError: dict can not be used as parameter`), then MariaDB parses the text of `query % args` (`()` -> 1064
/// `ProgrammingError` with the log `Syntax error in query`), then resolves the expressions (`(a,b)` -> 1241
/// `OperationalError: Operand should contain 1 column(s)`). If it passes, a one-element list equals its value
/// (`(5)` = `5`) and is flattened; later data errors (1048, 1366, 1406, ...) come from the server as usual.
pub(crate) fn mysqldb_args(
    stmt: &Upstream<'_>,
    args: &[Value],
    log: &mut Vec<String>,
) -> FrappeResult<Vec<Value>> {
    let py: Vec<PyArg> = args.iter().map(py_arg).collect();
    if !py.iter().any(has_list) && !py.iter().any(|a| matches!(a, PyArg::Dict(_))) {
        return Ok(args.to_vec());
    }
    if let Some(err) = py.iter().find_map(literal_fail) {
        return Err(err);
    }
    if py.iter().any(has_empty_list) {
        let template = stmt.template();
        let mut sql = String::with_capacity(template.len() + 64);
        let mut err_at = None;
        let mut pieces = template.split("%s");
        if let Some(first) = pieces.next() {
            sql.push_str(first);
        }
        for (piece, arg) in pieces.zip(&py) {
            push_literal(&mut sql, arg, &mut err_at);
            sql.push_str(piece);
        }
        if let Some(at) = err_at {
            log.push(syntax_error_log(&template, &stmt.args_repr(&py)));
            return Err(parse_error(&sql, at));
        }
    }
    if py.iter().any(has_row_constructor) {
        return Err(mysqldb_error(1241, "Operand should contain 1 column(s)"));
    }
    Ok(args.iter().map(flatten).collect())
}

/// `get_valid_dict(convert_dates_to_str=True, ignore_nulls=doctype in DOCTYPES_FOR_DOCTYPE, ignore_virtual=True)`.
fn db_values(doc: &Document, meta: &DocMeta) -> FrappeResult<IndexMap<String, Value>> {
    get_valid_dict(
        doc,
        meta,
        ValidDict {
            convert_dates_to_str: true,
            ignore_nulls: karat_core::meta::DOCTYPES_FOR_DOCTYPE.contains(&meta.name.as_str()),
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )
}

/// [`db_values`] for INSERT after [`mysqldb_args`] (a one-element list is flattened, other lists/dicts are rejected
/// like upstream).
fn checked_insert_values(
    doc: &Document,
    meta: &DocMeta,
    log: &mut Vec<String>,
) -> FrappeResult<IndexMap<String, Value>> {
    let values = db_values(doc, meta)?;
    let columns: Vec<&str> = values.keys().map(String::as_str).collect();
    let args: Vec<Value> = values.values().cloned().collect();
    let stmt = Upstream::Insert {
        doctype: &meta.name,
        columns: &columns,
    };
    let checked = mysqldb_args(&stmt, &args, log)?;
    Ok(values.keys().cloned().zip(checked).collect())
}

/// MariaDB server error `(errno, message)` (`e.args`), None for other errors.
fn server_error(e: &karat_db::DbError) -> Option<(u16, String)> {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| (m.number(), m.message().to_owned())),
        _ => None,
    }
}

/// Classification of write errors, `frappe.db.is_*` (`database/mariadb/mysqlclient.py` 79–104).
#[derive(Debug, Clone, PartialEq, Eq)]
enum WriteError {
    /// `is_primary_key_violation`: 1062 (`IntegrityError`) and `PRIMARY` in the message.
    PrimaryKey(String),
    /// `is_unique_key_violation`: 1062 and `Duplicate` in the message.
    UniqueKey(String),
    /// `is_data_too_long`: 1406.
    DataTooLong(String),
    Other,
}

fn classify(errno: u16, message: &str) -> WriteError {
    match errno {
        1062 if message.contains("PRIMARY") => WriteError::PrimaryKey(message.to_owned()),
        1062 if message.contains("Duplicate") => WriteError::UniqueKey(message.to_owned()),
        1406 => WriteError::DataTooLong(message.to_owned()),
        _ => WriteError::Other,
    }
}

/// `INSERT INTO `tab<dt>` (<columns>) VALUES (...)` from `get_valid_dict`.
fn insert_sql(
    meta: &DocMeta,
    values: &IndexMap<String, Value>,
) -> FrappeResult<(String, Vec<Value>)> {
    let mut stmt = Query::insert();
    stmt.into_table(Alias::new(karat_db::table_name(&meta.name)))
        .columns(values.keys().map(|k| Alias::new(k.as_str())));
    let exprs = values
        .values()
        .map(|v| to_sea(v).map(Expr::val))
        .collect::<FrappeResult<Vec<_>>>()?;
    stmt.values(exprs).map_err(FrappeError::internal)?;
    Ok(karat_db::qb::build(&stmt)?)
}

/// `self.name` as a Python object for the exception argument.
fn name_arg(name: Option<&Value>) -> PyArg {
    match name {
        None | Some(Value::Null | Value::Json(Json::Null)) => PyArg::None,
        Some(Value::Int(i)) => PyArg::Int(i128::from(*i)),
        Some(Value::Json(j)) => PyArg::from_json(j),
        Some(other) => PyArg::from(pyval::cstr(other)),
    }
}

/// `str(Exc(self.doctype, self.name, e))` for `DuplicateEntryError`/`UniqueValidationError`: the tuple repr with
/// `IntegrityError(errno, message)` (M3-D9).
fn exc_args(doc: &Document, errno: u16, message: &str) -> String {
    py_repr_args(&[
        PyArg::from(doc.doctype.as_str()),
        name_arg(doc.get("name")),
        PyArg::exc("IntegrityError", [PyArg::from(errno), PyArg::from(message)]),
    ])
}

/// `frappe.bold(x)` = `<strong>{x}</strong>` with Python's `str(x)`.
fn bold_value(v: Option<&Value>) -> String {
    let text = match v {
        None | Some(Value::Null | Value::Json(Json::Null)) => "None".to_owned(),
        Some(other) => pyval::cstr(other),
    };
    format!("<strong>{text}</strong>")
}

/// `get_label_from_fieldname(fieldname)`: `df.label` when the field exists and the label is truthy, otherwise None.
fn label_from_fieldname(meta: &DocMeta, fieldname: &str) -> Option<String> {
    meta.get_field(fieldname)
        .and_then(|df| df.get_str("label"))
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
}

/// `show_unique_validation_message(e)` (document.py 2973–2990): key name from `str(e).split("'")[-2]`, column from
/// `SHOW INDEX` (`get_field_name_by_key_name`; no row -> the `IndexError` is swallowed), plain msgprint
/// `"{label or fieldname} must be unique"`, then `UniqueValidationError(doctype, name, e)`.
async fn show_unique_validation_message(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    errno: u16,
    message: &str,
) -> FrappeError {
    let text = format!("({errno}, {})", karat_core::pystr::repr_str(message));
    let parts: Vec<&str> = text.split('\'').collect();
    let Some(key_name) = parts.len().checked_sub(2).and_then(|i| parts.get(i)) else {
        return FrappeError::new(ExcType::IndexError, "list index out of range");
    };
    let mut fieldname = (*key_name).to_owned();
    let query = format!(
        "SHOW INDEX FROM {} WHERE key_name=? AND Non_unique=0",
        karat_db::quote_ident(&karat_db::table_name(&meta.name))
    );
    match karat_db::sql(&mut ctx.db, &query, &[Value::from(fieldname.as_str())]).await {
        Ok(rows) => {
            if let Some(row) = rows.first() {
                // `[0].get("Column_name")`.
                fieldname = row
                    .get("Column_name")
                    .map(pyval::cstr)
                    .unwrap_or_else(|| "None".to_owned());
            }
        }
        Err(e) => return e.into(),
    }
    let label = label_from_fieldname(meta, &fieldname);
    if let Err(e) = ctx.msgprint(MsgPrint::new(format!(
        "{} must be unique",
        label.as_deref().unwrap_or(&fieldname)
    ))) {
        return e;
    }
    FrappeError::new(
        ExcType::UniqueValidationError,
        exc_args(doc, errno, message),
    )
}

/// `db_insert()` (document.py 2830–2918) without `ignore_if_duplicate`.
pub async fn db_insert(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    db_insert_opts(ctx, doc, meta, false).await
}

/// `db_insert(ignore_if_duplicate)`: empty name -> `naming.set_new_name`; empty `creation` -> `creation`,
/// `modified`, `owner`, `modified_by` are filled; INSERT `get_valid_dict`. PK collision: autoname `hash` (exactly)
/// -> `_handle_hash_conflict` (new name, the 5th attempt raises the original `IntegrityError`); others -> red
/// msgprint "Duplicate Name" without `raise_exception`, then `DuplicateEntryError` 409 (unless
/// `ignore_if_duplicate`). Another unique key -> `UniqueValidationError` 417. Other errors (including 1406
/// `DataError`) are raised as is.
pub async fn db_insert_opts(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
    ignore_if_duplicate: bool,
) -> FrappeResult<()> {
    let is_hash = meta.get_str("autoname") == Some("hash");
    let mut retry_count = 0;
    loop {
        if !doc.get("name").is_some_and(pyval::truthy) {
            crate::naming::set_new_name(ctx, doc, meta).await?;
        }
        if !doc.get("creation").is_some_and(pyval::truthy) {
            let now = crate::defaults::now_str(ctx)?;
            doc.set("creation", Value::Str(now.clone()));
            doc.set("modified", Value::Str(now));
            doc.set("owner", Value::from(ctx.user.as_str()));
            doc.set("modified_by", Value::from(ctx.user.as_str()));
        }
        let values = checked_insert_values(doc, meta, &mut ctx.debug_log)?;
        let (sql, params) = insert_sql(meta, &values)?;
        let err = match karat_db::execute(&mut ctx.db, &sql, &params).await {
            Ok(_) => break,
            Err(e) => e,
        };
        let Some((errno, message)) = server_error(&err) else {
            return Err(err.into());
        };
        match classify(errno, &message) {
            WriteError::PrimaryKey(_) if is_hash => {
                retry_count += 1;
                if retry_count >= 5 {
                    return Err(err.into());
                }
                doc.set("name", Value::Null);
            }
            WriteError::PrimaryKey(_) if ignore_if_duplicate => break,
            WriteError::PrimaryKey(_) => {
                ctx.msgprint(
                    MsgPrint::new(format!(
                        "{} {} already exists",
                        doc.doctype,
                        bold_value(doc.get("name"))
                    ))
                    .title("Duplicate Name")
                    .indicator("red"),
                )?;
                return Err(FrappeError::new(
                    ExcType::DuplicateEntryError,
                    exc_args(doc, errno, &message),
                ));
            }
            WriteError::UniqueKey(_) => {
                return Err(show_unique_validation_message(ctx, doc, meta, errno, &message).await);
            }
            WriteError::DataTooLong(_) | WriteError::Other => return Err(err.into()),
        }
    }
    doc.set("__islocal", Value::Json(Json::Bool(false)));
    Ok(())
}

/// `re.search(r"column\s+'([^']+)'", e.args[1])` on the 1406 message.
static TOO_LONG_COLUMN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"column\s+'([^']+)'").ok());

fn too_long_column(message: &str) -> Option<&str> {
    TOO_LONG_COLUMN
        .as_ref()?
        .captures(message)?
        .get(1)
        .map(|m| m.as_str())
}

/// `UPDATE tab<dt> SET <all valid columns except name> WHERE name=%s [AND <column>=%s ...]`. Columns from
/// `get_valid_dict` (see [`db_values`]); `name` is bound as `cstr(name)`, then the extra filters in order. The
/// values are checked by [`mysqldb_args`] with the upstream statement (`WHERE `name`=%s` only; the extra DEV-25
/// filters exist only in Karat's statement), so the list/dict error messages equal upstream.
pub(crate) fn update_sql(
    doc: &Document,
    meta: &DocMeta,
    extra: &[(&str, Value)],
    log: &mut Vec<String>,
) -> FrappeResult<(String, Vec<Value>)> {
    let mut values = db_values(doc, meta)?;
    let name = values
        .shift_remove("name")
        .map(|v| pyval::cstr(&v))
        .unwrap_or_default();
    let columns: Vec<&str> = values.keys().map(String::as_str).collect();
    let mut args: Vec<Value> = values.values().cloned().collect();
    args.push(Value::Str(name.clone()));
    let upstream = Upstream::Update {
        doctype: &meta.name,
        columns: &columns,
    };
    let checked = mysqldb_args(&upstream, &args, log)?;
    let mut stmt = Query::update();
    stmt.table(Alias::new(karat_db::table_name(&meta.name)));
    for (k, v) in values.keys().zip(&checked) {
        stmt.value(Alias::new(k.as_str()), Expr::val(to_sea(v)?));
    }
    stmt.and_where(Expr::col(Alias::new("name")).eq(name));
    for (col, v) in extra {
        stmt.and_where(Expr::col(Alias::new(*col)).eq(Expr::val(to_sea(v)?)));
    }
    Ok(karat_db::qb::build(&stmt)?)
}

/// `db_update()` (document.py 2920–2963): all valid columns except `name`, `WHERE name=%s`. The caller handles
/// the `__islocal`/no-name branch (`db_insert`). 1406 with a recognised column -> `frappe.throw` "Value Too Long"
/// 417; unique -> `UniqueValidationError` 417; others are raised as is.
pub async fn db_update(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    db_update_filtered(ctx, doc, meta, &[]).await
}

/// [`db_update`] with extra filters in `WHERE` (`AND <column> = ?`, in `extra` order). Used by the DEV-25 UPDATE of
/// child rows (`parent`, `parenttype`, `parentfield`): a row that does not match is not changed and is not an error
/// (upstream does not check `rowcount` either); write errors of a matching row are built the same way as in
/// `db_update`.
pub async fn db_update_filtered(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    extra: &[(&str, Value)],
) -> FrappeResult<()> {
    let (sql, params) = update_sql(doc, meta, extra, &mut ctx.debug_log)?;
    let err = match karat_db::execute(&mut ctx.db, &sql, &params).await {
        Ok(_) => return Ok(()),
        Err(e) => e,
    };
    let Some((errno, message)) = server_error(&err) else {
        return Err(err.into());
    };
    match classify(errno, &message) {
        WriteError::DataTooLong(_) => {
            if let Some(column) = too_long_column(&message) {
                let label = label_from_fieldname(meta, column);
                let label = bold_value(label.map(Value::Str).as_ref());
                let doctype = format!("<strong>{}</strong>", doc.doctype);
                return Err(ctx.throw_with(
                    MsgPrint::new(format!(
                        "The value of the field {label} is too long in the {doctype} document. To resolve this issue, please reduce the value length or change the {label} field Type to Long Text using customize form, and then try again."
                    ))
                    .raise(ExcType::ValidationError)
                    .indicator("red")
                    .title("Value Too Long"),
                ));
            }
            Err(err.into())
        }
        WriteError::UniqueKey(_) => {
            Err(show_unique_validation_message(ctx, doc, meta, errno, &message).await)
        }
        WriteError::PrimaryKey(_) | WriteError::Other => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_columns_in_valid_fields_order() {
        let meta = crate::tests::kt_simple_meta();
        let mut doc = Document::new("KT Simple");
        doc.set("name", Value::from("abc"));
        doc.set("qty", Value::from("3"));
        doc.set("__islocal", Value::Int(1));
        let values = db_values(&doc, &meta).unwrap();
        let mut stmt = Query::insert();
        stmt.into_table(Alias::new("tabKT Simple"))
            .columns(values.keys().map(|k| Alias::new(k.as_str())));
        stmt.values(values.values().map(|v| Expr::val(to_sea(v).unwrap())))
            .unwrap();
        let (sql, params) = karat_db::qb::build(&stmt).unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `tabKT Simple` (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `title`, `qty`, `rate`, `amount`, `status`, `posting_date`, `user`, `notes`, `secret_note`) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
        );
        assert_eq!(params[0], Value::from("abc"));
        assert_eq!(params[8], Value::Int(3));
        assert_eq!(params[9], Value::Float(0.0));
        assert_eq!(params[1], Value::Null);
    }

    /// `is_primary_key_violation`/`is_unique_key_violation`/`is_data_too_long` (mysqlclient.py 79-104).
    #[test]
    fn write_error_classification() {
        let pk = "Duplicate entry 'tree-a' for key 'PRIMARY'";
        assert_eq!(classify(1062, pk), WriteError::PrimaryKey(pk.into()));
        let uq = "Duplicate entry 'KT Parent 01' for key 'title'";
        assert_eq!(classify(1062, uq), WriteError::UniqueKey(uq.into()));
        assert_eq!(classify(1062, "lain"), WriteError::Other);
        let long = "Data too long for column 'summary' at row 1";
        assert_eq!(classify(1406, long), WriteError::DataTooLong(long.into()));
        assert_eq!(
            classify(1048, "Column 'x' cannot be null"),
            WriteError::Other
        );
        assert_eq!(too_long_column(long), Some("summary"));
        assert_eq!(
            too_long_column("Data too long for column  'a b' at row 1"),
            Some("a b")
        );
        assert_eq!(too_long_column("columnx 'a' column 'b'"), Some("b"));
        assert_eq!(too_long_column("Data too long"), None);
    }

    /// M3-D9 / gaps V5: `str(DuplicateEntryError(doctype, name, e))`.
    #[test]
    fn exception_argument_repr() {
        let mut doc = Document::new("KT Submittable");
        doc.set("name", Value::from("KTS-00008-1"));
        assert_eq!(
            exc_args(
                &doc,
                1062,
                "Duplicate entry 'KTS-00008-1' for key 'PRIMARY'"
            ),
            "('KT Submittable', 'KTS-00008-1', IntegrityError(1062, \"Duplicate entry 'KTS-00008-1' for key 'PRIMARY'\"))"
        );
        doc.set("name", Value::Int(7));
        assert_eq!(
            exc_args(&doc, 1062, "Duplicate entry '7' for key 'PRIMARY'"),
            "('KT Submittable', 7, IntegrityError(1062, \"Duplicate entry '7' for key 'PRIMARY'\"))"
        );
        doc.set("name", Value::Null);
        assert!(exc_args(&doc, 1062, "x").starts_with("('KT Submittable', None, "));
        assert_eq!(bold_value(Some(&Value::from("a"))), "<strong>a</strong>");
        assert_eq!(bold_value(None), "<strong>None</strong>");
    }

    /// `db_update` = `WHERE name`; `db_update_filtered` adds filters in order (same shape as the DEV-25 UPDATE
    /// in `child.rs:update_sql`).
    #[test]
    fn update_with_filter() {
        let meta = crate::tests::kt_simple_meta();
        let mut doc = Document::new("KT Simple");
        doc.set("name", Value::from("abc"));
        doc.set("title", Value::from("t"));
        let (sql, params) = update_sql(&doc, &meta, &[], &mut Vec::new()).unwrap();
        assert!(sql.starts_with("UPDATE `tabKT Simple` SET `owner` = ?, "));
        assert!(sql.ends_with("`secret_note` = ? WHERE `name` = ?"));
        assert_eq!(params.last(), Some(&Value::from("abc")));
        let n = params.len();
        let (sql, params) = update_sql(
            &doc,
            &meta,
            &[
                ("parent", Value::from("p")),
                ("parenttype", Value::from("KT Parent")),
                ("parentfield", Value::from("items")),
            ],
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sql.ends_with(
            "WHERE `name` = ? AND `parent` = ? AND `parenttype` = ? AND `parentfield` = ?"
        ));
        assert_eq!(params.len(), n + 3);
        assert_eq!(
            &params[n - 1..],
            &[
                Value::from("abc"),
                Value::from("p"),
                Value::from("KT Parent"),
                Value::from("items")
            ]
        );
    }

    #[test]
    fn bool_becomes_int() {
        let v = to_sea(&Value::Json(Json::Bool(true))).unwrap();
        assert_eq!(v, sea_query::Value::Bool(Some(true)));
        assert!(to_sea(&Value::Json(serde_json::json!([1]))).is_err());
    }

    /// L1e-01/L1d-02: Python int 2^63..2^64-1 is bound as BIGINT UNSIGNED (all digits, `Connection.literal(int)`), not
    /// DOUBLE; above u64 it is already a float from parsing.
    #[test]
    fn u64_becomes_bigint_unsigned() {
        let v = to_sea(&Value::Json(serde_json::json!(
            18_446_744_073_709_551_615_u64
        )))
        .unwrap();
        assert_eq!(v, sea_query::Value::BigUnsigned(Some(u64::MAX)));
        let v = to_sea(&Value::Json(serde_json::json!(-5))).unwrap();
        assert_eq!(v, sea_query::Value::BigInt(Some(-5)));
        let v = to_sea(&Value::Json(serde_json::json!(1.5))).unwrap();
        assert_eq!(v, sea_query::Value::Double(Some(1.5)));
    }

    /// `db_insert` columns of KT Simple (`get_valid_fields` order), as in the oracle log K13.
    const KT_SIMPLE_COLUMNS: &[&str] = &[
        "name",
        "owner",
        "creation",
        "modified",
        "modified_by",
        "docstatus",
        "idx",
        "title",
        "qty",
        "rate",
        "amount",
        "status",
        "posting_date",
        "user",
        "notes",
        "secret_note",
    ];

    /// `db_insert` arguments of a new KT Simple with a given `idx` and `notes` (oracle probe `research-s17-*`).
    fn kt_simple_args(title: &str, idx: Json, notes: Option<&str>) -> Vec<Value> {
        let ts = Value::from("2026-12-08 19:09:37.870679");
        vec![
            Value::from("0oihg0e02a"),
            Value::from("Administrator"),
            ts.clone(),
            ts,
            Value::from("Administrator"),
            Value::Int(0),
            Value::Json(idx),
            Value::from(title),
            Value::Int(0),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::from("Open"),
            Value::Null,
            Value::Null,
            notes.map_or(Value::Null, Value::from),
            Value::Null,
        ]
    }

    fn insert_stmt() -> Upstream<'static> {
        Upstream::Insert {
            doctype: "KT Simple",
            columns: KT_SIMPLE_COLUMNS,
        }
    }

    /// `str(e)` of 1064 with the text `near` (before `repr`) and the line number.
    fn syntax_message(near: &str, line: usize) -> String {
        mysqldb_error(
            1064,
            &format!(
                "You have an error in your SQL syntax; check the manual that corresponds to your MariaDB server version for the right syntax to use near '{near}' at line {line}"
            ),
        )
        .message
    }

    #[test]
    fn mysqldb_args_empty_list_1064_and_log() {
        let mut log = Vec::new();
        let args = kt_simple_args("research-s17-s-2", serde_json::json!([]), None);
        let e = mysqldb_args(&insert_stmt(), &args, &mut log).unwrap_err();
        assert_eq!(e.exc, ExcType::ProgrammingError);
        assert_eq!(
            e.message,
            "(1064, \"You have an error in your SQL syntax; check the manual that corresponds to your MariaDB server version for the right syntax to use near '), 'research-s17-s-2', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, NULL, NULL)' at line 2\")"
        );
        assert_eq!(
            log,
            [
                "Syntax error in query:\nINSERT INTO `tabKT Simple` (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `title`, `qty`, `rate`, `amount`, `status`, `posting_date`, `user`, `notes`, `secret_note`)\n\t\t\t\t\tVALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s) ['0oihg0e02a', 'Administrator', '2026-12-08 19:09:37.870679', '2026-12-08 19:09:37.870679', 'Administrator', 0, [], 'research-s17-s-2', 0, 0.0, 0.0, 'Open', None, None, None, None]"
            ]
        );
        // `[[]]` -> `(())`: error token at the inner `)`.
        let args = kt_simple_args("research-s17-s-3", serde_json::json!([[]]), None);
        let e = mysqldb_args(&insert_stmt(), &args, &mut Vec::new()).unwrap_err();
        assert_eq!(
            e.message,
            syntax_message(
                ")), 'research-s17-s-3', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, NULL, NULL)",
                2
            )
        );
    }

    #[test]
    fn mysqldb_args_near_text_like_mariadb() {
        // Observed in the oracle (savedocs KT Simple `idx: []`, MariaDB 11.8.9): non-BMP -> `?`, cut at 77 bytes +
        // `...` before controls are written as `\HHHH`; MySQLdb escapes are visible too.
        let cases: &[(&str, String, &str)] = &[
            (
                "research-s17-n-2",
                format!("{}{}", "a".repeat(15), "\u{1F600}".repeat(5)),
                "), 'research-s17-n-2', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, 'aaaaaaaaaaaaaaa?...",
            ),
            (
                "research-s17-n-4",
                "a\u{7f}b\u{85}c\u{1b}d\te f\u{fffd}g".to_owned(),
                "), 'research-s17-n-4', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, 'a\\007Fb\\0085c\\001Bd\te f\u{fffd}g...",
            ),
            (
                "research-s17-n-5",
                format!("{}{}", "a".repeat(16), "\u{1}".repeat(10)),
                "), 'research-s17-n-5', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, 'aaaaaaaaaaaaaaaa...",
            ),
            (
                "research-s17-n-7",
                "a\"b'c\\d\ne\rf\u{1a}\0g".repeat(3),
                "), 'research-s17-n-7', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, 'a\\\"b\\'c\\\\d\\ne\\rf...",
            ),
            (
                "research-s17-n-8",
                "x\ny\nz".to_owned(),
                "), 'research-s17-n-8', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, 'x\\ny\\nz', NULL)",
            ),
            (
                "research-s17-n-10",
                format!("{}{}", "\u{e9}".repeat(30), "abc".repeat(10)),
                "), 'research-s17-n-10', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, '\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}...",
            ),
        ];
        for (title, notes, want) in cases {
            let args = kt_simple_args(title, serde_json::json!([]), Some(notes));
            let e = mysqldb_args(&insert_stmt(), &args, &mut Vec::new()).unwrap_err();
            assert_eq!(e.message, syntax_message(want, 2), "{title}");
        }
    }

    #[test]
    fn mysqldb_args_error_order() {
        let stmt = insert_stmt();
        let run = |idx: Json, notes: Json| {
            let mut args = kt_simple_args("t", idx, None);
            args[14] = Value::Json(notes);
            mysqldb_args(&stmt, &args, &mut Vec::new())
        };
        // `literal()` (dict -> TypeError) comes before parse (1064) and resolve (1241).
        let e = run(serde_json::json!([]), serde_json::json!({"a": 1})).unwrap_err();
        assert_eq!(
            e.exception_line(),
            "TypeError: dict can not be used as parameter"
        );
        let e = run(serde_json::json!([{"k": 1}]), Json::Null).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        // 1064 comes before 1241.
        let e = run(serde_json::json!([[], 1]), Json::Null).unwrap_err();
        assert_eq!(e.exc, ExcType::ProgrammingError);
        let e = run(serde_json::json!([1, 2]), Json::Null).unwrap_err();
        assert_eq!(
            e.exception_line(),
            "MySQLdb.OperationalError: (1241, 'Operand should contain 1 column(s)')"
        );
        let e = run(serde_json::json!([[1, 2]]), Json::Null).unwrap_err();
        assert_eq!(e.exc, ExcType::OperationalError);
        // `Float2Str` comes before parse.
        let mut args = kt_simple_args("t", serde_json::json!([]), None);
        args[9] = Value::Float(f64::INFINITY);
        let e = mysqldb_args(&stmt, &args, &mut Vec::new()).unwrap_err();
        assert_eq!(
            e.exception_line(),
            "MySQLdb.ProgrammingError: inf can not be used with MySQL"
        );
    }

    #[test]
    fn mysqldb_args_single_element_list_is_flattened() {
        let stmt = insert_stmt();
        for (idx, want) in [
            (serde_json::json!([5]), Value::Json(serde_json::json!(5))),
            (serde_json::json!([[7]]), Value::Json(serde_json::json!(7))),
            (
                serde_json::json!(["a"]),
                Value::Json(serde_json::json!("a")),
            ),
            (serde_json::json!([null]), Value::Json(Json::Null)),
            (serde_json::json!([true]), Value::Json(Json::Bool(true))),
        ] {
            let args = kt_simple_args("t", idx, None);
            let out = mysqldb_args(&stmt, &args, &mut Vec::new()).unwrap();
            assert_eq!(out[6], want);
            assert_eq!(out[7], Value::from("t"));
        }
        // Without list/dict: the arguments are not touched.
        let args = kt_simple_args("t", serde_json::json!(3), None);
        assert_eq!(mysqldb_args(&stmt, &args, &mut Vec::new()).unwrap(), args);
    }

    #[test]
    fn mysqldb_args_single_tuple() {
        // `update_single`: tuple arguments, tuple repr in the log (oracle bench console, rolled back).
        let mut log = Vec::new();
        let args = [
            Value::from("KT Single"),
            Value::from("idx"),
            Value::Json(serde_json::json!([[]])),
        ];
        let e = mysqldb_args(&Upstream::Single, &args, &mut log).unwrap_err();
        assert_eq!(e.message, syntax_message(")))", 2));
        assert_eq!(
            log,
            [
                "Syntax error in query:\ninsert into `tabSingles` (doctype, field, value)\n\t\t\t\t\tvalues (%s, %s, %s) ('KT Single', 'idx', [[]])"
            ]
        );
    }

    #[test]
    fn repr_bytes_python() {
        assert_eq!(py_bytes_repr(b"abc"), "b'abc'");
        assert_eq!(py_bytes_repr(br"'v\'w'"), r#"b"'v\\'w'""#);
        assert_eq!(
            py_bytes_repr("'\u{e9}\\\"'".as_bytes()),
            r#"b'\'\xc3\xa9\\"\''"#
        );
        assert_eq!(py_bytes_repr(b"\t\n\r\x00\x7f"), r"b'\t\n\r\x00\x7f'");
    }

    /// `bytes % mapping` of CPython 3.14.8 (oracle) with m = {b'p': b"'v\\'w'", b'e': b"'\xc3\xa9\\\"'"}.
    #[test]
    fn mogrify_like_cpython() {
        let args = vec![
            ("p".to_owned(), br"'v\'w'".to_vec()),
            ("e".to_owned(), "'\u{e9}\\\"'".as_bytes().to_vec()),
        ];
        let ok = |q: &str| mogrify_named(q, &args, usize::MAX).unwrap().text;
        let err = |q: &str| {
            mogrify_named(q, &args, usize::MAX)
                .unwrap_err()
                .exception_line()
        };
        assert_eq!(ok("%(p)s"), r"'v\'w'");
        assert_eq!(ok("%(p)r"), r#"b"'v\\'w'""#);
        assert_eq!(ok("%(p)a"), r#"b"'v\\'w'""#);
        assert_eq!(ok("%(e)r"), r#"b'\'\xc3\xa9\\"\''"#);
        assert_eq!(ok("%(p)10s|"), r"    'v\'w'|");
        assert_eq!(ok("%(p)-10s|"), r"'v\'w'    |");
        assert_eq!(ok("%(p).2s|"), "'v|");
        assert_eq!(ok("%(p).2r|"), "b\"|");
        assert_eq!(ok("%(p)ls"), r"'v\'w'");
        assert_eq!(ok("%(p)Ls"), r"'v\'w'");
        assert_eq!(ok("%%"), "%");
        assert_eq!(ok("%(p)#s"), r"'v\'w'");
        assert_eq!(ok("%(p)010s|"), r"    'v\'w'|");
        assert_eq!(ok("%(p)-+ #010.3s|"), "'v\\       |");
        assert_eq!(ok("%(p).s|"), "|");
        assert_eq!(ok("%(p)10.r|"), "          |");
        assert_eq!(ok("%(p)-0 5s|"), r"'v\'w'|");
        assert_eq!(ok("%(p)s %(p)s"), r"'v\'w' 'v\'w'");
        let pe = "MySQLdb.ProgrammingError: ";
        let cases: &[(&str, &str)] = &[
            ("%(p)d", "%d format: a real number is required, not bytes"),
            ("%(p)u", "%u format: a real number is required, not bytes"),
            ("%(p)X", "%X format: an integer is required, not bytes"),
            ("%(p)g", "float argument required, not bytes"),
            (
                "%(p)c",
                "%c requires an integer in range(256) or a single byte, not a bytes object of length 6",
            ),
            ("%(p)*s", "* wants int"),
            ("%(p).*s", "* wants int"),
            (
                "%s",
                "%b requires a bytes-like object, or an object that implements __bytes__, not 'dict'",
            ),
            // After `%(key)` the mapping argument is used up.
            ("%(p)s %s", "not enough arguments for format string"),
            ("%(p)s %'", "not enough arguments for format string"),
            ("%(p)s %*s", "not enough arguments for format string"),
            ("%(p)s %-%", "not enough arguments for format string"),
            ("%(p)s %10'", "not enough arguments for format string"),
            ("%(p)s %(p)*s", "* wants int"),
        ];
        for (q, want) in cases {
            assert_eq!(err(q), format!("{pe}{want}"), "{q}");
        }
        let cases: &[(&str, &str)] = &[
            (
                "%(p)'",
                "ValueError: unsupported format character ''' (0x27) at index 4",
            ),
            (
                "%'",
                "ValueError: unsupported format character ''' (0x27) at index 1",
            ),
            (
                "%(p)\u{0}",
                "ValueError: unsupported format character '\u{0}' (0x0) at index 4",
            ),
            (
                "%(p)\u{7f}",
                "ValueError: unsupported format character '\u{7f}' (0x7f) at index 4",
            ),
            (
                "%(p)%",
                "ValueError: unsupported format character '%' (0x25) at index 4",
            ),
            (
                "%(p)ll",
                "ValueError: unsupported format character 'l' (0x6c) at index 5",
            ),
            (
                "%(p)s %(p)'",
                "ValueError: unsupported format character ''' (0x27) at index 10",
            ),
            (
                "%(p)\u{e9}",
                "OverflowError: character argument not in range(0x110000)",
            ),
            ("%(p", "ValueError: incomplete format key"),
            ("%(p)", "ValueError: incomplete format"),
            ("%(p)l", "ValueError: incomplete format"),
            ("x%", "ValueError: incomplete format"),
            ("%(p)s %", "ValueError: incomplete format"),
            ("%(p)s %-+ #0", "ValueError: incomplete format"),
            ("%(p)s %.5", "ValueError: incomplete format"),
            ("%(q)s", "KeyError: b'q'"),
            ("%(a(b)c)s", "KeyError: b'a(b)c'"),
            ("%(p)99999999999999999999s", "ValueError: width too big"),
            ("%(p)s %99999999999999999999s", "ValueError: width too big"),
            ("%(p)s %.99999999999999999999s", "ValueError: prec too big"),
            // Review finding L1e-32: precision has type int (INT_MAX), width Py_ssize_t.
            ("%(p).2147483648s", "ValueError: prec too big"),
            ("%(p)s %.2147483648s", "ValueError: prec too big"),
            ("%(p).9223372036854775807s", "ValueError: prec too big"),
            ("%(p)9223372036854775808s", "ValueError: width too big"),
            // Review finding L1e-31: a byte >= 0x80 after width/precision digits is read with `Py_CHARMASK`.
            (
                "%(p)5\u{e9}",
                "ValueError: unsupported format character '\u{c3}' (0xc3) at index 5",
            ),
            (
                "%(p).5\u{e9}",
                "ValueError: unsupported format character '\u{c3}' (0xc3) at index 6",
            ),
            (
                "%(p)05\u{e9}",
                "ValueError: unsupported format character '\u{c3}' (0xc3) at index 6",
            ),
            (
                "%(p)10.5\u{e9}",
                "ValueError: unsupported format character '\u{c3}' (0xc3) at index 8",
            ),
            (
                "%(p)5.\u{e9}",
                "OverflowError: character argument not in range(0x110000)",
            ),
            (
                "%(p)5l\u{e9}",
                "OverflowError: character argument not in range(0x110000)",
            ),
            (
                "%(p)-\u{e9}",
                "OverflowError: character argument not in range(0x110000)",
            ),
            (
                "%(p).\u{e9}",
                "OverflowError: character argument not in range(0x110000)",
            ),
        ];
        for (q, want) in cases {
            assert_eq!(err(q), *want, "{q}");
        }
        // `mark` is mapped to a position in the output; giant padding is not built.
        assert_eq!(ok("%(p).2147483647s|"), r"'v\'w'|");
        let m = mogrify_named("%(p)s {x %(p)999999999s}", &args, 7).unwrap();
        let (out, at) = (m.text, m.mark.unwrap());
        assert_eq!(&out[at..=at], "x");
        assert!(out.len() < 2 * MOGRIFY_TAIL);
        // The full length is still counted (mysqlclient text statement, review finding L1e-41).
        assert_eq!(m.len, 6 + 4 + 999_999_999 + 1);
        assert_eq!(
            mogrify_named("%(p)17000000s", &args, 0).unwrap().len,
            17_000_000
        );
        // Review finding L1e-33: a giant width allocation gives `MemoryError` (empty message).
        for q in [
            "%(p)9223372036854775807s",
            "%(p)9223372036854775806s",
            "%(p)34359738368s",
            "%(p)s %(p)140737488355328s",
        ] {
            assert_eq!(
                mogrify_named(q, &args, usize::MAX)
                    .map(|m| m.len)
                    .err()
                    .map(|e| e.exception_line()),
                Some("MemoryError".to_owned()),
                "{q}"
            );
        }
        assert!(mogrify_named("%(p)34359738300s", &args, 0).is_ok());
    }
}
