//! Utilitas string yang meniru semantik `str` Python di tempat yang hasilnya terlihat dari luar.

use std::borrow::Cow;

/// `str.splitlines()` Python (tanpa `keepends`): pemisah `\n`, `\r`, `\r\n`, `\v`, `\f`, `\x1c`, `\x1d`,
/// `\x1e`, `\x85`, ` `, ` `. Tidak ada elemen kosong di akhir untuk teks yang diakhiri pemisah.
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut iter = s.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        let is_break = matches!(
            c,
            '\n' | '\r'
                | '\u{0b}'
                | '\u{0c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if !is_break {
            continue;
        }
        out.push(&s[start..i]);
        let mut end = i + c.len_utf8();
        if c == '\r'
            && let Some(&(j, '\n')) = iter.peek()
        {
            iter.next();
            end = j + 1;
        }
        start = end;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// `str.isspace()` Python untuk satu karakter: Unicode `White_Space` (= `char::is_whitespace`) ditambah
/// `\x1c`-`\x1f` (kelas bidi B/S). Dicek di oracle: 29 code point, selisih dengan Rust hanya empat itu.
pub fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()` Python tanpa argumen (DOC-4). Berbeda dengan `str::trim` untuk `\x1c`-`\x1f`. Bukan untuk
/// `int()`/`float()`, yang hanya memangkas spasi ASCII `\t\n\v\f\r ` setelah [`to_ascii_decimal`].
pub fn py_strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

/// `repr(s)` untuk `str` Python (kutip tunggal kecuali teks memuat `'` tanpa `"`; escape `\\`, `\n`, `\r`, `\t`,
/// kontrol ASCII sebagai `\xNN`).
pub fn repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Tabel predikat karakter CPython (Python dan Unicode image oracle, bukan versi Unicode `char` Rust), dibangkitkan
/// `oracle/scripts/gen_unicode_tables.py` (M5 S13, plan bagian 3.2 S13).
mod unicode_tables {
    include!("../data/unicode_tables.rs");
}

pub use unicode_tables::{PY_UNIDATA_VERSION, PY_VERSION};

/// `cp` ada di salah satu rentang inklusif `table` (terurut, tidak bertumpuk).
fn in_ranges(table: &[(u32, u32)], cp: u32) -> bool {
    let i = table.partition_point(|&(start, _)| start <= cp);
    i.checked_sub(1)
        .and_then(|j| table.get(j))
        .is_some_and(|&(_, end)| cp <= end)
}

/// `str.isalpha()` Python untuk satu karakter (`_PyUnicode_IsAlpha`: kategori Lu, Ll, Lt, Lm, Lo). Berbeda dengan
/// `char::is_alphabetic` (properti `Alphabetic`, mis. tanda gabung Mn/Mc dan `Nl` ikut di Rust).
pub fn py_isalpha(c: char) -> bool {
    in_ranges(unicode_tables::ALPHA, u32::from(c))
}

/// `str.isdecimal()` Python untuk satu karakter (`_PyUnicode_IsDecimalDigit`).
pub fn py_isdecimal(c: char) -> bool {
    in_ranges(unicode_tables::DECIMAL, u32::from(c))
}

/// `str.isdigit()` Python untuk satu karakter (`_PyUnicode_IsDigit`: decimal ditambah digit seperti superskrip
/// `²` dan angka berlingkar `①`).
pub fn py_isdigit(c: char) -> bool {
    in_ranges(unicode_tables::DIGIT, u32::from(c))
}

/// `str.isnumeric()` Python untuk satu karakter (`_PyUnicode_IsNumeric`: digit ditambah pecahan `½`, angka Romawi,
/// CJK `五`, dan seterusnya).
pub fn py_isnumeric(c: char) -> bool {
    in_ranges(unicode_tables::NUMERIC, u32::from(c))
}

/// `str.isalnum()` Python untuk satu karakter (`Py_UNICODE_ISALNUM` = isalpha atau isdecimal atau isdigit atau
/// isnumeric).
pub fn py_isalnum(c: char) -> bool {
    py_isalpha(c) || py_isdecimal(c) || py_isdigit(c) || py_isnumeric(c)
}

