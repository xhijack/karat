//! The Python numbers that `dateutil/parser/_parser.py` uses: `int` (unlimited precision) and `decimal.Decimal`
//! (default context: precision 28, `ROUND_HALF_EVEN`, `InvalidOperation` trapped).
//!
//! Only the operations the parser reaches: `int(str)`, `Decimal(str)`, `int(Decimal)`, `Decimal % 1`, `60 * Decimal`,
//! and comparison with small numbers. Values in the parser are never negative except for the zone offset.

use crate::pystr::{PY_INT_MAX_STR_DIGITS, to_ascii_decimal};
use std::cmp::Ordering;
use std::fmt;

/// Saturation limit of `i128` values (36 digits). Larger values still compare correctly (always above the parser's
/// thresholds) and are printed from the text of their original digits.
const SAT: i128 = 1_000_000_000_000_000_000_000_000_000_000_000_000;

/// Python `int`. `exact` keeps the original digits if the value is saturated (used by `bad month number <n>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PyInt {
    v: i128,
    exact: Option<String>,
}

impl PyInt {
    pub(crate) fn small(v: i64) -> Self {
        Self {
            v: i128::from(v),
            exact: None,
        }
    }

    /// From ASCII digits (leading zeros allowed) and a sign.
    fn from_digits(negative: bool, digits: &str) -> Self {
        let trimmed = digits.trim_start_matches('0');
        let trimmed = if trimmed.is_empty() { "0" } else { trimmed };
        if trimmed.len() <= 36 {
            let mut v: i128 = 0;
            for b in trimmed.bytes() {
                v = v * 10 + i128::from(b - b'0');
            }
            Self {
                v: if negative { -v } else { v },
                exact: None,
            }
        } else {
            let text = if negative {
                format!("-{trimmed}")
            } else {
                trimmed.to_owned()
            };
            Self {
                v: if negative { -SAT } else { SAT },
                exact: Some(text),
            }
        }
    }

    /// The value (saturated at +-10^36).
    pub(crate) fn get(&self) -> i128 {
        self.v
    }

    /// Fits in a C `int` (argument `"i"` of `datetime.replace`); otherwise `OverflowError`.
    pub(crate) fn c_int(&self) -> Option<i32> {
        if self.exact.is_some() {
            return None;
        }
        i32::try_from(self.v).ok()
    }

    pub(crate) fn add(&self, n: i128) -> Self {
        if self.exact.is_some() {
            return self.clone();
        }
        Self {
            v: (self.v + n).clamp(-SAT, SAT),
            exact: None,
        }
    }

    pub(crate) fn mul(&self, n: i128) -> Self {
        if self.exact.is_some() {
            return self.clone();
        }
        Self {
            v: self.v.saturating_mul(n).clamp(-SAT, SAT),
            exact: None,
        }
    }

    pub(crate) fn cmp_i(&self, n: i128) -> Ordering {
        self.v.cmp(&n)
    }

    /// Python's `self % m` (non-negative result for a positive `m`), exact for saturated values too.
    pub(crate) fn rem_euclid(&self, m: u32) -> u32 {
        match &self.exact {
            None => u32::try_from(self.v.rem_euclid(i128::from(m))).unwrap_or(0),
            Some(text) => {
                let (neg, digits) = match text.strip_prefix('-') {
                    Some(d) => (true, d),
                    None => (false, text.as_str()),
                };
                let mut r: u64 = 0;
                for b in digits.bytes() {
                    r = (r * 10 + u64::from(b - b'0')) % u64::from(m);
                }
                let r = u32::try_from(r).unwrap_or(0);
                if neg && r != 0 { m - r } else { r }
            }
        }
    }
}

impl fmt::Display for PyInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.exact {
            Some(t) => f.write_str(t),
            None => write!(f, "{}", self.v),
        }
    }
}

/// Integer text that `_PyUnicode_TransformDecimalAndSpaceToASCII` has normalised, trimmed: an optional sign and then
/// digits with single `_` between digits (PEP 515).
fn split_sign_digits(t: &str) -> Option<(bool, String)> {
    let (neg, rest) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    if rest.is_empty() {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = String::with_capacity(rest.len());
    for (i, &b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            out.push(char::from(b));
        } else if b == b'_'
            && i > 0
            && bytes[i - 1].is_ascii_digit()
            && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
        {
            continue;
        } else {
            return None;
        }
    }
    Some((neg, out))
}

/// Python's `int(s)` (base 10). None = `ValueError` (including more than 4300 digits, `sys.int_info`).
pub(crate) fn py_int(s: &str) -> Option<PyInt> {
    let ascii = to_ascii_decimal(s)?;
    let t = ascii.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{0b}');
    let (neg, digits) = split_sign_digits(t)?;
    if digits.len() > PY_INT_MAX_STR_DIGITS {
        return None;
    }
    Some(PyInt::from_digits(neg, &digits))
}

