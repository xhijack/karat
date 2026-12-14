//! Semantik string dan `re` CPython yang dipakai zxcvbn-python 4.5.0.
//!
//! - Indeks per code point (`str` Python), jadi password diolah sebagai `[char]`.
//! - `str.lower()` (pemetaan penuh, termasuk `İ` -> `i̇` dan sigma akhir) = `str::to_lowercase` Rust; `str.isupper()`
//!   dan `str.islower()` satu karakter = properti turunan `Uppercase`/`Lowercase` = `char::is_uppercase`/
//!   `is_lowercase`. Selisih hanya bila versi Unicode std Rust berbeda dari Python oracle (16.0.0) untuk karakter
//!   baru (handoff-s06 "Upstream map").
//! - `\d` (`str.isdecimal`), `\s` (`str.isspace`), dan `int()` dari tabel terbangkit `data/unicode.json`.
//! - `re.match` dengan pola berjangkar `^...$`: `$` juga cocok sebelum `\n` terakhir.

use crate::data::Data;

pub(crate) fn lower(s: &[char]) -> Vec<char> {
    let st: String = s.iter().collect();
    st.to_lowercase().chars().collect()
}

pub(crate) fn to_string(s: &[char]) -> String {
    s.iter().collect()
}

/// `re.match(r'^[X]+$', s)` untuk kelas karakter `pred`.
pub(crate) fn anchored_plus(s: &[char], pred: impl Fn(char) -> bool) -> bool {
    let all = |t: &[char]| !t.is_empty() && t.iter().all(|&c| pred(c));
    all(s) || (s.last() == Some(&'\n') && all(&s[..s.len() - 1]))
}

pub(crate) fn is_ascii_upper(c: char) -> bool {
    c.is_ascii_uppercase()
}

pub(crate) fn is_ascii_lower(c: char) -> bool {
    c.is_ascii_lowercase()
}

/// `scoring.py:START_UPPER` `^[A-Z][^A-Z]+$`.
pub(crate) fn start_upper(s: &[char]) -> bool {
    s.first().is_some_and(|&c| is_ascii_upper(c)) && anchored_plus(&s[1..], |c| !is_ascii_upper(c))
}

/// `scoring.py:END_UPPER` `^[^A-Z]+[A-Z]$`.
pub(crate) fn end_upper(s: &[char]) -> bool {
    let check = |t: &[char]| {
        t.len() >= 2
            && t.last().is_some_and(|&c| is_ascii_upper(c))
            && t[..t.len() - 1].iter().all(|&c| !is_ascii_upper(c))
    };
    check(s) || (s.last() == Some(&'\n') && check(&s[..s.len() - 1]))
}

/// `scoring.py:ALL_UPPER` `^[^a-z]+$`.
pub(crate) fn all_upper(s: &[char]) -> bool {
    anchored_plus(s, |c| !is_ascii_lower(c))
}

/// `scoring.py:ALL_LOWER` `^[^A-Z]+$`.
pub(crate) fn all_lower(s: &[char]) -> bool {
    anchored_plus(s, |c| !is_ascii_upper(c))
}

impl Data {
    /// Nilai `unicodedata.decimal(c)` bila `c.isdecimal()` (`\d` regex `str`).
    pub(crate) fn decimal_value(&self, c: char) -> Option<u32> {
        let cp = c as u32;
        let idx = self.decimal.partition_point(|&(start, _, _)| start <= cp);
        let &(start, end, v) = self.decimal.get(idx.checked_sub(1)?)?;
        (cp >= start && cp <= end).then(|| v + (cp - start))
    }

    pub(crate) fn is_decimal(&self, c: char) -> bool {
        self.decimal_value(c).is_some()
    }

    /// `c.isspace()` (`\s` regex `str`, strip `int()`).
    pub(crate) fn is_space(&self, c: char) -> bool {
        self.space.binary_search(&(c as u32)).is_ok()
    }

    /// `int(s)` untuk teks digit desimal Unicode berspasi di tepi (tanpa tanda/garis bawah: tidak pernah muncul di
    /// pemanggil zxcvbn). `Err(repr)` = `ValueError: invalid literal for int() with base 10: <repr>`.
    pub(crate) fn py_int(&self, s: &[char]) -> Result<i64, String> {
        let mut a = 0;
        let mut b = s.len();
        while a < b && self.is_space(s[a]) {
            a += 1;
        }
        while b > a && self.is_space(s[b - 1]) {
            b -= 1;
        }
        let core = &s[a..b];
        if core.is_empty() {
            return Err(py_repr_str(s));
        }
        let mut v: i64 = 0;
        for &c in core {
            let d = self.decimal_value(c).ok_or_else(|| py_repr_str(s))?;
            v = v.saturating_mul(10).saturating_add(i64::from(d));
        }
        Ok(v)
    }
}

/// `repr(str)` CPython untuk pesan `ValueError` (kutip tunggal kecuali teks memuat `'` tanpa `"`; escape `\n`,
/// `\r`, `\t`, `\\`, karakter tak tercetak ASCII `\xNN`).
pub(crate) fn py_repr_str(s: &[char]) -> String {
    let quote = if s.contains(&'\'') && !s.contains(&'"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for &c in s {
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
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn c(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn jangkar_dolar_sebelum_newline() {
        assert!(end_upper(&c("abC")));
        assert!(end_upper(&c("abC\n")));
        assert!(!end_upper(&c("C")));
        assert!(start_upper(&c("Ab")));
        assert!(start_upper(&c("A\n")));
        assert!(!start_upper(&c("AB")));
        assert!(all_upper(&c("AB1")));
        assert!(!all_upper(&c("aB")));
        assert!(all_lower(&c("ab\n")));
        assert!(!all_lower(&c("")));
    }

    #[test]
    fn lower_penuh() {
        assert_eq!(lower(&c("İ")), c("i\u{307}"));
        assert_eq!(to_string(&lower(&c("ΟΔΟΣ"))), "οδος");
    }

    #[test]
    fn int_dan_desimal_unicode() {
        let d = crate::data::data().unwrap();
        assert_eq!(d.py_int(&c("١٩٩١")).unwrap(), 1991);
        assert_eq!(d.py_int(&c("12\n")).unwrap(), 12);
        assert_eq!(d.py_int(&c("\n")).unwrap_err(), "'\\n'");
        assert!(d.is_space('\u{1c}'));
        assert!(!d.is_decimal('²'));
    }
}