/// `\w` pola `str` modul `re` (bawaan Unicode; `SRE_UNI_IS_WORD` = `Py_UNICODE_ISALNUM(ch) || ch == '_'`), mis.
/// `[\W]` di `frappe/database/schema.py:validate_column_name` dan `DEPENDS_ON_PATTERN`
/// (`core/doctype/doctype/doctype.py`). Bukan `\w` crate `regex` (properti Unicode `Alphabetic`, `M`, `Pc`,
/// `Join_Control`, versi Unicode crate).
pub fn py_word_char(c: char) -> bool {
    c == '_' || py_isalnum(c)
}

/// `s.isalpha()` Python untuk teks: tidak kosong dan semua karakter [`py_isalpha`].
pub fn py_str_isalpha(s: &str) -> bool {
    !s.is_empty() && s.chars().all(py_isalpha)
}

/// `s.isdigit()` Python untuk teks: tidak kosong dan semua karakter [`py_isdigit`].
pub fn py_str_isdigit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(py_isdigit)
}

/// `s.isalnum()` Python untuk teks: tidak kosong dan semua karakter [`py_isalnum`].
pub fn py_str_isalnum(s: &str) -> bool {
    !s.is_empty() && s.chars().all(py_isalnum)
}

/// Kebenaran (truthiness) nilai JSON seperti `bool(x)` Python.
pub fn truthy(v: &serde_json::Value) -> bool {
    use serde_json::Value as J;
    match v {
        J::Null => false,
        J::Bool(b) => *b,
        J::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        J::String(s) => !s.is_empty(),
        J::Array(a) => !a.is_empty(),
        J::Object(o) => !o.is_empty(),
    }
}

/// `cint(x)` Frappe untuk nilai JSON: angka dipotong ke int, string di-parse (`"3"`, `" 3 "`, `"3.7"` → 3),
/// selain itu 0.
pub fn cint(v: &serde_json::Value) -> i64 {
    use serde_json::Value as J;
    match v {
        J::Bool(b) => i64::from(*b),
        J::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64))
            .unwrap_or(0),
        J::String(s) => cint_str(s),
        _ => 0,
    }
}

/// `cint(s)` (`utils/data.py`) untuk teks: `int(s)`, lalu `int(float(s))`, gagal -> 0. Hasil di luar i64 jenuh ke
/// `i64::MIN`/`i64::MAX`, sehingga tanda dan "bukan nol" sama dengan `int` Python tak terbatas. Ini berlaku juga untuk
/// teks bilangan bulat sah 310..4.300 digit: dulu nilainya 0 karena `int()` gagal di i64 lalu `float(s)` = inf
/// (K-M5-63 c; field Check `'1'*400` kini 1 seperti oracle). Pemakai yang nilai tepatnya terlihat dari luar memakai
/// [`cint_str_big`] dan menjawab D-4 S-DOC-20 untuk [`PyInt::Big`].
pub fn cint_str(s: &str) -> i64 {
    cint_str_big(s).saturating_i64()
}

/// Hasil `cint(x)` sebagai bilangan bulat Python tanpa batas: muat di i64, atau teks desimal kanonis (tanda `-`
/// bila negatif, tanpa nol di depan) untuk nilai di luar i64. Dipakai di tempat nilai di luar i64 terlihat dari
/// luar, mis. `LIMIT`/`OFFSET` yang ditulis pypika apa adanya ke SQL (QRY-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PyInt {
    Small(i64),
    Big(String),
}

impl PyInt {
    /// Nilai positif lebih besar dari `u64::MAX` (literal yang ditolak MariaDB sebagai `BIGINT UNSIGNED`).
    pub fn exceeds_u64(&self) -> bool {
        match self {
            PyInt::Small(_) => false,
            PyInt::Big(s) => !s.starts_with('-') && s.parse::<u64>().is_err(),
        }
    }

    /// i64 dengan saturasi (perilaku [`cint`]).
    pub fn saturating_i64(&self) -> i64 {
        match self {
            PyInt::Small(i) => *i,
            PyInt::Big(s) if s.starts_with('-') => i64::MIN,
            PyInt::Big(_) => i64::MAX,
        }
    }

    /// Teks desimal (`str(int)` Python).
    pub fn text(&self) -> String {
        match self {
            PyInt::Small(i) => i.to_string(),
            PyInt::Big(s) => s.clone(),
        }
    }

