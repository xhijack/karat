//! CPython string and `re` semantics that zxcvbn-python 4.5.0 uses.
//!
//! - Indexes are per code point (Python `str`), so the password is processed as `[char]`.
//! - `str.lower()` (full mapping, including `İ` -> `i̇` and the final sigma), `str.isupper()`, and `str.islower()` of
//!   one character come from the CPython tables of the oracle's Python (`data/unicode_case.json`, unidata 16.0.0; G1D-1
//!   review G1, K-M5-27), not from Rust std: std uses a newer Unicode, and the properties of existing characters can
//!   change (U+0295 `ʕ` is Ll in Unicode 16, Lo after that), which would make scores and the password policy differ
//!   from the oracle ([`Data::lower`], [`Data::is_upper`], [`Data::is_lower`]).
//! - `\d` (`str.isdecimal`), `\s` (`str.isspace`), and `int()` come from the generated tables `data/unicode.json`.
//! - `re.match` with patterns anchored as `^...$`: `$` also matches before a final `\n`.

use crate::data::{Data, in_ranges};

pub(crate) fn to_string(s: &[char]) -> String {
    s.iter().collect()
}

/// `re.match(r'^[X]+$', s)` for the character class `pred`.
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
    /// CPython `str.lower()` (`Objects/unicodeobject.c:lower_ucs4`): U+03A3 through `handle_capital_sigma`, other
    /// characters `_PyUnicode_ToLowerFull` from the table of the oracle's Python.
    pub(crate) fn lower(&self, s: &[char]) -> Vec<char> {
        let mut out = Vec::with_capacity(s.len());
        for (i, &c) in s.iter().enumerate() {
            if c == '\u{3a3}' {
                out.push(self.capital_sigma(s, i));
            } else if let Some(m) = self.case.lower_map.get(&c) {
                out.extend_from_slice(m);
            } else {
                out.push(c);
            }
        }
        out
    }

    /// `handle_capital_sigma`: `\p{cased}\p{case-ignorable}*U+03A3!(\p{case-ignorable}*\p{cased})` -> `ς`, otherwise
    /// `σ`.
    fn capital_sigma(&self, s: &[char], i: usize) -> char {
        let ignorable = |c: char| in_ranges(&self.case.case_ignorable, c);
        let cased = |c: char| in_ranges(&self.case.cased, c);
        let before = s[..i].iter().rev().find(|&&c| !ignorable(c));
        let mut final_sigma = before.is_some_and(|&c| cased(c));
        if final_sigma && i + 1 < s.len() {
            final_sigma = s[i + 1..]
                .iter()
                .find(|&&c| !ignorable(c))
                .is_none_or(|&c| !cased(c));
        }
        if final_sigma { '\u{3c2}' } else { '\u{3c3}' }
    }

    /// `c.isupper()` of one character (`Py_UNICODE_ISUPPER`).
    pub(crate) fn is_upper(&self, c: char) -> bool {
        in_ranges(&self.case.upper, c)
    }

    /// `c.islower()` of one character (`Py_UNICODE_ISLOWER`).
    pub(crate) fn is_lower(&self, c: char) -> bool {
        in_ranges(&self.case.lower, c)
    }

    /// Value of `unicodedata.decimal(c)` when `c.isdecimal()` (regex `\d` on `str`).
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

    /// `int(s)` for Unicode decimal digit text with whitespace at the ends (without a sign/underscore: never occurs in
    /// the zxcvbn callers). `Err(repr)` = `ValueError: invalid literal for int() with base 10: <repr>`.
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

