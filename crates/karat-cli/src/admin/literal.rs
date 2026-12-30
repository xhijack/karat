//! A subset of `ast.literal_eval` for `karat set-config -p` (`frappe/commands/utils.py:set_config`, cli.md 2.3): Python
//! literal values whose result can be written by the site config's `json.dumps`.
//!
//! Supported: strings (`'..'`, `".."`, prefixes `u`/`r`/`R`, escapes `\\ \' \" \n \r \t \0 \xNN \uNNNN \UNNNNNNNN` and
//! octal, adjacent strings are joined), integers (decimal, `0x`/`0o`/`0b`, `_`), floats (`1.5`, `.5`, `1e3`), unary
//! `+`/`-` on numbers, `True`/`False`/`None`, lists `[..]`, tuples `(..)` (JSON arrays, like `json.dumps`), dicts
//! `{..}` with str keys. Anything outside the subset (names, calls, binary operators, sets, bytes, complex numbers,
//! triple-quoted strings) -> the error `ValueError: malformed node or string` (upstream is also `ValueError`, or
//! `SyntaxError` for text that is not a Python expression; Karat does not distinguish them, both are a traceback and
//! exit 1 in bench).
//!
//! The result is JSON text, not a `serde_json` value: karat-cli does not depend on `serde_json` directly (changes to
//! `Cargo.toml` belong to ORCH, M5-D22 e); the caller parses it with `karat_core::json::orjson_loads`.
//!
//! Fail-closed (DEV-57, K-M5-76 a, review G4 G4C-2): literals that are valid upstream but that this JSON text cannot
//! carry unchanged, i.e. ints outside the i64/u64 range (including big hexadecimal/octal/binary and ints of thousands
//! of digits) and infinite floats (`1e999`), are rejected with [`LiteralError::Unsupported`]. Upstream writes the whole
//! int or `Infinity` (`json.dumps`); Karat used to write a big int as a float through `orjson_loads` or fail with a
//! JSON parser message. Since VW-5 (K-M5-87) also: a dict with non-str keys (int/float/bool/None) at any depth
//! (upstream `installer.py:_update_config_file` `json.dumps(config, indent=1, sort_keys=True)` sorts keys by their
//! original Python value and raises TypeError for an incomparable mix; not replicated), a string with a lone surrogate
//! (`'\ud800'`, upstream writes `"\ud800"`), and the escape `\N{name}` (the Unicode name database is not ported).

/// A `literal_eval` error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiteralError {
    /// Text that upstream rejects too: the message of the last traceback line without the AST object address
    /// (`ValueError: malformed node or string`; the upstream classes `SyntaxError`/`TypeError` are not distinguished,
    /// DEV-57).
    Invalid(String),
    /// A literal that is valid upstream but that Karat cannot write as is (fail-closed, DEV-57).
    Unsupported(String),
}

impl std::fmt::Display for LiteralError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LiteralError::Invalid(m) | LiteralError::Unsupported(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for LiteralError {}

fn malformed() -> LiteralError {
    LiteralError::Invalid("malformed node or string".to_owned())
}

/// Message for an int outside the range that can be written unchanged.
pub const INT_OUT_OF_RANGE: &str = "set-config -p: int out of range for i64/u64 is not supported by Karat (upstream \
     writes the full int; DEV-57)";
/// Message for an infinite float.
pub const NON_FINITE_FLOAT: &str = "set-config -p: infinite float is not supported by Karat (upstream writes \
     Infinity; DEV-57)";

/// Message for a dict with non-str keys (VW-5, K-M5-87).
pub const NON_STR_KEY: &str = "set-config -p: dict with non-str keys (int, float, bool, None) is not supported by Karat \
     (upstream sorts the keys by their original Python value and then writes their text, or raises TypeError for a \
     mix that cannot be compared; DEV-57); use string keys";
/// Message for a string with a lone surrogate (VW-5, K-M5-87).
pub const LONE_SURROGATE: &str = "set-config -p: string with a lone surrogate (\\ud800-\\udfff) is not \
     supported by Karat (upstream writes the escape \\udXXX; DEV-57)";
/// Message for the `\N{...}` escape.
pub const NAMED_ESCAPE: &str = "set-config -p: escape \\N{name} is not supported by Karat (Unicode name database; \
     DEV-57)";

fn int_out_of_range() -> LiteralError {
    LiteralError::Unsupported(INT_OUT_OF_RANGE.to_owned())
}

/// One parsed value: its JSON text and its kind (unary `-` only for numbers).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Lit {
    json: String,
    number: bool,
}