    /// `self + 1` tanpa batas (mis. `limit + 1` di `api/v2.py:document_list`, RULE2-4).
    pub fn plus_one(&self) -> PyInt {
        let text = match self {
            PyInt::Small(i) => match i.checked_add(1) {
                Some(v) => return PyInt::Small(v),
                None => decimal_inc(&i.to_string()),
            },
            PyInt::Big(s) => match s.strip_prefix('-') {
                // -(m) + 1 = -(m - 1); `m` di sini > 2^63 sehingga tidak pernah nol.
                Some(m) => format!("-{}", decimal_dec(m)),
                None => decimal_inc(s),
            },
        };
        match text.parse::<i64>() {
            Ok(i) => PyInt::Small(i),
            Err(_) => PyInt::Big(text),
        }
    }
}

/// Tambah satu pada teks digit desimal tanpa tanda.
fn decimal_inc(digits: &str) -> String {
    let mut out: Vec<u8> = digits.bytes().collect();
    for d in out.iter_mut().rev() {
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            return String::from_utf8_lossy(&out).into_owned();
        }
    }
    format!("1{}", String::from_utf8_lossy(&out))
}

/// Kurangi satu dari teks digit desimal tanpa tanda yang lebih besar dari nol (nol di depan dibuang).
fn decimal_dec(digits: &str) -> String {
    let mut out: Vec<u8> = digits.bytes().collect();
    for d in out.iter_mut().rev() {
        if *d == b'0' {
            *d = b'9';
        } else {
            *d -= 1;
            break;
        }
    }
    let s = String::from_utf8_lossy(&out).into_owned();
    let trimmed = s.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// `cint(x)` untuk nilai JSON tanpa saturasi ([`PyInt`]).
pub fn cint_big(v: &serde_json::Value) -> PyInt {
    use serde_json::Value as J;
    match v {
        J::Bool(b) => PyInt::Small(i64::from(*b)),
        J::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => PyInt::Small(i),
            (None, Some(u), _) => PyInt::Big(u.to_string()),
            (None, None, Some(f)) => py_int_from_float(f).unwrap_or(PyInt::Small(0)),
            _ => PyInt::Small(0),
        },
        J::String(s) => cint_str_big(s),
        _ => PyInt::Small(0),
    }
}

/// `cint(s)` untuk teks tanpa saturasi: `int(s)` (sampai [`PY_INT_MAX_STR_DIGITS`] digit), lalu `int(float(s))`,
/// gagal -> 0. Teks lebih dari 4.300 digit jatuh ke `float` seperti Python (G3A-1): nilai sebesar itu menjadi `inf` lalu
/// 0, nol di depan memberi nilai `float` yang dibulatkan.
pub fn cint_str_big(s: &str) -> PyInt {
    if let Some(digits) = py_int_digits(s) {
        return match digits.parse::<i64>() {
            Ok(i) => PyInt::Small(i),
            Err(_) => PyInt::Big(digits),
        };
    }
    py_float_str(s)
        .and_then(py_int_from_float)
        .unwrap_or(PyInt::Small(0))
}

/// `int(f)` Python untuk float hingga: nilai bulat persis (`int(1e20)` = `100000000000000000000`); None untuk
/// `inf`/`nan` (`OverflowError`/`ValueError`, ditelan `cint`).
fn py_int_from_float(f: f64) -> Option<PyInt> {
    if !f.is_finite() {
        return None;
    }
    let t = f.trunc();
    if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&t) {
        return Some(PyInt::Small(t as i64));
    }
    // `{:.0}` mencetak nilai desimal persis f64 (sudah bulat di rentang ini).
    Some(PyInt::Big(format!("{t:.0}")))
}

/// `int()` Python menolak teks bilangan bulat (basis 10) yang lebih dari 4.300 digit dengan `ValueError`
/// (`sys.int_info.default_max_str_digits`; oracle Python 3.14.8 tanpa `PYTHONINTMAXSTRDIGITS`/`-X int_max_str_digits`,
/// review G3 G3A-1). Digit dihitung sesudah tanda, spasi tepi, dan `_` dibuang, termasuk nol di depan
/// (`Objects/longobject.c:long_from_string_base`). Dipakai juga pemindai `json.loads` ([`crate::html::json_py`]).
pub const PY_INT_MAX_STR_DIGITS: usize = 4300;