/// Whether Python's `float(s)` succeeds (without its value): decimal digits (Unicode), `inf`/`infinity`/`nan`.
pub(crate) fn py_float_ok(s: &str) -> bool {
    crate::pystr::py_float_str(s).is_some()
}

/// `decimal.Decimal` up to the context precision: coefficient digits (no leading zeros except zero itself) and an
/// exponent. Always finite and non-negative in the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dec {
    /// Coefficient digits (values 0..9), at least one.
    coef: Vec<u8>,
    exp: i64,
}

/// `InvalidOperation` (`DivisionImpossible`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DivisionImpossible;

const PREC: usize = 28;

impl Dec {
    /// `_to_decimal(val)`: a finite `Decimal(val)`; otherwise `ValueError` (None). Parser tokens never contain a sign,
    /// exponent, or `_`, but those forms are still accepted, as `Decimal` does.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let ascii = to_ascii_decimal(s)?;
        let t = ascii.trim();
        let (neg, rest) = match t.as_bytes().first() {
            Some(b'-') => (true, &t[1..]),
            Some(b'+') => (false, &t[1..]),
            _ => (false, t),
        };
        if neg {
            // Not reachable from parser tokens; negative values are not modelled.
            return None;
        }
        let (mant, exp_part) = match rest.find(['e', 'E']) {
            Some(i) => (&rest[..i], Some(&rest[i + 1..])),
            None => (rest, None),
        };
        let (int_part, frac_part) = match mant.split_once('.') {
            Some((a, b)) => (a, b),
            None => (mant, ""),
        };
        let clean = |p: &str| -> Option<String> {
            if p.is_empty() {
                return Some(String::new());
            }
            split_sign_digits(p).filter(|(n, _)| !n).map(|(_, d)| d)
        };
        if int_part.starts_with(['+', '-']) || frac_part.starts_with(['+', '-']) {
            return None;
        }
        let int_digits = clean(int_part)?;
        let frac_digits = clean(frac_part)?;
        if int_digits.is_empty() && frac_digits.is_empty() {
            return None;
        }
        let mut exp: i64 = 0;
        if let Some(e) = exp_part {
            let (eneg, edigits) = split_sign_digits(e)?;
            let v: i64 = edigits.parse().ok()?;
            exp = if eneg { -v } else { v };
        }
        let frac_len = i64::try_from(frac_digits.len()).ok()?;
        let coef: Vec<u8> = int_digits
            .bytes()
            .chain(frac_digits.bytes())
            .map(|b| b - b'0')
            .collect();
        Some(Self::normalize(coef, exp - frac_len))
    }

    fn normalize(mut coef: Vec<u8>, exp: i64) -> Self {
        let lead = coef.iter().take_while(|&&d| d == 0).count();
        if lead == coef.len() {
            coef = vec![0];
        } else {
            coef.drain(..lead);
        }
        Self { coef, exp }
    }

    /// Round to [`PREC`] significant digits (`ROUND_HALF_EVEN`).
    fn round_context(self) -> Self {
        let n = self.coef.len();
        if n <= PREC || self.is_zero() {
            return self;
        }
        let drop = n - PREC;
        let mut keep: Vec<u8> = self.coef[..PREC].to_vec();
        let first = self.coef[PREC];
        let rest_nonzero = self.coef[PREC + 1..].iter().any(|&d| d != 0);
        let last_odd = keep.last().is_some_and(|d| d % 2 == 1);
        let round_up = first > 5 || (first == 5 && (rest_nonzero || last_odd));
        let mut exp = self.exp + i64::try_from(drop).unwrap_or(i64::MAX);
        if round_up {
            let mut i = keep.len();
            loop {
                if i == 0 {
                    keep.insert(0, 1);
                    break;
                }
                i -= 1;
                if keep[i] == 9 {
                    keep[i] = 0;
                } else {
                    keep[i] += 1;
                    break;
                }
            }
            if keep.len() > PREC {
                keep.pop();
                exp += 1;
            }
        }
        Self::normalize(keep, exp)
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.coef.iter().all(|&d| d == 0)
    }

    /// Digits of the integer part (no leading zeros, may be empty).
    fn int_digits(&self) -> String {
        let n = i64::try_from(self.coef.len()).unwrap_or(i64::MAX);
        let int_len = n + self.exp;
        let mut s = String::new();
        if int_len <= 0 {
            return s;
        }
        for i in 0..int_len {
            let d = usize::try_from(i)
                .ok()
                .and_then(|i| self.coef.get(i))
                .copied()
                .unwrap_or(0);
            s.push(char::from(b'0' + d));
        }
        s.trim_start_matches('0').to_owned()
    }

    /// `int(d)`: truncate towards zero.
    pub(crate) fn trunc(&self) -> PyInt {
        PyInt::from_digits(false, &self.int_digits())
    }

    /// `d % 1`: `DivisionImpossible` if the integer quotient has more than 28 digits; the remainder is rounded to the
    /// context.
    pub(crate) fn rem1(&self) -> Result<Self, DivisionImpossible> {
        if self.int_digits().len() > PREC {
            return Err(DivisionImpossible);
        }
        if self.exp >= 0 {
            return Ok(Self {
                coef: vec![0],
                exp: 0,
            });
        }
        let frac_len = usize::try_from(-self.exp).unwrap_or(usize::MAX);
        let coef: Vec<u8> = if frac_len >= self.coef.len() {
            self.coef.clone()
        } else {
            self.coef[self.coef.len() - frac_len..].to_vec()
        };
        Ok(Self::normalize(coef, self.exp).round_context())
    }

    /// `60 * d` (rounded to the context).
    pub(crate) fn mul60(&self) -> Self {
        let mut out: Vec<u8> = Vec::with_capacity(self.coef.len() + 2);
        let mut carry: u32 = 0;
        for &d in self.coef.iter().rev() {
            let v = u32::from(d) * 60 + carry;
            out.push(u8::try_from(v % 10).unwrap_or(0));
            carry = v / 10;
        }
        while carry > 0 {
            out.push(u8::try_from(carry % 10).unwrap_or(0));
            carry /= 10;
        }
        out.reverse();
        Self::normalize(out, self.exp).round_context()
    }

    /// Comparison with a small non-negative integer.
    pub(crate) fn cmp_i(&self, n: i64) -> Ordering {
        // Neither text has leading zeros (zero = empty text), so compare length and then lexicographically.
        let int = self.int_digits();
        let n_text = if n == 0 { String::new() } else { n.to_string() };
        let int_cmp = int
            .len()
            .cmp(&n_text.len())
            .then_with(|| int.as_str().cmp(n_text.as_str()));
        if int_cmp != Ordering::Equal {
            return int_cmp;
        }
        // Integer parts are equal: a non-zero fraction means larger.
        let frac_nonzero = self.exp < 0 && {
            let frac_len = usize::try_from(-self.exp).unwrap_or(usize::MAX);
            let start = self.coef.len().saturating_sub(frac_len);
            self.coef[start..].iter().any(|&d| d != 0)
        };
        if frac_nonzero {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn decimal_remainder_and_times_sixty() {
        // Values from the oracle image (Python 3.14 `_decimal`).
        let d = Dec::parse(&format!("0.{}", "9".repeat(40))).unwrap();
        let r = d.rem1().unwrap();
        assert_eq!(r.mul60().trunc().get(), 60);
        let d = Dec::parse(&format!("123.{}", "5".repeat(40))).unwrap();
        assert_eq!(d.rem1().unwrap().mul60().trunc().get(), 33);
        assert!(
            Dec::parse(&format!("{}.5", "1".repeat(29)))
                .unwrap()
                .rem1()
                .is_err()
        );
        assert!(
            Dec::parse(&format!("{}.5", "1".repeat(28)))
                .unwrap()
                .rem1()
                .is_ok()
        );
        let d = Dec::parse(&format!("0.{}15", "0".repeat(30))).unwrap();
        let r = d.rem1().unwrap();
        assert!(!r.is_zero());
        assert_eq!(r.mul60().trunc().get(), 0);
        let d = Dec::parse(&format!("1.{}5", "9".repeat(27))).unwrap();
        assert_eq!(d.rem1().unwrap().mul60().trunc().get(), 59);
        assert!(Dec::parse("5.0").unwrap().rem1().unwrap().is_zero());
        assert!(Dec::parse("inf").is_none());
        assert!(Dec::parse("nan").is_none());
        assert!(Dec::parse("Jan").is_none());
        assert!(Dec::parse(" ").is_none());
    }

    #[test]
    fn comparison_and_int() {
        assert_eq!(Dec::parse("31").unwrap().cmp_i(31), Ordering::Equal);
        assert_eq!(Dec::parse("31.5").unwrap().cmp_i(31), Ordering::Greater);
        assert_eq!(Dec::parse("0.5").unwrap().cmp_i(0), Ordering::Greater);
        assert_eq!(Dec::parse("0").unwrap().cmp_i(0), Ordering::Equal);
        assert_eq!(Dec::parse("007").unwrap().cmp_i(24), Ordering::Less);
        assert_eq!(Dec::parse("100.1").unwrap().cmp_i(100), Ordering::Greater);
        assert_eq!(py_int("０７").unwrap().get(), 7);
        assert!(py_int("²").is_none());
        assert!(py_int("1.5").is_none());
        let big = py_int(&"9".repeat(50)).unwrap();
        assert_eq!(big.to_string(), "9".repeat(50));
        assert_eq!(big.c_int(), None);
        assert_eq!(big.rem_euclid(400), 399);
    }
}