/// CPython `repr(str)` for the `ValueError` message (single quotes unless the text contains `'` without `"`; escapes
/// `\n`, `\r`, `\t`, `\\`, unprintable ASCII characters `\xNN`).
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
    fn dollar_anchor_before_newline() {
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
    fn full_lower() {
        let d = crate::data::data().unwrap();
        assert_eq!(d.lower(&c("İ")), c("i\u{307}"));
        assert_eq!(to_string(&d.lower(&c("ΟΔΟΣ"))), "οδος");
        assert_eq!(to_string(&d.lower(&c("ΣΑ Σ"))), "σα σ");
        assert_eq!(to_string(&d.lower(&c("Σ"))), "σ");
        assert_eq!(to_string(&d.lower(&c("AΣ'"))), "aς'");
        assert_eq!(to_string(&d.lower(&c("AΣ'B"))), "aσ'b");
        assert_eq!(to_string(&d.lower(&c("1Σ"))), "1σ");
        assert!(
            d.is_lower('a') && d.is_upper('A') && !d.is_lower('1') && !d.is_upper('\u{10ffff}')
        );
    }

    /// G1D-1 (review G1): U+0295 `ʕ` has category Ll in unidata 16.0.0 of the oracle's Python (lower case, Cased), Lo
    /// in the Unicode that Rust std uses. Oracle: `"aʕBc"` uppercase_variations 4.0; `"kqjzvxwʕΣ".lower()` ends with a
    /// final sigma.
    #[test]
    fn casing_follows_oracle_python_unicode() {
        let d = crate::data::data().unwrap();
        assert!(d.is_lower('\u{295}'));
        assert!(!d.is_upper('\u{295}'));
        assert_eq!(to_string(&d.lower(&c("kqjzvxwʕΣ"))), "kqjzvxwʕς");
        assert_eq!(to_string(&d.lower(&c("aʕBc"))), "aʕbc");
    }

    /// G1D-1 (K-M5-27): Rust casing vs CPython of the oracle's Python for ALL code points (without surrogates), from
    /// the dump of `scripts/gen-zxcvbn-data.sh --check` (env `ZXCVBN_UNICODE_EXHAUSTIVE`; skipped without the env). Per
    /// line: `[cp, islower, isupper, lower(c), lower("A"+c+"Σ"), lower("1"+c+"Σ"), lower("Σ"+c), lower("aΣ"+c)]`.
    #[test]
    fn unicode_exhaustive_cpython() {
        let Ok(path) = std::env::var("ZXCVBN_UNICODE_EXHAUSTIVE") else {
            return;
        };
        let d = crate::data::data().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        let head: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let mut checked = 0usize;
        let mut diffs: Vec<String> = Vec::new();
        for line in lines {
            let row: Vec<serde_json::Value> = serde_json::from_str(line).unwrap();
            let ch = char::from_u32(row[0].as_u64().unwrap() as u32).unwrap();
            let s = |i: usize| row[i].as_str().unwrap().to_owned();
            let got = [
                (d.is_lower(ch) == row[1].as_bool().unwrap(), "islower"),
                (d.is_upper(ch) == row[2].as_bool().unwrap(), "isupper"),
                (to_string(&d.lower(&[ch])) == s(3), "lower(c)"),
                (to_string(&d.lower(&['A', ch, 'Σ'])) == s(4), "lower(A c Σ)"),
                (to_string(&d.lower(&['1', ch, 'Σ'])) == s(5), "lower(1 c Σ)"),
                (to_string(&d.lower(&['Σ', ch])) == s(6), "lower(Σ c)"),
                (to_string(&d.lower(&['a', 'Σ', ch])) == s(7), "lower(a Σ c)"),
            ];
            for (ok, what) in got {
                if !ok && diffs.len() < 20 {
                    diffs.push(format!("U+{:04X} {what}", ch as u32));
                }
            }
            checked += 1;
        }
        println!(
            "unicode_exhaustive: {checked} code points compared (unidata {}), {} differ",
            head["unidata_version"],
            diffs.len()
        );
        assert_eq!(checked, 0x110000 - 0x800);
        assert!(diffs.is_empty(), "{diffs:?}");
    }

    #[test]
    fn int_and_unicode_decimals() {
        let d = crate::data::data().unwrap();
        assert_eq!(d.py_int(&c("١٩٩١")).unwrap(), 1991);
        assert_eq!(d.py_int(&c("12\n")).unwrap(), 12);
        assert_eq!(d.py_int(&c("\n")).unwrap_err(), "'\\n'");
        assert!(d.is_space('\u{1c}'));
        assert!(!d.is_decimal('²'));
    }
}