/// Teks desimal kanonis `int(s)` (basis 10, sampai [`PY_INT_MAX_STR_DIGITS`] digit), atau None bila `int(s)` gagal.
fn py_int_digits(s: &str) -> Option<String> {
    let ascii = to_ascii_decimal(s)?;
    let cleaned = strip_digit_underscores(ascii.trim())?;
    let (neg, digits) = match cleaned.as_bytes().first() {
        Some(b'-') => (true, &cleaned[1..]),
        Some(b'+') => (false, &cleaned[1..]),
        _ => (false, cleaned.as_str()),
    };
    if digits.is_empty()
        || digits.len() > PY_INT_MAX_STR_DIGITS
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let body = digits.trim_start_matches('0');
    Some(match (body.is_empty(), neg) {
        (true, _) => "0".to_owned(),
        (false, true) => format!("-{body}"),
        (false, false) => body.to_owned(),
    })
}

/// Digit `0` setiap blok digit desimal Unicode non-ASCII (kategori Nd, `unicodedata.decimal`), Unicode 16.0
/// seperti Python 3.14 di oracle. Setiap blok berisi sepuluh code point berurutan bernilai 0-9 (dicek terhadap
/// oracle: 75 blok, 750 code point).
const DECIMAL_ZEROS: [u32; 75] = [
    0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xDE6,
    0xE50, 0xED0, 0xF20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50,
    0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10,
    0x104A0, 0x10D30, 0x10D40, 0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0, 0x11450, 0x114D0,
    0x11650, 0x116C0, 0x116D0, 0x116DA, 0x11730, 0x118E0, 0x11950, 0x11BF0, 0x11C50, 0x11D50,
    0x11DA0, 0x11F50, 0x16130, 0x16A60, 0x16AC0, 0x16B50, 0x16D70, 0x1CCF0, 0x1D7CE, 0x1D7D8,
    0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E5F1, 0x1E950, 0x1FBF0,
];

/// `Py_UNICODE_TODECIMAL(ch)` untuk `ch` non-ASCII: nilai digit desimal Unicode, None bila bukan digit.
fn unicode_decimal(c: char) -> Option<u8> {
    let cp = u32::from(c);
    let i = DECIMAL_ZEROS.partition_point(|&z| z <= cp).checked_sub(1)?;
    let d = cp - DECIMAL_ZEROS[i];
    u8::try_from(d).ok().filter(|d| *d < 10)
}

/// `_PyUnicode_TransformDecimalAndSpaceToASCII(s)`, langkah pertama `int(str)` dan `float(str)` Python: teks ASCII
/// dikembalikan apa adanya; selain itu karakter < U+007F tetap, spasi Unicode (`str.isspace`, sama dengan
/// `char::is_whitespace` untuk non-ASCII) menjadi `' '`, digit desimal Unicode menjadi digit ASCII, dan karakter
/// lain membuat teks tidak valid (CPython menulis `?` lalu berhenti, sehingga parse pasti gagal): None.
pub fn to_ascii_decimal(s: &str) -> Option<Cow<'_, str>> {
    if s.is_ascii() {
        return Some(Cow::Borrowed(s));
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if u32::from(c) < 0x7f {
            out.push(c);
        } else if c.is_whitespace() {
            out.push(' ');
        } else {
            out.push(char::from(b'0' + unicode_decimal(c)?));
        }
    }
    Some(Cow::Owned(out))
}

/// `float(s)` Python untuk `str`: digit desimal dan spasi Unicode dinormalkan ([`to_ascii_decimal`]), spasi di
/// tepi diabaikan, `_` hanya di antara digit, `inf`/`nan`.
pub fn py_float_str(s: &str) -> Option<f64> {
    let ascii = to_ascii_decimal(s)?;
    let t = ascii.trim();
    if t.is_empty() {
        return None;
    }
    let cleaned = strip_digit_underscores(t)?;
    let lower = cleaned.to_ascii_lowercase();
    let unsigned = lower.trim_start_matches(['+', '-']);
    if !matches!(unsigned, "inf" | "infinity" | "nan")
        && !unsigned
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-'))
    {
        return None;
    }
    cleaned.parse::<f64>().ok()
}

/// `int(s)` Python untuk `str` (basis 10): digit desimal dan spasi Unicode dinormalkan ([`to_ascii_decimal`]),
/// tanda opsional, digit dengan `_` di antara digit, paling banyak [`PY_INT_MAX_STR_DIGITS`] digit (G3A-1; nol di depan
/// ikut dihitung, jadi `"0"*4300+"5"` gagal seperti `int()` Python dan `cint` jatuh ke `float`).
pub fn py_int_str(s: &str) -> Option<i64> {
    let ascii = to_ascii_decimal(s)?;
    let t = ascii.trim();
    let cleaned = strip_digit_underscores(t)?;
    let digits = cleaned.trim_start_matches(['+', '-']);
    if digits.is_empty()
        || digits.len() > PY_INT_MAX_STR_DIGITS
        || !digits.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    cleaned.parse::<i64>().ok()
}

