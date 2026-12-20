//! Subset `ast.literal_eval` untuk `karat set-config -p` (`frappe/commands/utils.py:set_config`, cli.md 2.3): nilai
//! literal Python yang hasilnya bisa ditulis `json.dumps` config site.
//!
//! Didukung: string (`'..'`, `".."`, prefiks `u`/`r`/`R`, escape `\\ \' \" \n \r \t \0 \xNN \uNNNN \UNNNNNNNN` dan
//! oktal, string bersebelahan digabung), bilangan bulat (desimal, `0x`/`0o`/`0b`, `_`), float (`1.5`, `.5`, `1e3`),
//! `+`/`-` uner atas bilangan, `True`/`False`/`None`, list `[..]`, tuple `(..)` (array JSON, seperti `json.dumps`),
//! dict `{..}` berkunci str. Di luar subset itu (nama,
//! pemanggilan, operator biner, set, bytes, kompleks, string tiga kutip) -> galat `ValueError: malformed node or
//! string` (upstream juga `ValueError`, atau `SyntaxError` untuk teks yang bukan ekspresi Python; Karat tidak
//! membedakannya, keduanya traceback dan exit 1 di bench).
//!
//! Hasilnya teks JSON, bukan nilai `serde_json`: karat-cli tidak bergantung langsung pada `serde_json` (perubahan
//! `Cargo.toml` milik ORCH, M5-D22 e); pemanggil mem-parse-nya dengan `karat_core::json::orjson_loads`.
//!
//! Fail-closed (DEV-57, K-M5-76 a, review G4 G4C-2): literal sah upstream yang tidak bisa dibawa teks JSON itu tanpa
//! berubah, yaitu int di luar rentang i64/u64 (termasuk heksadesimal/oktal/biner besar dan int ribuan digit) dan
//! float tak hingga (`1e999`), ditolak dengan [`LiteralError::Unsupported`]. Upstream menulis int utuh atau `Infinity`
//! (`json.dumps`); dulu Karat menulis int besar sebagai float lewat `orjson_loads` atau gagal dengan pesan parser JSON.
//! Sejak VW-5 (K-M5-87) juga: dict berkunci non-str (int/float/bool/None) di kedalaman mana pun (upstream
//! `installer.py:_update_config_file` `json.dumps(config, indent=1, sort_keys=True)` mengurutkan kunci menurut nilai
//! Python asli dan melempar TypeError untuk campuran tak terbandingkan; tidak ditiru), string dengan surrogate tunggal
//! (`'\ud800'`, upstream menulis `"\ud800"`), dan escape `\N{nama}` (basis data nama Unicode tidak di-port).

/// Galat `literal_eval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiteralError {
    /// Teks yang juga ditolak upstream: pesan baris terakhir traceback tanpa alamat objek AST (`ValueError: malformed
    /// node or string`; kelas `SyntaxError`/`TypeError` upstream tidak dibedakan, DEV-57).
    Invalid(String),
    /// Literal sah upstream yang tidak bisa ditulis Karat apa adanya (fail-closed, DEV-57).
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

/// Pesan int di luar rentang yang bisa ditulis tanpa berubah.
pub const INT_OUT_OF_RANGE: &str = "set-config -p: int di luar rentang i64/u64 tidak didukung Karat (upstream \
     menulis int utuh; DEV-57)";
/// Pesan float tak hingga.
pub const NON_FINITE_FLOAT: &str = "set-config -p: float tak hingga tidak didukung Karat (upstream menulis \
     Infinity; DEV-57)";

/// Pesan dict berkunci non-str (VW-5, K-M5-87).
pub const NON_STR_KEY: &str = "set-config -p: dict berkunci non-str (int, float, bool, None) tidak didukung Karat \
     (upstream mengurutkan kunci menurut nilai Python asli lalu menulis teksnya, atau TypeError untuk campuran \
     tak terbandingkan; DEV-57); pakai kunci string";
/// Pesan string bersurrogate tunggal (VW-5, K-M5-87).
pub const LONE_SURROGATE: &str = "set-config -p: string dengan surrogate tunggal (\\ud800-\\udfff) tidak \
     didukung Karat (upstream menulis escape \\udXXX; DEV-57)";
/// Pesan escape `\N{...}`.
pub const NAMED_ESCAPE: &str = "set-config -p: escape \\N{nama} tidak didukung Karat (basis data nama Unicode; \
     DEV-57)";

fn int_out_of_range() -> LiteralError {
    LiteralError::Unsupported(INT_OUT_OF_RANGE.to_owned())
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
    check_int_values(&v.json)?;
    Ok(v.json)
}

/// Setiap token bilangan bulat (nilai, bukan kunci: kunci JSON selalu string) di teks JSON hasil harus muat di i64
/// (negatif) atau u64 (positif), supaya `orjson_loads` membacanya sebagai int, bukan float. Dicek sesudah semua `+`/`-`
/// uner diterapkan (`--9223372036854775809` sah).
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
            // DEV-57 (VW-5, K-M5-87): kunci non-str tidak ditiru (urutan `sort_keys` atas nilai Python asli).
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
        parse_number(raw).map(|json| Lit { json, number: true })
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

/// Literal bilangan Python sebagai teks JSON: bulat (`_`, `0x`/`0o`/`0b`) desimal, float lewat `repr`. Bulat
/// berprefiks di atas `u64::MAX` dan float tak hingga: [`LiteralError::Unsupported`]; rentang bulat desimal dicek
/// [`check_int_values`] sesudah tanda diterapkan.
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
        // `01` bukan literal Python 3 (kecuali nol semua).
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

/// Kunci dict `json.dumps`: str apa adanya, bool -> `true`/`false`, None -> `null`, int/float -> teks bilangan;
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
        // Bukan digit radix: tetap sintaks salah, bukan "di luar rentang".
        assert_eq!(literal_eval("0x1g"), Err(malformed()));
        assert_eq!(literal_eval("0b102"), Err(malformed()));
    }

    /// G4C-2 (K-M5-76 a): int di luar i64/u64 dan float tak hingga fail-closed, bukan float diam-diam; batas yang
    /// muat tetap int utuh. Tanda dicek sesudah semua `+`/`-` uner.
    #[test]
    fn di_luar_rentang_fail_closed() {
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

    /// VW-5 (K-M5-87): dict berkunci non-str di kedalaman mana pun, surrogate tunggal, dan `\N{..}` fail-closed
    /// (exit 1 lewat `NotImplementedError`, berkas tidak ditulis). Python 3.14.8 upstream: `{10: 'a', 9: 'b'}` ditulis
    /// `{"9": "b", "10": "a"}` (urut numerik), `{1: 2, 'a': 3}` TypeError dari `sort_keys`, `'\ud800'` ditulis
    /// `"\ud800"`; dulu Karat menulis `{"10":"a","9":"b"}`, menulis campuran, dan menolak surrogate sebagai ValueError.
    #[test]
    fn kunci_non_str_dan_surrogate_fail_closed() {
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
        // Tuple sebagai kunci tetap TypeError seperti upstream; pasangan surrogate yang sah tetap tidak ada di teks
        // Python (`'\U0001f600'` langsung).
        assert!(matches!(
            literal_eval("{(1, 2): 3}"),
            Err(LiteralError::Invalid(_))
        ));
        assert_eq!(literal_eval(r"'\U0001f600'").unwrap(), "\"\u{1f600}\"");
        assert_eq!(literal_eval(r"r'\N{x}'").unwrap(), r#""\\N{x}""#);
        assert_eq!(literal_eval("{'a': {'b': 1}}").unwrap(), r#"{"a":{"b":1}}"#);
    }
}
