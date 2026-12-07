//! Port `frappe/utils/data.py`: `flt`, `cint`, `rounded` (`_bankers_rounding`, `_bankers_rounding_legacy`,
//! `_round_away_from_zero`), plus `round()` dan `float()` Python yang dipakai di dalamnya.

use crate::pyval;
use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// Metode pembulatan System Settings `rounding_method` (`utils/data.py:rounded`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundingMethod {
    /// `"Banker's Rounding"`.
    Bankers,
    /// `"Banker's Rounding (legacy)"` (default bila setelan kosong).
    BankersLegacy,
    /// `"Commercial Rounding"`.
    Commercial,
}

impl RoundingMethod {
    /// `rounding_method or get_system_settings("rounding_method") or "Banker's Rounding (legacy)"`. Nilai lain:
    /// `frappe.throw(_("Unknown Rounding Method: {}"), exc=InvalidRoundingMethod)`.
    pub fn from_setting(s: Option<&str>) -> FrappeResult<Self> {
        match s.filter(|s| !s.is_empty()) {
            None | Some("Banker's Rounding (legacy)") => Ok(Self::BankersLegacy),
            Some("Banker's Rounding") => Ok(Self::Bankers),
            Some("Commercial Rounding") => Ok(Self::Commercial),
            Some(other) => Err(FrappeError::throw(
                ExcType::InvalidRoundingMethod,
                format!("Unknown Rounding Method: {other}"),
            )),
        }
    }
}

