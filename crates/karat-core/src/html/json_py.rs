//! Python 3.14's `json.loads` as a check only, for `utils/html_utils.py:is_json` (the shortcut of
//! `sanitize_html`).
//!
//! Port of `json/decoder.py:JSONDecoder.decode` and `Modules/_json.c:scan_once_unicode` (`strict=True`):
//!
//! - whitespace is only `[ \t\n\r]`, a leading BOM is rejected (`Unexpected UTF-8 BOM`), leftover text = `Extra data`;
//! - the literals `null`, `true`, `false`, `NaN`, `Infinity`, `-Infinity`;
//! - numbers `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?` (ASCII digits only); `int()` rejects integers (without
//!   fraction and exponent) of more than 4,300 digits (`ValueError: Exceeds the limit (4300 digits)`), floats are not
//!   limited (`1e400` = `inf`);
//! - strings: control characters `< 0x20` are rejected, escapes `\" \\ \/ \b \f \n \r \t \uXXXX`;
//! - a trailing comma in an array/object is rejected, object keys must be strings.
//!
//! `is_json` only catches `ValueError`. Nesting that is too deep gives a `RecursionError` (which escapes as a
//! 500), modelled as [`JsonRecursionError`]. Karat's scanner is iterative (explicit stack) and linear, so it enforces
//! the limit itself ([`PY_JSON_MAX_DEPTH`], DEV-28).

use crate::error::{ExcType, FrappeError};
// Python's `int()` rejects integer text of more than 4,300 digits: a constant shared with `cint` (G3A-1).
use crate::pystr::PY_INT_MAX_STR_DIGITS;
use std::fmt;

/// The deepest nesting of `[`/`{` that is still accepted; one level deeper becomes a `RecursionError`.
///
/// CPython 3.14 does not use a fixed recursion count for the C JSON scanner: `_Py_EnterRecursiveCall` checks what is
/// left of the thread's C stack (8 MiB, `RLIMIT_STACK`), so the limit depends on how deep the stack is when
/// `json.loads` is called. Measured on 8 Dec 2026 on oracle v16.63.1, Guest POST `/api/method/frappe.ping` with
/// `x="[" * n` (`is_whitelisted` → `sanitize_html` → `is_json`), six times per `n`: 52145 always 200, 52146 sometimes
/// 200 and sometimes 500, 52147 and up always 500 `RecursionError`. A bare interpreter in the same container: 52152
/// passes, 52153 `RecursionError` (another run: 52180/52181). The limit counts open containers: `[`, `{"a":`, and the
/// mix `[{"a":` give the same number, so one count serves both. Karat picks a deterministic limit: passes up to 52145,
/// `RecursionError` from 52146 on (DEV-28).
pub const PY_JSON_MAX_DEPTH: usize = 52145;

/// Kind of the container that makes `json.loads` exceed the stack limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonContainer {
    Array,
    Object,
}

/// `RecursionError` from `json.loads` inside `sanitize_html` (HTTP 500).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonRecursionError {
    pub container: JsonContainer,
}

impl fmt::Display for JsonRecursionError {
    /// CPython 3.14 text (`Python/ceval.c:_Py_CheckRecursiveCall`, `Stack overflow (used %d kB)%s`) with the message of
    /// `_json.c`. The kB number was measured on the oracle by inserting a KT Simple as Administrator (`notes` =
    /// `"[" * 60000 + "<b>x</b>"`): `used 8156 kB`. A bare interpreter gives 8152, 8156, or 8160 depending on the
    /// caller's stack (DEV-28).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.container {
            JsonContainer::Array => "array",
            JsonContainer::Object => "object",
        };
        write!(
            f,
            "Stack overflow (used 8156 kB) while decoding a JSON {what} from a unicode string"
        )
    }
}

impl std::error::Error for JsonRecursionError {}

impl From<JsonRecursionError> for FrappeError {
    /// `RecursionError` without `msgprint` (500, `exc_type` `RecursionError`).
    fn from(e: JsonRecursionError) -> Self {
        FrappeError::new(ExcType::RecursionError, e.to_string())
    }
}

/// Result of `json.loads(text)` in `is_json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonCheck {
    /// Accepted: `is_json` → `True`.
    Valid,
    /// `ValueError` (`JSONDecodeError` or the `int` digit limit): `is_json` → `False`.
    Invalid,
    /// `RecursionError`: not caught by `is_json`.
    TooDeep(JsonRecursionError),
}

/// `json.loads(text)` with a three-way result ([`JsonCheck`]).
pub fn check_json_py(s: &str) -> JsonCheck {
    match Scanner::new(s).document() {
        Ok(true) => JsonCheck::Valid,
        Ok(false) => JsonCheck::Invalid,
        Err(e) => JsonCheck::TooDeep(e),
    }
}