/// Buang `_` yang diapit digit (PEP 515); `_` di tempat lain membuat literal tidak valid.
fn strip_digit_underscores(s: &str) -> Option<String> {
    if !s.contains('_') {
        return Some(s.to_owned());
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            let before = i.checked_sub(1).and_then(|j| chars.get(j));
            let after = chars.get(i + 1);
            if !(before.is_some_and(char::is_ascii_digit)
                && after.is_some_and(char::is_ascii_digit))
            {
                return None;
            }
            continue;
        }
        out.push(c);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn splitlines_seperti_python() {
        assert_eq!(splitlines("a\nb"), ["a", "b"]);
        assert_eq!(splitlines("a\r\nb\n"), ["a", "b"]);
        assert_eq!(splitlines("a\n\nb"), ["a", "", "b"]);
        assert_eq!(splitlines("a\u{2028}b\u{0b}c"), ["a", "b", "c"]);
        assert!(splitlines("").is_empty());
    }

    #[test]
    fn cint_seperti_frappe() {
        assert_eq!(cint_str(" 3 "), 3);
        assert_eq!(cint_str("3.7"), 3);
        assert_eq!(cint_str("x"), 0);
        assert_eq!(cint_str("1_000"), 1000);
        assert_eq!(cint_str("inf"), 0);
        assert_eq!(cint_str("\u{ff11}\u{ff10}"), 10);
        assert_eq!(cint(&serde_json::json!(true)), 1);
    }

    /// DOC-4: `str.strip()` memangkas `\x1c`-`\x1f` (oracle: `"\x1cX\x1f".strip() == "X"`), juga spasi Unicode.
    #[test]
    fn strip_seperti_python() {
        assert_eq!(py_strip("\u{1c}"), "");
        assert_eq!(py_strip("Closed\u{1f}"), "Closed");
        assert_eq!(py_strip("\u{1d} a b\u{3000}\u{85}"), "a b");
        assert_eq!(
            py_strip("\u{200b}x"),
            "\u{200b}x",
            "U+200B bukan spasi Python"
        );
        assert!(is_py_space('\u{1e}') && !'\u{1e}'.is_whitespace());
        assert!(!is_py_space('\u{180e}'));
    }

    /// RULE2-4: `limit + 1` Python tanpa batas.
    #[test]
    fn plus_one_tanpa_batas() {
        assert_eq!(PyInt::Small(20).plus_one(), PyInt::Small(21));
        assert_eq!(PyInt::Small(-1).plus_one(), PyInt::Small(0));
        assert_eq!(
            PyInt::Small(i64::MAX).plus_one(),
            PyInt::Big("9223372036854775808".into())
        );
        let u = cint_str_big("18446744073709551615").plus_one();
        assert_eq!(u, PyInt::Big("18446744073709551616".into()));
        assert!(u.exceeds_u64());
        assert!(
            !cint_str_big("18446744073709551614")
                .plus_one()
                .exceeds_u64()
        );
        assert_eq!(
            PyInt::Big("99999999999999999999".into()).plus_one(),
            PyInt::Big("100000000000000000000".into())
        );
        assert_eq!(
            PyInt::Big("-9223372036854775809".into()).plus_one(),
            PyInt::Small(i64::MIN)
        );
        assert_eq!(
            PyInt::Big("-100000000000000000000".into()).plus_one(),
            PyInt::Big("-99999999999999999999".into())
        );
        assert_eq!(u.text(), "18446744073709551616");
        assert_eq!(PyInt::Small(-5).text(), "-5");
    }

    /// QRY-3: `cint` tanpa saturasi untuk LIMIT/OFFSET (nilai `int()` Python dicek di oracle).
    /// G3A-1: batas 4.300 digit `int()` Python (nilai harapan dari Python 3.10.12 host dan oracle 3.14.8, review G3).
    #[test]
    fn batas_digit_int_python() {
        let ones = |n: usize| "1".repeat(n);
        assert_eq!(cint_str_big(&ones(4300)), PyInt::Big(ones(4300)));
        assert_eq!(cint_str_big(&ones(4301)), PyInt::Small(0));
        assert_eq!(
            cint_str_big(&format!("-{}", ones(4300))),
            PyInt::Big(format!("-{}", ones(4300)))
        );
        assert_eq!(cint_str_big(&format!("-{}", ones(4301))), PyInt::Small(0));
        assert_eq!(
            cint_str_big(&format!("+{}", ones(4300))),
            PyInt::Big(ones(4300))
        );
        assert_eq!(
            cint_str_big(&format!(" {} ", ones(4300))),
            PyInt::Big(ones(4300))
        );
        assert_eq!(
            cint_str_big(&format!("{}1", "0".repeat(4300))),
            PyInt::Small(1)
        );
        assert_eq!(
            cint_str_big(&format!("{}1", "0".repeat(4299))),
            PyInt::Small(1)
        );
        // Nol di depan ikut dihitung: `int()` gagal, `float` membulatkan.
        assert_eq!(
            cint_str_big(&format!("{}12345678901234567890123", "0".repeat(4300))),
            PyInt::Big("12345678901234567741440".into())
        );
        // `_` tidak dihitung.
        assert_eq!(
            cint_str_big(&format!("{}1", "1_".repeat(4299))),
            PyInt::Big(ones(4300))
        );
        assert_eq!(
            cint_str_big(&format!("{}1", "1_".repeat(4300))),
            PyInt::Small(0)
        );
        // Digit Unicode dihitung sesudah dinormalkan.
        assert_eq!(cint_str_big(&"\u{661}".repeat(4301)), PyInt::Small(0));
        assert_eq!(
            cint_str_big(&"\u{661}".repeat(4300)),
            PyInt::Big(ones(4300))
        );
        // Jalur i64 (`cint`): `int()` gagal lalu `float`.
        assert_eq!(py_int_str(&format!("{}5", "0".repeat(4299))), Some(5));
        assert_eq!(py_int_str(&format!("{}5", "0".repeat(4300))), None);
        assert_eq!(
            cint_str(&format!("{}12345678901234567", "0".repeat(4300))),
            12_345_678_901_234_568
        );
        assert_eq!(cint_str(&ones(4301)), 0);
        assert_eq!(cint(&serde_json::Value::String(ones(4301))), 0);
        assert_eq!(
            cint_big(&serde_json::Value::String(ones(4301))),
            PyInt::Small(0)
        );
    }

    /// K-M5-63 c: teks bilangan bulat sah 310..4.300 digit adalah `int` Python besar bukan nol (`cint('1'*400)` di
    /// oracle), bukan `int(float(s))` = inf -> 0. Jalur i64 jenuh dengan tanda yang sama, seperti 20..309 digit.
    #[test]
    fn cint_i64_jenuh_untuk_int_besar() {
        let ones = |n: usize| "1".repeat(n);
        assert_eq!(cint_str(&ones(400)), i64::MAX);
        assert_eq!(cint_str(&format!("-{}", ones(400))), i64::MIN);
        assert_eq!(cint_str(&ones(310)), i64::MAX);
        assert_eq!(cint_str(&ones(309)), i64::MAX);
        assert_eq!(cint_str(&"9".repeat(4300)), i64::MAX);
        assert_eq!(cint_str(&format!(" +{} ", "9".repeat(4300))), i64::MAX);
        assert_eq!(cint_str(&format!("{}1", "1_".repeat(399))), i64::MAX);
        assert_eq!(cint_str(&"\u{661}".repeat(400)), i64::MAX);
        assert_eq!(cint_str("9223372036854775807"), i64::MAX);
        assert_eq!(cint_str("9223372036854775808"), i64::MAX);
        assert_eq!(cint_str("-9223372036854775808"), i64::MIN);
        assert_eq!(cint_str("-9223372036854775809"), i64::MIN);
        assert_eq!(cint(&serde_json::Value::String(ones(400))), i64::MAX);
        // Batas lain tetap: nol di depan, lebih dari 4.300 digit (`float` = inf -> 0), float tak hingga.
        assert_eq!(cint_str(&format!("{}1", "0".repeat(399))), 1);
        assert_eq!(cint_str(&"0".repeat(400)), 0);
        assert_eq!(cint_str(&ones(4301)), 0);
        assert_eq!(cint_str("1e400"), 0);
        assert_eq!(cint_str("-1e400"), 0);
        assert_eq!(cint_str("1e300"), i64::MAX);
    }

    #[test]
    fn cint_big_seperti_python() {
        use serde_json::json;
        assert_eq!(cint_str_big("0_1"), PyInt::Small(1));
        assert_eq!(cint_str_big("\u{661}"), PyInt::Small(1));
        assert_eq!(cint_str_big(" 007 "), PyInt::Small(7));
        assert_eq!(cint_str_big("-0"), PyInt::Small(0));
        let big = cint_str_big("99999999999999999999");
        assert_eq!(big, PyInt::Big("99999999999999999999".into()));
        assert!(big.exceeds_u64());
        assert_eq!(big.saturating_i64(), i64::MAX);
        let u = cint_str_big("18446744073709551615");
        assert!(!u.exceeds_u64());
        assert_eq!(u.saturating_i64(), i64::MAX);
        assert!(cint_str_big("18446744073709551616").exceeds_u64());
        assert_eq!(
            cint_str_big("+000_123456789012345678901"),
            PyInt::Big("123456789012345678901".into())
        );
        let neg = cint_str_big("-99999999999999999999");
        assert!(!neg.exceeds_u64());
        assert_eq!(neg.saturating_i64(), i64::MIN);
        assert_eq!(
            cint_str_big("1e20"),
            PyInt::Big("100000000000000000000".into())
        );
        assert_eq!(
            cint_str_big("1e19"),
            PyInt::Big("10000000000000000000".into())
        );
        assert_eq!(cint_str_big("1e400"), PyInt::Small(0), "int(inf) gagal");
        assert_eq!(cint_str_big("nan"), PyInt::Small(0));
        assert_eq!(cint_str_big("x"), PyInt::Small(0));
        assert_eq!(cint_big(&json!(18446744073709551615u64)), u);
        assert_eq!(
            cint_big(&json!(1e20)),
            PyInt::Big("100000000000000000000".into())
        );
        assert_eq!(cint_big(&json!(2.9)), PyInt::Small(2));
        assert_eq!(cint_big(&json!(true)), PyInt::Small(1));
        // cint lama tetap: saturasi.
        assert_eq!(cint_str("99999999999999999999"), i64::MAX);
    }

    /// Hasil `int()`/`float()` Python 3.14 oracle untuk teks non-ASCII (DOC-3).
    #[test]
    fn digit_dan_spasi_unicode_seperti_python() {
        assert_eq!(py_int_str("\u{ff11}\u{ff12}\u{ff13}"), Some(123));
        assert_eq!(py_float_str("\u{661}\u{662}.5"), Some(12.5));
        assert_eq!(py_float_str(" \u{a0}1e\u{662} "), Some(100.0));
        assert_eq!(py_int_str("\u{ff11}_\u{ff12}"), Some(12));
        assert_eq!(py_int_str("\u{661}\u{662}_\u{663}"), Some(123));
        assert_eq!(py_int_str("\u{2003}\u{ff15}\u{2003}"), Some(5));
        assert_eq!(py_int_str("\u{85}12"), Some(12));
        assert_eq!(py_float_str("\u{1D7CE}\u{1D7D9}"), Some(1.0));
        assert_eq!(py_int_str("\u{1FBF9}"), Some(9));
        // Ditolak Python: spasi di tengah, kontrol ASCII \x1c, tanda dan titik full-width.
        assert_eq!(py_int_str("1\u{2000}2"), None);
        assert_eq!(py_float_str("1\u{2000}2"), None);
        assert_eq!(py_int_str("\x1c12"), None);
        assert_eq!(py_float_str("\x1c12"), None);
        assert_eq!(py_int_str("\u{ff0b}5"), None);
        assert_eq!(py_float_str("\u{ff0d}5"), None);
        assert_eq!(py_float_str("\u{ff15}\u{ff0e}5"), None);
        assert_eq!(py_float_str("\u{bd}"), None, "No, bukan Nd");
        assert_eq!(py_int_str("\u{b2}"), None, "superskrip bukan Nd");
    }

    /// sha256 atas `b"1"`/`b"0"` per code point U+0000..U+10FFFF (surrogate: bukan `char`, jadi `b"0"`, sama dengan
    /// CPython karena kategori `Cs`), format digest `gen_unicode_tables.py`.
    fn digest_of(pred: impl Fn(char) -> bool) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        let mut buf = Vec::with_capacity(0x11_0000);
        for cp in 0..0x11_0000u32 {
            let f = char::from_u32(cp).is_some_and(&pred);
            buf.push(if f { b'1' } else { b'0' });
        }
        h.update(&buf);
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Plan bagian 3.2 S13: predikat dibandingkan dengan CPython oracle untuk semua code point (digest dihitung
    /// CPython per code point, terpisah dari rentang; `\w` lewat `re.fullmatch`, jadi rumus `SRE_UNI_IS_WORD` ikut
    /// terbukti).
    #[test]
    fn tabel_unicode_sama_dengan_cpython() {
        use unicode_tables as t;
        assert_eq!((PY_VERSION, PY_UNIDATA_VERSION), ("3.14.8", "16.0.0"));
        assert_eq!(digest_of(py_isalpha), t::SHA256_ALPHA, "isalpha");
        assert_eq!(digest_of(py_isdecimal), t::SHA256_DECIMAL, "isdecimal");
        assert_eq!(digest_of(py_isdigit), t::SHA256_DIGIT, "isdigit");
        assert_eq!(digest_of(py_isnumeric), t::SHA256_NUMERIC, "isnumeric");
        assert_eq!(digest_of(py_isalnum), t::SHA256_ALNUM, "isalnum");
        assert_eq!(digest_of(py_word_char), t::SHA256_WORD, "re \\w");
        for table in [t::ALPHA, t::DECIMAL, t::DIGIT, t::NUMERIC] {
            assert!(table.iter().all(|&(a, b)| a <= b && b < 0x11_0000));
            assert!(
                table.windows(2).all(|w| w[0].1 + 1 < w[1].0),
                "terurut, tidak bertumpuk, tidak bersebelahan"
            );
        }
    }

    /// Titik beda Python vs Rust yang terlihat dari luar (fieldname Custom Field `set_fieldname`,
    /// `validate_column_name`).
    #[test]
    fn predikat_unicode_beda_dari_rust() {
        // Tanda gabung Mn: `Alphabetic` di Rust, bukan alpha/\w di Python (dicek di oracle: "câmpo" NFD).
        assert!('\u{345}'.is_alphabetic() && !py_isalpha('\u{345}') && !py_word_char('\u{345}'));
        assert!(!py_word_char('\u{301}'));
        // Nl: angka Romawi, Rust alphabetic, Python numeric (jadi \w) tetapi bukan alpha.
        assert!('\u{216B}'.is_alphabetic() && !py_isalpha('\u{216B}'));
        assert!(py_isnumeric('\u{216B}') && py_word_char('\u{216B}') && !py_isdigit('\u{216B}'));
        // Superskrip: digit bukan decimal; pecahan: numeric bukan digit.
        assert!(py_isdigit('\u{b2}') && !py_isdecimal('\u{b2}'));
        assert!(py_isnumeric('\u{bd}') && !py_isdigit('\u{bd}'));
        // CJK `五`: alpha (Lo) sekaligus numeric.
        assert!(py_isalpha('\u{4E94}') && py_isnumeric('\u{4E94}'));
        // ZWNJ: `\w` crate regex (Join_Control), bukan `\w` Python.
        assert!(!py_word_char('\u{200C}'));
        assert!(py_isalpha('\u{aa}') && py_isalpha('\u{540D}') && py_isalpha('\u{e2}'));
        assert!(py_word_char('_') && !py_isalnum('_') && !py_word_char('-'));
        assert!(py_str_isalpha("câmpo") && !py_str_isalpha("") && !py_str_isalpha("a1"));
        assert!(py_str_isdigit("\u{b2}3") && py_str_isalnum("名前1") && !py_str_isalnum("a_b"));
        // Digit decimal Unicode untuk int()/float() (DECIMAL_ZEROS) sama dengan tabel CPython.
        for cp in 0x80..0x11_0000u32 {
            if let Some(c) = char::from_u32(cp) {
                assert_eq!(unicode_decimal(c).is_some(), py_isdecimal(c), "U+{cp:04X}");
            }
        }
    }

    #[test]
    fn tabel_digit_unicode() {
        for &z in &DECIMAL_ZEROS {
            for d in 0..10u8 {
                let c = char::from_u32(z + u32::from(d)).unwrap();
                assert_eq!(unicode_decimal(c), Some(d), "U+{:04X}", z + u32::from(d));
            }
        }
        assert_eq!(unicode_decimal('\u{65F}'), None);
        assert_eq!(unicode_decimal('\u{66A}'), None);
        assert!(DECIMAL_ZEROS.windows(2).all(|w| w[1] >= w[0] + 10));
    }
}
