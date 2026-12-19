//! Subset `ast.literal_eval` untuk `karat set-config -p` (`frappe/commands/utils.py:set_config`, cli.md 2.3): nilai
//! literal Python yang hasilnya bisa ditulis `json.dumps` config site.
//!
//! Didukung: string (`'..'`, `".."`, prefiks `u`/`r`/`R`, escape `\\ \' \" \n \r \t \0 \xNN \uNNNN \UNNNNNNNN` dan
//! oktal, string bersebelahan digabung), bilangan bulat (desimal, `0x`/`0o`/`0b`, `_`), float (`1.5`, `.5`, `1e3`),
//! `+`/`-` uner atas bilangan, `True`/`False`/`None`, list `[..]`, tuple `(..)` (array JSON, seperti `json.dumps`),
//! dict `{..}` dengan kunci str/int/float/bool/None (diubah ke string seperti `json.dumps`). Di luar subset itu (nama,
//! pemanggilan, operator biner, set, bytes, kompleks, string tiga kutip) -> galat `ValueError: malformed node or
//! string` (upstream juga `ValueError`, atau `SyntaxError` untuk teks yang bukan ekspresi Python; Karat tidak
//! membedakannya, keduanya traceback dan exit 1 di bench).
//!
//! Hasilnya teks JSON, bukan nilai `serde_json`: karat-cli tidak bergantung langsung pada `serde_json` (perubahan
//! `Cargo.toml` milik ORCH, M5-D22 e); pemanggil mem-parse-nya dengan `karat_core::json::orjson_loads`.

/// Galat `literal_eval` (pesan baris terakhir traceback upstream tanpa alamat objek AST).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralError(pub String);

impl std::fmt::Display for LiteralError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LiteralError {}

fn malformed() -> LiteralError {
    LiteralError("malformed node or string".to_owned())
}

/// Satu nilai hasil parse: teks JSON dan jenisnya (unary `-` hanya untuk bilangan).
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

/// `ast.literal_eval(text)` dalam subset di atas, sebagai teks JSON ringkas (tanpa spasi).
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
    Ok(v.json)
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

    /// Spasi, tab, baris baru (di dalam kurung Python mengabaikan baris baru), dan komentar `#`.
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
                // `(x)` tanpa koma = ekspresi berkurung, bukan tuple.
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
                    // `-0` int tetap `0`; float `-0.0` tetap bertanda seperti Python.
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

    /// Butir sampai `close`; mengembalikan juga apakah ada koma (tuple satu butir `(1,)`).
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
                // `{1, 2}` = set (bukan literal yang bisa ditulis json.dumps).
                return Err(malformed());
            }
            let v = self.value()?;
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
            // Eksponen bertanda: `1e-3` (bukan heksadesimal).
            let lower = self.text[start..self.i].to_ascii_lowercase();
            if (c == b'e' || c == b'E')
                && matches!(self.peek(), Some(b'+' | b'-'))
                && !lower.starts_with("0x")
            {
                self.i += 1;
            }
        }
        let raw = &self.text[start..self.i];
        parse_number(raw)
            .map(|json| Lit { json, number: true })
            .ok_or_else(malformed)
    }

    /// Satu atau lebih literal string bersebelahan (`'a' 'b'` = `'ab'`).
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
        // Tiga kutip tidak didukung subset ini.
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
                    out.push(char::from_u32(n).ok_or_else(malformed)?);
                }
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        }
        Err(malformed())
    }
}

/// `json.dumps(list)` ringkas.
fn array(items: &[Lit]) -> String {
    let parts: Vec<&str> = items.iter().map(|l| l.json.as_str()).collect();
    format!("[{}]", parts.join(","))
}

/// `json.dumps(dict)` ringkas (urutan sisip; kunci ganda: posisi pertama, nilai terakhir, seperti dict Python).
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

/// String JSON: escape kutip ganda, backslash, dan kontrol di bawah 0x20; non-ASCII apa adanya.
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

/// Literal bilangan Python sebagai teks JSON: bulat (`_`, `0x`/`0o`/`0b`) desimal, float lewat `repr`.
fn parse_number(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.starts_with('_') || raw.ends_with('_') || raw.contains("__") {
        return None;
    }
    let clean: String = raw.chars().filter(|c| *c != '_').collect();
    let lower = clean.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            if digits.is_empty() {
                return None;
            }
            return u128::from_str_radix(digits, radix)
                .ok()
                .map(|n| n.to_string());
        }
    }
    if !lower.contains(['.', 'e']) {
        // `01` bukan literal Python 3 (kecuali nol semua).
        if !lower.chars().all(|c| c.is_ascii_digit())
            || (lower.len() > 1 && lower.starts_with('0') && lower.chars().any(|c| c != '0'))
        {
            return None;
        }
        let trimmed = lower.trim_start_matches('0');
        return Some(if trimmed.is_empty() {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        });
    }
    if !lower
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-'))
    {
        return None;
    }
    lower
        .parse::<f64>()
        .ok()
        .filter(|f| f.is_finite())
        .map(karat_core::json::py_float_repr)
}

/// Kunci dict `json.dumps`: str apa adanya, bool -> `true`/`false`, None -> `null`, int/float -> teks bilangan;
/// tuple -> `TypeError`.
fn json_key(k: &str) -> Result<String, LiteralError> {
    match k.chars().next() {
        Some('"') => karat_core::json::orjson_loads(k)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .ok_or_else(malformed),
        Some('[' | '{') => Err(LiteralError(
            "keys must be str, int, float, bool or None, not tuple".to_owned(),
        )),
        _ => Ok(k.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Contoh cli.md 3.4 dan bentuk umum `set-config -p`.
    #[test]
    fn literal_umum() {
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
            ok("{'includes': ['ToDo', 'Note'], 1: 2, True: 0, None: 1.0, 'includes': []}"),
            r#"{"includes":[],"1":2,"true":0,"null":1.0}"#
        );
        assert_eq!(ok("0x1f"), "31");
        assert_eq!(ok("1_000"), "1000");
        assert_eq!(ok("1e3"), "1000.0");
        assert_eq!(ok("2.5e-1"), "0.25");
        assert_eq!(ok(r#"'a\nb\x41\u00e9"'"#), "\"a\\nbA\u{e9}\\\"\"");
        assert_eq!(ok(r"r'a\n'"), r#""a\\n""#);
        assert_eq!(ok(" [1,\n 2] # komentar"), "[1,2]");
        // Teks JSON hasil dibaca kembali tanpa galat.
        for t in ["{'a': (1, 2.5, 'x'), 'b': {'c': None}}", r"'\x01'"] {
            karat_core::json::orjson_loads(&ok(t)).unwrap();
        }
    }

    /// Di luar literal: nama, operator, set, kurung tidak seimbang, angka `01`, uner atas bukan bilangan.
    #[test]
    fn bukan_literal_ditolak() {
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
    }
}