/// `float(s)` Python untuk `str`: spasi di tepi diabaikan, `_` hanya di antara digit, `inf`/`nan`.
pub fn py_float_str(s: &str) -> Option<f64> {
    let t = s.trim();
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

/// `int(s)` Python untuk `str`: tanda opsional, digit dengan `_` di antara digit.
pub fn py_int_str(s: &str) -> Option<i64> {
    let t = s.trim();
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

/// `flt(s)` tanpa presisi: `None` -> 0.0, koma dibuang dari string, `float(s)`, gagal -> 0.0.
pub fn flt(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        Value::Str(s) | Value::Json(Json::String(s)) => {
            py_float_str(&s.replace(',', "")).unwrap_or(0.0)
        }
        Value::Json(Json::Bool(b)) => f64::from(u8::from(*b)),
        Value::Json(Json::Number(n)) => n.as_f64().unwrap_or(0.0),
        // float(date), float(timedelta), float([]) -> TypeError -> 0.0.
        _ => 0.0,
    }
}

/// `flt(s, precision, rounding_method)`.
pub fn flt_prec(v: &Value, precision: i64, method: RoundingMethod) -> f64 {
    rounded(flt(v), precision, method)
}

/// `cint(s)`: `int(s)`, lalu `int(float(s))`, gagal -> 0.
pub fn cint(v: &Value) -> i64 {
    match v {
        Value::Null => 0,
        Value::Int(i) => *i,
        Value::Float(f) => float_to_int(*f),
        Value::Str(s) | Value::Json(Json::String(s)) => py_int_str(s)
            .or_else(|| py_float_str(s).map(float_to_int))
            .unwrap_or(0),
        Value::Json(Json::Bool(b)) => i64::from(*b),
        Value::Json(Json::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(float_to_int))
            .unwrap_or(0),
        _ => 0,
    }
}

/// `int(float)`: dipotong ke nol; `inf`/`nan` gagal (OverflowError/ValueError) -> default 0.
fn float_to_int(f: f64) -> i64 {
    if f.is_finite() { f.trunc() as i64 } else { 0 }
}

/// `round(x, ndigits)` Python untuk float: dibulatkan benar dari nilai biner eksak, seri eksak ke genap.
pub fn py_round(x: f64, ndigits: i64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    if ndigits < 0 {
        let p = 10f64.powf(-(ndigits as f64));
        return (x / p).round_ties_even() * p;
    }
    // Di atas ~17 digit signifikan pembulatan tidak mengubah apa pun (CPython: return x).
    let Ok(n) = usize::try_from(ndigits.min(340)) else {
        return x;
    };
    format!("{x:.n$}").parse().unwrap_or(x)
}

/// `round(x)` Python tanpa ndigits: ke integer terdekat, seri ke genap.
pub fn py_round0(x: f64) -> f64 {
    x.round_ties_even()
}

/// `math.ulp(x)` untuk x >= 0.
fn ulp(x: f64) -> f64 {
    let x = x.abs();
    if !x.is_finite() {
        return x;
    }
    if x == f64::MAX {
        return x - x.next_down();
    }
    x.next_up() - x
}

/// `rounded(num, precision, rounding_method)`.
pub fn rounded(num: f64, precision: i64, method: RoundingMethod) -> f64 {
    match method {
        RoundingMethod::Bankers => bankers_rounding(num, precision),
        RoundingMethod::BankersLegacy => bankers_rounding_legacy(num, precision),
        RoundingMethod::Commercial => round_away_from_zero(num, precision),
    }
}

/// `10**precision` Python: int untuk precision >= 0, float untuk negatif.
fn multiplier(precision: i64) -> f64 {
    10f64.powf(precision as f64)
}

/// `_bankers_rounding(num, precision)`.
fn bankers_rounding(num: f64, precision: i64) -> f64 {
    if num == 0.0 {
        return 0.0;
    }
    let sign = if num < 0.0 { -1.0 } else { 1.0 };
    let m = multiplier(precision);
    let mut n = py_round(num.abs() * m, 12);
    if n == 0.0 {
        return 0.0;
    }
    let floor_num = n.floor();
    let decimal_part = n - floor_num;
    let epsilon = 2f64.powf(n.ln() / 2f64.ln() - 52.0);
    n = if epsilon < 0.5 && (decimal_part - 0.5).abs() < epsilon {
        if floor_num % 2.0 == 0.0 {
            floor_num
        } else {
            floor_num + 1.0
        }
    } else {
        py_round0(n)
    };
    sign * n / m
}

/// `_bankers_rounding_legacy(num, precision)`. Dengan presisi 0 upstream mengembalikan `int`; di sini tetap f64
/// bernilai bulat.
fn bankers_rounding_legacy(num: f64, precision: i64) -> f64 {
    let m = multiplier(precision);
    let mut n = py_round(if precision != 0 { num * m } else { num }, 8);
    let floor_num = n.floor();
    let decimal_part = n - floor_num;
    if precision == 0 && decimal_part == 0.5 {
        n = if floor_num % 2.0 == 0.0 {
            floor_num
        } else {
            floor_num + 1.0
        };
    } else if decimal_part == 0.5 {
        n = floor_num + 1.0;
    } else {
        n = py_round0(n);
    }
    if precision != 0 { n / m } else { n }
}

/// `_round_away_from_zero(num, precision)`.
fn round_away_from_zero(num: f64, precision: i64) -> f64 {
    if num == 0.0 {
        return 0.0;
    }
    let epsilon = ulp(num);
    let rounding_step = 10f64.powf(-(precision as f64));
    if num.is_finite() && epsilon >= rounding_step / 4.0 {
        return decimal_round_half_up(num, precision);
    }
    py_round(num + epsilon.copysign(num), precision)
}

/// `float(Decimal(num).quantize(Decimal(1).scaleb(-precision), ROUND_HALF_UP))`: ekspansi desimal eksak nilai
/// biner, dibulatkan setengah menjauhi nol.
fn decimal_round_half_up(num: f64, precision: i64) -> f64 {
    if precision < 0 {
        let p = 10f64.powf(-(precision as f64));
        let q = num / p;
        return q.abs().add_half_floor().copysign(q) * p;
    }
    let Ok(p) = usize::try_from(precision) else {
        return num;
    };
    // Nilai yang masuk cabang ini punya ulp >= 10^-p / 4, jadi digit pecahan biner-nya <= 3.33p + 2: format dengan
    // 4p + 8 digit sudah eksak.
    let exact_digits = p.saturating_mul(4).saturating_add(8).min(1100);
    let s = format!("{:.exact_digits$}", num.abs());
    let (int_part, frac) = s.split_once('.').unwrap_or((s.as_str(), ""));
    let kept: String = frac.chars().take(p).collect();
    let next = frac.chars().nth(p).unwrap_or('0');
    let mut digits: Vec<u8> = int_part.bytes().chain(kept.bytes()).collect();
    if next >= '5' {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits[i] == b'9' {
                digits[i] = b'0';
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let split = digits.len() - p;
    let text = format!(
        "{}.{}",
        String::from_utf8_lossy(&digits[..split]),
        String::from_utf8_lossy(&digits[split..])
    );
    text.parse::<f64>().unwrap_or(num).copysign(num)
}

trait AddHalfFloor {
    fn add_half_floor(self) -> f64;
}

impl AddHalfFloor for f64 {
    fn add_half_floor(self) -> f64 {
        (self + 0.5).floor()
    }
}

/// `isinstance(v, int)` (termasuk bool), dipakai `get_valid_dict` untuk Int.
pub fn is_py_int(v: &Value) -> bool {
    matches!(v, Value::Int(_)) || pyval::as_bool(v).is_some()
}

/// `isinstance(v, float)`.
pub fn is_py_float(v: &Value) -> bool {
    matches!(v, Value::Float(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flt_seperti_docstring() {
        let m = RoundingMethod::BankersLegacy;
        assert_eq!(flt_prec(&Value::from("43.5"), 0, m), 44.0);
        assert_eq!(flt_prec(&Value::from("42.5"), 0, m), 42.0);
        assert_eq!(flt_prec(&Value::from("10,500.5666"), 2, m), 10500.57);
        assert_eq!(flt(&Value::from("a")), 0.0);
        assert_eq!(flt(&Value::Null), 0.0);
        assert_eq!(flt(&Value::from(" 1_000.5 ")), 1000.5);
        assert_eq!(flt(&Value::from("1__0")), 0.0);
        assert_eq!(flt(&Value::Int(42)), 42.0);
        assert_eq!(flt(&Value::Json(serde_json::json!(true))), 1.0);
        assert!(flt(&Value::from("nan")).is_nan());
    }

    #[test]
    fn cint_seperti_docstring() {
        assert_eq!(cint(&Value::from("100")), 100);
        assert_eq!(cint(&Value::from("a")), 0);
        assert_eq!(cint(&Value::Null), 0);
        assert_eq!(cint(&Value::from(" 7 ")), 7);
        assert_eq!(cint(&Value::from("3.9")), 3);
        assert_eq!(cint(&Value::from("-3.9")), -3);
        assert_eq!(cint(&Value::from("1e3")), 1000);
        assert_eq!(cint(&Value::from("inf")), 0);
        assert_eq!(cint(&Value::Float(2.7)), 2);
        assert_eq!(cint(&Value::Json(serde_json::json!(true))), 1);
    }

    #[test]
    fn round_python() {
        assert_eq!(py_round(2.675, 2), 2.67);
        assert_eq!(py_round(0.125, 2), 0.12);
        assert_eq!(py_round(1000.5, 2), 1000.5);
        assert_eq!(py_round(1234.5, -2), 1200.0);
        assert_eq!(py_round0(2.5), 2.0);
        assert_eq!(py_round0(3.5), 4.0);
    }

    /// Kasus dari `frappe/tests/test_utils.py:TestMathUtils` (rounding).
    #[test]
    fn bankers_rounding_seperti_upstream() {
        let b = RoundingMethod::Bankers;
        assert_eq!(rounded(0.5, 0, b), 0.0);
        assert_eq!(rounded(1.5, 0, b), 2.0);
        assert_eq!(rounded(2.5, 0, b), 2.0);
        assert_eq!(rounded(-0.5, 0, b), 0.0);
        assert_eq!(rounded(-1.5, 0, b), -2.0);
        assert_eq!(rounded(1.255, 2, b), 1.26);
        assert_eq!(rounded(1.245, 2, b), 1.24);
        assert_eq!(rounded(0.1, 2, b), 0.1);
        assert_eq!(rounded(-1.255, 2, b), -1.26);
        assert_eq!(rounded(0.0, 2, b), 0.0);
    }

    #[test]
    fn bankers_legacy_dan_komersial() {
        let l = RoundingMethod::BankersLegacy;
        assert_eq!(rounded(0.5, 0, l), 0.0);
        assert_eq!(rounded(1.5, 0, l), 2.0);
        assert_eq!(rounded(1.255, 2, l), 1.26);
        assert_eq!(rounded(1.245, 2, l), 1.25);
        let c = RoundingMethod::Commercial;
        assert_eq!(rounded(0.5, 0, c), 1.0);
        assert_eq!(rounded(-0.5, 0, c), -1.0);
        assert_eq!(rounded(1.245, 2, c), 1.25);
        assert_eq!(rounded(2.675, 2, c), 2.68);
        assert_eq!(rounded(1e16 + 2.0, 2, c), 1e16 + 2.0);
        // Cabang Decimal ROUND_HALF_UP (ulp >= langkah/4): 2**51 + 0.5 -> 2**51 + 1.
        assert_eq!(rounded(2251799813685248.5, 0, c), 2251799813685249.0);
        assert_eq!(rounded(-2251799813685248.5, 0, c), -2251799813685249.0);
    }

    #[test]
    fn metode_dari_setelan() {
        assert_eq!(
            RoundingMethod::from_setting(Some("Banker's Rounding")).ok(),
            Some(RoundingMethod::Bankers)
        );
        assert_eq!(
            RoundingMethod::from_setting(None).ok(),
            Some(RoundingMethod::BankersLegacy)
        );
        let err = RoundingMethod::from_setting(Some("X")).err();
        assert_eq!(err.map(|e| e.exc), Some(ExcType::InvalidRoundingMethod));
    }
}
