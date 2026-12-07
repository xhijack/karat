//! Utilitas string yang meniru semantik `str` Python di tempat yang hasilnya terlihat dari luar.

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

/// `cint` untuk teks: `int(float(s))` dengan fallback 0.
pub fn cint_str(s: &str) -> i64 {
    let t = s.trim();
    t.parse::<i64>()
        .ok()
        .or_else(|| {
            t.parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(|f| f.trunc() as i64)
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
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
        assert_eq!(cint(&serde_json::json!(true)), 1);
    }
}