/// `html_utils.py:is_json(text)`: `Ok(true)` if `json.loads` accepts the text, `Ok(false)` on `ValueError`, `Err`
/// on `RecursionError` (the caller passes it on, like upstream).
pub fn is_json_py(s: &str) -> Result<bool, JsonRecursionError> {
    Scanner::new(s).document()
}

/// The container being scanned.
enum Frame {
    /// `first`: right after `[`, no elements yet.
    Array { first: bool },
    /// `first`: right after `{`, no key/value pairs yet.
    Object { first: bool },
}

/// Error of one step: `None` = `ValueError`, `Some` = `RecursionError`.
type Step<T> = Result<T, Option<JsonRecursionError>>;

struct Scanner<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            b: s.as_bytes(),
            i: 0,
        }
    }

    /// `JSONDecoder.decode`.
    fn document(mut self) -> Result<bool, JsonRecursionError> {
        if self.b.starts_with("\u{feff}".as_bytes()) {
            return Ok(false);
        }
        self.ws();
        match self.value() {
            Ok(()) => {
                self.ws();
                Ok(self.i == self.b.len())
            }
            Err(None) => Ok(false),
            Err(Some(e)) => Err(e),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    /// `WHITESPACE = r'[ \t\n\r]*'`.
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, lit: &[u8]) -> bool {
        let found = self
            .b
            .get(self.i..)
            .is_some_and(|rest| rest.starts_with(lit));
        if found {
            self.i += lit.len();
        }
        found
    }

    /// One complete value. The recursive C scanner reads left to right and stops at the first error; the explicit
    /// stack here keeps that order, including the `RecursionError` when a container is opened at depth
    /// `PY_JSON_MAX_DEPTH + 1`, before its content is read.
    fn value(&mut self) -> Step<()> {
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            // Expects one value; the whitespace before it is already skipped.
            match self.peek() {
                Some(open @ (b'[' | b'{')) => {
                    let container = if open == b'[' {
                        JsonContainer::Array
                    } else {
                        JsonContainer::Object
                    };
                    if stack.len() >= PY_JSON_MAX_DEPTH {
                        return Err(Some(JsonRecursionError { container }));
                    }
                    self.i += 1;
                    self.ws();
                    stack.push(match container {
                        JsonContainer::Array => Frame::Array { first: true },
                        JsonContainer::Object => Frame::Object { first: true },
                    });
                }
                _ => self.scalar()?,
            }
            // Close containers as long as possible; stop when a next value is expected.
            loop {
                let Some(top) = stack.last_mut() else {
                    return Ok(());
                };
                match top {
                    Frame::Array { first } => {
                        if *first {
                            *first = false;
                            if self.peek() == Some(b']') {
                                self.i += 1;
                                stack.pop();
                                continue;
                            }
                            break;
                        }
                        self.ws();
                        match self.peek() {
                            Some(b']') => {
                                self.i += 1;
                                stack.pop();
                            }
                            Some(b',') => {
                                self.i += 1;
                                self.ws();
                                // `Illegal trailing comma before end of array`.
                                if self.peek() == Some(b']') {
                                    return Err(None);
                                }
                                break;
                            }
                            _ => return Err(None),
                        }
                    }
                    Frame::Object { first } => {
                        if *first {
                            *first = false;
                            if self.peek() == Some(b'}') {
                                self.i += 1;
                                stack.pop();
                                continue;
                            }
                        } else {
                            self.ws();
                            match self.peek() {
                                Some(b'}') => {
                                    self.i += 1;
                                    stack.pop();
                                    continue;
                                }
                                Some(b',') => {
                                    self.i += 1;
                                    self.ws();
                                    // `Illegal trailing comma before end of object`.
                                    if self.peek() == Some(b'}') {
                                        return Err(None);
                                    }
                                }
                                _ => return Err(None),
                            }
                        }
                        // `Expecting property name enclosed in double quotes`.
                        if self.peek() != Some(b'"') {
                            return Err(None);
                        }
                        self.string()?;
                        self.ws();
                        if !self.eat(b":") {
                            return Err(None);
                        }
                        self.ws();
                        break;
                    }
                }
            }
        }
    }

    /// String, number, or literal.
    fn scalar(&mut self) -> Step<()> {
        match self.peek() {
            Some(b'"') => self.string(),
            Some(b'n') if self.eat(b"null") => Ok(()),
            Some(b't') if self.eat(b"true") => Ok(()),
            Some(b'f') if self.eat(b"false") => Ok(()),
            Some(b'N') if self.eat(b"NaN") => Ok(()),
            Some(b'I') if self.eat(b"Infinity") => Ok(()),
            Some(b'-') if self.eat(b"-Infinity") => Ok(()),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(None),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    /// `_match_number_unicode`.
    fn number(&mut self) -> Step<()> {
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let int_digits = match self.peek() {
            Some(b'0') => {
                self.i += 1;
                1
            }
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(None),
        };
        let mut is_float = false;
        if self.peek() == Some(b'.') && matches!(self.b.get(self.i + 1), Some(b'0'..=b'9')) {
            is_float = true;
            self.i += 1;
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let save = self.i;
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() > 0 {
                is_float = true;
            } else {
                // `1e` = the number `1` and then a leftover `e` (`Extra data`).
                self.i = save;
            }
        }
        if !is_float && int_digits > PY_INT_MAX_STR_DIGITS {
            return Err(None);
        }
        Ok(())
    }

    /// `scanstring_unicode` (strict).
    fn string(&mut self) -> Step<()> {
        self.i += 1;
        loop {
            match self.peek() {
                None => return Err(None),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(());
                }
                Some(c) if c < 0x20 => return Err(None),
                Some(b'\\') => {
                    self.i += 1;
                    match self.peek() {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => self.i += 1,
                        Some(b'u') => {
                            let hex_ok = self
                                .b
                                .get(self.i + 1..self.i + 5)
                                .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
                            if !hex_ok {
                                return Err(None);
                            }
                            self.i += 5;
                        }
                        _ => return Err(None),
                    }
                }
                Some(_) => self.i += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn deep(open: &str, n: usize, tail: &str) -> String {
        format!("{}{tail}", open.repeat(n))
    }

    #[test]
    fn literals_and_numbers() {
        for (s, want) in [
            ("", false),
            (" 1 ", true),
            ("NaN", true),
            ("-NaN", false),
            ("-Infinity", true),
            ("+1", false),
            ("01", false),
            ("1.", false),
            ("1e", false),
            ("1e+5", true),
            ("\u{feff}1", false),
            ("\x0c1", false),
            ("[1,]", false),
            ("{\"a\":1,}", false),
            ("{\"a\" : [true, null, -0.5e-3]}", true),
            ("\"\\u00e9\"", true),
            ("\"\\u00g9\"", false),
            ("\"a\x01\"", false),
            ("\"\\x41\"", false),
            ("１", false),
        ] {
            assert_eq!(is_json_py(s).unwrap(), want, "{s:?}");
        }
    }

    #[test]
    fn int_digit_limit() {
        assert!(is_json_py(&"1".repeat(4300)).unwrap());
        assert!(!is_json_py(&"1".repeat(4301)).unwrap());
        assert!(is_json_py(&format!("-{}", "1".repeat(4300))).unwrap());
        assert!(!is_json_py(&format!("-{}", "1".repeat(4301))).unwrap());
        assert!(is_json_py(&format!("{}.0", "1".repeat(4301))).unwrap());
        assert!(is_json_py(&format!("{}e0", "1".repeat(4301))).unwrap());
    }

    /// DEV-28: Karat's deterministic limit. Oracle (Guest HTTP path): 52145 always passes, 52146 is not
    /// deterministic, 52147 is always a `RecursionError`.
    #[test]
    fn depth_limit_is_deterministic() {
        let ok = deep("[", PY_JSON_MAX_DEPTH, "");
        assert_eq!(check_json_py(&ok), JsonCheck::Invalid);
        let ok_full = format!("{}{}", ok, "]".repeat(PY_JSON_MAX_DEPTH));
        assert_eq!(check_json_py(&ok_full), JsonCheck::Valid);
        let too_deep = deep("[", PY_JSON_MAX_DEPTH + 1, "");
        assert_eq!(
            check_json_py(&too_deep),
            JsonCheck::TooDeep(JsonRecursionError {
                container: JsonContainer::Array
            })
        );
        assert_eq!(PY_JSON_MAX_DEPTH, 52145);
        let obj = deep("{\"a\":", PY_JSON_MAX_DEPTH + 1, "");
        let err = is_json_py(&obj).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Stack overflow (used 8156 kB) while decoding a JSON object from a unicode string"
        );
        let fe = FrappeError::from(err);
        assert_eq!(fe.exc, ExcType::RecursionError);
        assert_eq!(fe.http_status_code(), 500);
        // Objects and mixes are counted per open container, the same as arrays (measured on the oracle).
        let obj_ok = format!(
            "{}1{}",
            "{\"a\":".repeat(PY_JSON_MAX_DEPTH),
            "}".repeat(PY_JSON_MAX_DEPTH)
        );
        assert_eq!(check_json_py(&obj_ok), JsonCheck::Valid);
        let pairs = (PY_JSON_MAX_DEPTH - 1) / 2;
        let mixed_ok = format!("{}[", "[{\"a\":".repeat(pairs));
        assert_eq!(check_json_py(&mixed_ok), JsonCheck::Invalid);
        let mixed_deep = format!("{}[{{", "[{\"a\":".repeat(pairs));
        assert_eq!(
            check_json_py(&mixed_deep),
            JsonCheck::TooDeep(JsonRecursionError {
                container: JsonContainer::Object
            })
        );
        // A syntax error before the depth limit wins (the C scanner works left to right).
        let early = format!("[1 2{}", "[".repeat(PY_JSON_MAX_DEPTH + 10));
        assert_eq!(check_json_py(&early), JsonCheck::Invalid);
    }
}
