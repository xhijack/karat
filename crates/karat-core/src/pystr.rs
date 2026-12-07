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

/// `cint(s)` (`utils/data.py`) untuk teks: `int(s)`, lalu `int(float(s))`, gagal -> 0.
pub fn cint_str(s: &str) -> i64 {
    py_int_str(s)
        .or_else(|| {
            py_float_str(s)
                .filter(|f| f.is_finite())
                .map(|f| f.trunc() as i64)
        })
        .unwrap_or(0)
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
/// tanda opsional, digit dengan `_` di antara digit.
pub fn py_int_str(s: &str) -> Option<i64> {
    let ascii = to_ascii_decimal(s)?;
    let t = ascii.trim();
    let cleaned = strip_digit_underscores(t)?;
    let digits = cleaned.trim_start_matches(['+', '-']);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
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