impl Lit {
    fn other(json: String) -> Lit {
        Lit {
            json,
            number: false,
        }
    }
}

/// `ast.literal_eval(text)` within the subset above, as compact JSON text (without spaces).
pub fn literal_eval(text: &str) -> Result<String, LiteralError> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
        text,
    };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(malformed());
    }
    check_int_values(&v.json)?;
    Ok(v.json)
}

/// Every integer token (a value, not a key: JSON keys are always strings) in the resulting JSON text must fit in i64
/// (negative) or u64 (positive), so that `orjson_loads` reads it as an int, not a float. Checked after all unary
/// `+`/`-` have been applied (`--9223372036854775809` is valid).
fn check_int_values(json: &str) -> Result<(), LiteralError> {
    let b = json.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            c if c == b'-' || c.is_ascii_digit() => {
                let start = i;
                while i < b.len()
                    && (b[i].is_ascii_digit() || matches!(b[i], b'-' | b'+' | b'.' | b'e' | b'E'))
                {
                    i += 1;
                }
                let tok = &json[start..i];
                let is_int = !tok.contains(['.', 'e', 'E']);
                let fits = if tok.starts_with('-') {
                    tok.parse::<i64>().is_ok()
                } else {
                    tok.parse::<u64>().is_ok()
                };
                if is_int && !fits {
                    return Err(int_out_of_range());
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    text: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    /// Spaces, tabs, newlines (inside brackets Python ignores newlines), and `#` comments.
    fn ws(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => self.i += 1,
                b'#' => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Result<Lit, LiteralError> {
        self.ws();
        match self.peek() {
            Some(b'[') => {
                self.i += 1;
                Ok(Lit::other(array(&self.seq(b']')?.0)))
            }
            Some(b'(') => {
                self.i += 1;
                let (items, comma) = self.seq(b')')?;
                // `(x)` without a comma = a parenthesised expression, not a tuple.
                if items.len() == 1 && !comma {
                    return items.into_iter().next().ok_or_else(malformed);
                }
                Ok(Lit::other(array(&items)))
            }
            Some(b'{') => {
                self.i += 1;
                self.dict().map(Lit::other)
            }
            Some(b'+' | b'-') => {
                let neg = self.peek() == Some(b'-');
                self.i += 1;
                let v = self.value()?;
                if !v.number {
                    return Err(malformed());
                }
                if !neg {
                    return Ok(v);
                }
                let json = match v.json.strip_prefix('-') {
                    Some(rest) => rest.to_owned(),
                    // `-0` as an int stays `0`; the float `-0.0` keeps its sign, as in Python.
                    None if v.json == "0" => v.json,
                    None => format!("-{}", v.json),
                };
                Ok(Lit { json, number: true })
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => self.number(),
            Some(b'\'' | b'"') => self.strings().map(Lit::other),
            Some(c) if c.is_ascii_alphabetic() || c == b'_' => {
                let start = self.i;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
                {
                    self.i += 1;
                }
                let word = &self.text[start..self.i];
                match word {
                    "True" => Ok(Lit::other("true".to_owned())),
                    "False" => Ok(Lit::other("false".to_owned())),
                    "None" => Ok(Lit::other("null".to_owned())),
                    "u" | "U" | "r" | "R" if matches!(self.peek(), Some(b'\'' | b'"')) => {
                        self.i = start;
                        self.strings().map(Lit::other)
                    }
                    _ => Err(malformed()),
                }
            }
            _ => Err(malformed()),
        }
    }

    /// Items up to `close`; also returns whether there was a comma (one-item tuple `(1,)`).
    fn seq(&mut self, close: u8) -> Result<(Vec<Lit>, bool), LiteralError> {
        let mut items = Vec::new();
        let mut comma = false;
        loop {
            if self.eat(close) {
                return Ok((items, comma));
            }
            items.push(self.value()?);
            if self.eat(b',') {
                comma = true;
                continue;
            }
            if self.eat(close) {
                return Ok((items, comma));
            }
            return Err(malformed());
        }
    }

    fn dict(&mut self) -> Result<String, LiteralError> {
        let mut m: Vec<(String, String)> = Vec::new();
        if self.eat(b'}') {
            return Ok(object(&m));
        }
        loop {
            let k = self.value()?;
            if !self.eat(b':') {
                // `{1, 2}` = a set (not a literal that json.dumps can write).
                return Err(malformed());
            }
            let v = self.value()?;
            // DEV-57 (VW-5, K-M5-87): non-str keys are not replicated (`sort_keys` order on the original Python
            // values).
            if !k.json.starts_with(['"', '[', '{']) {
                return Err(LiteralError::Unsupported(NON_STR_KEY.to_owned()));
            }
            m.push((json_key(&k.json)?, v.json));
            if self.eat(b',') {
                if self.eat(b'}') {
                    return Ok(object(&m));
                }
                continue;
            }
            if self.eat(b'}') {
                return Ok(object(&m));
            }
            return Err(malformed());
        }
    }

    fn number(&mut self) -> Result<Lit, LiteralError> {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.')
        {
            let c = self.s[self.i];
            self.i += 1;
            // Signed exponent: `1e-3` (not hexadecimal).
            let lower = self.text[start..self.i].to_ascii_lowercase();
            if (c == b'e' || c == b'E')
                && matches!(self.peek(), Some(b'+' | b'-'))
                && !lower.starts_with("0x")
            {
                self.i += 1;
            }
        }
        let raw = &self.text[start..self.i];
        parse_number(raw).map(|json| Lit { json, number: true })
    }

    /// One or more adjacent string literals (`'a' 'b'` = `'ab'`).
    fn strings(&mut self) -> Result<String, LiteralError> {
        let mut out = String::new();
        let mut any = false;
        loop {
            self.ws();
            let start = self.i;
            let mut raw = false;
            while let Some(c) = self.peek() {
                match c {
                    b'r' | b'R' => {
                        raw = true;
                        self.i += 1;
                    }
                    b'u' | b'U' => self.i += 1,
                    _ => break,
                }
            }
            match self.peek() {
                Some(q @ (b'\'' | b'"')) => {
                    self.i += 1;
                    out.push_str(&self.string_body(q, raw)?);
                    any = true;
                }
                _ => {
                    self.i = start;
                    break;
                }
            }
        }
        if any {
            Ok(json_str(&out))
        } else {
            Err(malformed())
        }
    }

    fn string_body(&mut self, quote: u8, raw: bool) -> Result<String, LiteralError> {
        // Triple quotes are not supported by this subset.
        if self.peek() == Some(quote) && self.s.get(self.i + 1) == Some(&quote) {
            return Err(malformed());
        }
        let mut out = String::new();
        let rest = &self.text[self.i..];
        let mut chars = rest.char_indices().peekable();
        while let Some((off, c)) = chars.next() {
            if c == char::from(quote) {
                self.i += off + 1;
                return Ok(out);
            }
            if c == '\n' {
                return Err(malformed());
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let Some((_, e)) = chars.next() else {
                return Err(malformed());
            };
            if raw {
                out.push('\\');
                out.push(e);
                continue;
            }
            match e {
                '\n' => {}
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                'a' => out.push('\x07'),
                'b' => out.push('\x08'),
                'f' => out.push('\x0c'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'v' => out.push('\x0b'),
                '0'..='7' => {
                    let mut n = e.to_digit(8).unwrap_or(0);
                    for _ in 0..2 {
                        match chars.peek() {
                            Some((_, d)) if d.is_digit(8) => {
                                n = n * 8 + d.to_digit(8).unwrap_or(0);
                                chars.next();
                            }
                            _ => break,
                        }
                    }
                    out.push(char::from_u32(n).ok_or_else(malformed)?);
                }
                'x' | 'u' | 'U' => {
                    let len = match e {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let mut n = 0u32;
                    for _ in 0..len {
                        let d = chars
                            .next()
                            .and_then(|(_, d)| d.to_digit(16))
                            .ok_or_else(malformed)?;
                        n = n * 16 + d;
                    }
                    if (0xD800..=0xDFFF).contains(&n) {
                        return Err(LiteralError::Unsupported(LONE_SURROGATE.to_owned()));
                    }
                    out.push(char::from_u32(n).ok_or_else(malformed)?);
                }
                'N' => return Err(LiteralError::Unsupported(NAMED_ESCAPE.to_owned())),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        }
        Err(malformed())
    }
}

/// Compact `json.dumps(list)`.
fn array(items: &[Lit]) -> String {
    let parts: Vec<&str> = items.iter().map(|l| l.json.as_str()).collect();
    format!("[{}]", parts.join(","))
}

/// Compact `json.dumps(dict)` (insertion order; duplicate key: first position, last value, like a Python dict).
fn object(items: &[(String, String)]) -> String {
    let mut seen: Vec<(String, String)> = Vec::new();
    for (k, v) in items {
        match seen.iter_mut().find(|(sk, _)| sk == k) {
            Some(slot) => slot.1.clone_from(v),
            None => seen.push((k.clone(), v.clone())),
        }
    }
    let parts: Vec<String> = seen
        .iter()
        .map(|(k, v)| format!("{}:{v}", json_str(k)))
        .collect();
    format!("{{{}}}", parts.join(","))
}

/// JSON string: escapes for the double quote, backslash, and controls below 0x20; non-ASCII as is.
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A Python number literal as JSON text: integers (`_`, `0x`/`0o`/`0b`) in decimal, floats through `repr`. A prefixed
/// integer above `u64::MAX` and an infinite float: [`LiteralError::Unsupported`]; the range of decimal integers is
/// checked by [`check_int_values`] after the sign is applied.
fn parse_number(raw: &str) -> Result<String, LiteralError> {
    if raw.is_empty() || raw.starts_with('_') || raw.ends_with('_') || raw.contains("__") {
        return Err(malformed());
    }
    let clean: String = raw.chars().filter(|c| *c != '_').collect();
    let lower = clean.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return Err(malformed());
            }
            return u64::from_str_radix(digits, radix)
                .map(|n| n.to_string())
                .map_err(|_| int_out_of_range());
        }
    }
    if !lower.contains(['.', 'e']) {
        // `01` is not a Python 3 literal (except all zeros).
        if !lower.chars().all(|c| c.is_ascii_digit())
            || (lower.len() > 1 && lower.starts_with('0') && lower.chars().any(|c| c != '0'))
        {
            return Err(malformed());
        }
        let trimmed = lower.trim_start_matches('0');
        return Ok(if trimmed.is_empty() {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        });
    }
    if !lower
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-'))
    {
        return Err(malformed());
    }
    let f = lower.parse::<f64>().map_err(|_| malformed())?;
    if !f.is_finite() {
        return Err(LiteralError::Unsupported(NON_FINITE_FLOAT.to_owned()));
    }
    Ok(karat_core::json::py_float_repr(f))
}

/// Dict keys of `json.dumps`: str as is, bool -> `true`/`false`, None -> `null`, int/float -> the number text;
/// tuple -> `TypeError`.
fn json_key(k: &str) -> Result<String, LiteralError> {
    match k.chars().next() {
        Some('"') => karat_core::json::orjson_loads(k)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .ok_or_else(malformed),
        Some('[' | '{') => Err(LiteralError::Invalid(
            "keys must be str, int, float, bool or None, not tuple".to_owned(),
        )),
        _ => Ok(k.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The example of cli.md 3.4 and the usual forms of `set-config -p`.
    #[test]
    fn common_literals() {
        let ok = |t: &str| literal_eval(t).unwrap();
        assert_eq!(ok(r#"{"x": [1, 2]}"#), r#"{"x":[1,2]}"#);
        assert_eq!(ok("1.5"), "1.5");
        assert_eq!(ok("1"), "1");
        assert_eq!(ok("-3"), "-3");
        assert_eq!(ok("--3"), "3");
        assert_eq!(ok("-0"), "0");
        assert_eq!(ok("True"), "true");
        assert_eq!(ok("None"), "null");
        assert_eq!(ok(r#"'a' "b""#), r#""ab""#);
        assert_eq!(ok("(1,)"), "[1]");
        assert_eq!(ok("(1)"), "1");
        assert_eq!(ok("()"), "[]");
        assert_eq!(ok("[1, 'x', None, ]"), r#"[1,"x",null]"#);
        assert_eq!(
            ok("{'includes': ['ToDo', 'Note'], 'x': 2, 'includes': []}"),
            r#"{"includes":[],"x":2}"#
        );
        assert_eq!(ok("0x1f"), "31");
        assert_eq!(ok("1_000"), "1000");
        assert_eq!(ok("1e3"), "1000.0");
        assert_eq!(ok("2.5e-1"), "0.25");
        assert_eq!(ok(r#"'a\nb\x41\u00e9"'"#), "\"a\\nbA\u{e9}\\\"\"");
        assert_eq!(ok(r"r'a\n'"), r#""a\\n""#);
        assert_eq!(ok(" [1,\n 2] # komentar"), "[1,2]");
        // The resulting JSON text is read back without an error.
        for t in ["{'a': (1, 2.5, 'x'), 'b': {'c': None}}", r"'\x01'"] {
            karat_core::json::orjson_loads(&ok(t)).unwrap();
        }
    }

    /// Outside literals: names, operators, sets, unbalanced brackets, the number `01`, unary on a non-number.
    #[test]
    fn non_literal_rejected() {
        for bad in [
            "abc",
            "1 + 2",
            "{1, 2}",
            "[1, 2",
            "01",
            "'x",
            "f(1)",
            "",
            "b'x'",
            "1 2",
            "'''x'''",
            "-'x'",
            "-[1]",
            "{(1, 2): 3}",
        ] {
            assert!(literal_eval(bad).is_err(), "{bad:?}");
        }
        assert_eq!(literal_eval("abc"), Err(malformed()));
        // Not a digit of the radix: still a syntax error, not "out of range".
        assert_eq!(literal_eval("0x1g"), Err(malformed()));
        assert_eq!(literal_eval("0b102"), Err(malformed()));
    }

    /// G4C-2 (K-M5-76 a): ints outside i64/u64 and infinite floats are fail-closed, not silently a float; the limits
    /// that fit stay whole ints. The sign is checked after all unary `+`/`-`.
    #[test]
    fn out_of_range_fails_closed() {
        let unsupported = |t: &str| match literal_eval(t) {
            Err(LiteralError::Unsupported(m)) => m,
            other => panic!("{t:?}: {other:?}"),
        };
        for t in [
            "18446744073709551616",
            "-9223372036854775809",
            "-18446744073709551615",
            "0x10000000000000000",
            "0o2000000000000000000000",
            "-0x8000000000000001",
            "[1, {'a': 99999999999999999999}]",
            "(1, -99999999999999999999)",
        ] {
            assert_eq!(unsupported(t), INT_OUT_OF_RANGE, "{t:?}");
        }
        assert_eq!(unsupported(&"1".repeat(400)), INT_OUT_OF_RANGE);
        assert_eq!(
            unsupported(&format!("0x1{}", "0".repeat(32))),
            INT_OUT_OF_RANGE
        );
        for t in ["1e999", "-1e999", "[1.5, 1e400]", "{'x': -1e309}"] {
            assert_eq!(unsupported(t), NON_FINITE_FLOAT, "{t:?}");
        }
        let ok = |t: &str| literal_eval(t).unwrap_or_else(|e| panic!("{t:?}: {e:?}"));
        assert_eq!(ok("18446744073709551615"), "18446744073709551615");
        assert_eq!(ok("-9223372036854775808"), "-9223372036854775808");
        assert_eq!(ok("--9223372036854775809"), "9223372036854775809");
        assert_eq!(ok("0xffffffffffffffff"), "18446744073709551615");
        assert_eq!(ok("-0x8000000000000000"), "-9223372036854775808");
        assert_eq!(ok("1.7e308"), "1.7e+308");
        assert_eq!(ok("{'k\\\"-1': -1}"), r#"{"k\"-1":-1}"#);
        for t in ["[1, 2.5, -3, True]", "{'a': 'x-1e999'}"] {
            karat_core::json::orjson_loads(&ok(t)).unwrap();
        }
    }

    /// VW-5 (K-M5-87): a dict with non-str keys at any depth, a lone surrogate, and `\N{..}` are fail-closed (exit 1
    /// through `NotImplementedError`, the file is not written). Upstream on Python 3.14.8: `{10: 'a', 9: 'b'}` is
    /// written as `{"9": "b", "10": "a"}` (numeric order), `{1: 2, 'a': 3}` is a TypeError from `sort_keys`, `'\ud800'`
    /// is written as `"\ud800"`; Karat used to write `{"10":"a","9":"b"}`, write the mix, and reject the surrogate as a
    /// ValueError.
    #[test]
    fn non_str_key_and_surrogate_fail_closed() {
        let unsupported = |t: &str| match literal_eval(t) {
            Err(LiteralError::Unsupported(m)) => m,
            other => panic!("{t:?}: {other:?}"),
        };
        for t in [
            "{10: 'a', 9: 'b'}",
            "{2.5: 1, 10: 2}",
            "{1: 2, 'a': 3}",
            "{True: 1, None: 2}",
            "{'a': {'b': [1, {False: 0}]}}",
            "[{-1: 'x'}]",
            "{99999999999999999999: 'x'}",
            "{'a': 1, 1.0: 2}",
        ] {
            assert_eq!(unsupported(t), NON_STR_KEY, "{t:?}");
        }
        for t in [
            r"'\ud800'",
            r"'\udfff'",
            r"'\U0000dc00'",
            r"{'a': ['x\ud83d']}",
        ] {
            assert_eq!(unsupported(t), LONE_SURROGATE, "{t:?}");
        }
        assert_eq!(unsupported(r"'\N{EM DASH}'"), NAMED_ESCAPE);
        // A tuple as a key is still a TypeError as upstream; a valid surrogate pair still does not exist in Python
        // text (`'\U0001f600'` directly).
        assert!(matches!(
            literal_eval("{(1, 2): 3}"),
            Err(LiteralError::Invalid(_))
        ));
        assert_eq!(literal_eval(r"'\U0001f600'").unwrap(), "\"\u{1f600}\"");
        assert_eq!(literal_eval(r"r'\N{x}'").unwrap(), r#""\\N{x}""#);
        assert_eq!(literal_eval("{'a': {'b': 1}}").unwrap(), r#"{"a":{"b":1}}"#);
    }
}
