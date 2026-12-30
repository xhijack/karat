//! Port of `frappe/utils/data.py`: `flt`, `cint`, `rounded` (`_bankers_rounding`, `_bankers_rounding_legacy`,
//! `_round_away_from_zero`), plus Python's `round()`, `float()`, and `sum()`.

use crate::pyval;
use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::cmp::Ordering;

/// The System Settings rounding method `rounding_method` (`utils/data.py:rounded`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundingMethod {
    /// `"Banker's Rounding"`.
    Bankers,
    /// `"Banker's Rounding (legacy)"` (the default when the setting is empty).
    BankersLegacy,
    /// `"Commercial Rounding"`.
    Commercial,
}

impl RoundingMethod {
    /// `rounding_method or get_system_settings("rounding_method") or "Banker's Rounding (legacy)"`. Any other value:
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

pub use karat_core::pystr::{py_float_str, py_int_str};

/// `flt(s)` without precision: `None` -> 0.0, commas are dropped from a string, `float(s)`, failure -> 0.0.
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

/// Python `sum(...)` over `float` (since CPython 3.12, `Python/bltinmodule.c`): Neumaier compensated summation, so
/// 0.1 + 0.2 + 0.3 = 0.6. An empty series gives 0.0, not -0.0 like `Iterator::sum`.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    // `hi` is the running sum, `lo` the low digits lost from `hi` in each addition.
    let (mut hi, mut lo) = (0.0_f64, 0.0_f64);
    for x in values {
        let t = hi + x;
        lo += if hi.abs() >= x.abs() {
            (hi - t) + x
        } else {
            (x - t) + hi
        };
        hi = t;
    }
    // `lo` becomes NaN as soon as there is an infinite value; without this guard the sum would become NaN too.
    if lo.is_finite() { hi + lo } else { hi }
}

/// `flt(s, precision, rounding_method)`. A failing `rounded` (`math.floor` on an infinite/NaN value in
/// `_bankers_rounding` and `_bankers_rounding_legacy`: `OverflowError`/`ValueError`) is swallowed by `flt` and gives
/// 0.0.
pub fn flt_prec(v: &Value, precision: i64, method: RoundingMethod) -> f64 {
    rounded_checked(flt(v), precision, method).unwrap_or(0.0)
}

/// `cint(s)`: `int(s)`, then `int(float(s))`, failure -> 0. A result outside i64 saturates to `i64::MIN`/`i64::MAX`
/// (the sign and "not zero" are the same as for Python's unbounded `int`), including valid integer text of 310..4,300
/// digits, which used to be 0 ([`karat_core::pystr::cint_str`], K-M5-63 c). Callers whose exact value is visible use
/// [`cint_checked`].
pub fn cint(v: &Value) -> i64 {
    match v {
        Value::Null => 0,
        Value::Int(i) => *i,
        Value::Float(f) => float_to_int(*f),
        Value::Str(s) | Value::Json(Json::String(s)) => karat_core::pystr::cint_str(s),
        Value::Json(Json::Bool(b)) => i64::from(*b),
        Value::Json(Json::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(float_to_int))
            .unwrap_or(0),
        _ => 0,
    }
}

/// `int(float)`: truncated towards zero; `inf`/`nan` fail (OverflowError/ValueError) -> default 0.
fn float_to_int(f: f64) -> i64 {
    if f.is_finite() { f.trunc() as i64 } else { 0 }
}

/// `int(f)` for a finite float is outside i64.
fn float_beyond_i64(f: f64) -> bool {
    f.is_finite()
        && !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&f.trunc())
}

/// `cint(v)` for callers whose exact value is visible from outside (e.g. `utils/data.py:cast_fieldtype` Int/Check,
/// which returns the Python `int` as is). A result outside i64 (valid integer text of up to 4,300 digits, a finite
/// float of 2^63 or more, a JSON int above `i64::MAX`) cannot be represented: D-4 S-DOC-20 (K-M5-63 c), not the
/// saturated value of [`cint`]. Text of more than 4,300 digits is not a Python `int` and still follows [`cint`]
/// (G3A-1).
pub fn cint_checked(v: &Value) -> FrappeResult<i64> {
    let beyond = match v {
        Value::Float(f) => float_beyond_i64(*f),
        Value::Str(s) | Value::Json(Json::String(s)) => matches!(
            karat_core::pystr::cint_str_big(s),
            karat_core::pystr::PyInt::Big(_)
        ),
        Value::Json(Json::Number(n)) => {
            n.as_i64().is_none()
                && (n.as_u64().is_some() || n.as_f64().is_some_and(float_beyond_i64))
        }
        _ => false,
    };
    if beyond {
        // STUB S-DOC-20: `cint(v)` outside i64 on a path that uses its exact value (unbounded Python int).
        return Err(FrappeError::not_implemented(
            "cint value outside i64 (unbounded Python int)",
        ));
    }
    Ok(cint(v))
}

/// Python `round(x, ndigits)` for float (`floatobject.c:double_round`): correctly rounded from the exact binary value,
/// exact ties to even. What is an `OverflowError` in Python becomes infinity.
pub fn py_round(x: f64, ndigits: i64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    if ndigits < 0 {
        let whole = format!("{:.0}", x.abs().trunc());
        let dropped = usize::try_from(ndigits.unsigned_abs()).unwrap_or(usize::MAX);
        return match whole.len().cmp(&dropped) {
            Ordering::Greater => {
                let kept = whole.len() - dropped - 1;
                format!("{x:.kept$e}").parse().unwrap_or(x)
            }
            // All its digits are dropped: 0, or 10^dropped when it is more than half of that.
            Ordering::Equal => {
                let half = format!("{:0<dropped$}", 5);
                let is_up = whole > half || (whole == half && x.fract() != 0.0);
                let unit = format!("{}e{dropped}", u8::from(is_up));
                unit.parse().map_or(x, |unit: f64| unit.copysign(x))
            }
            Ordering::Less => 0.0_f64.copysign(x),
        };
    }
    // Above ~17 significant digits rounding changes nothing (CPython: return x).
    let Ok(n) = usize::try_from(ndigits.min(340)) else {
        return x;
    };
    format!("{x:.n$}").parse().unwrap_or(x)
}

/// Python `round(x)` without ndigits: to the nearest integer, ties to even.
pub fn py_round0(x: f64) -> f64 {
    x.round_ties_even()
}

/// `math.ulp(x)` for x >= 0.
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

/// `rounded(num, precision, rounding_method)` for values that do not make upstream raise an exception (see
/// [`rounded_checked`]); otherwise the input value is returned as is.
pub fn rounded(num: f64, precision: i64, method: RoundingMethod) -> f64 {
    rounded_checked(num, precision, method).unwrap_or(num)
}

/// `rounded(num, precision, rounding_method)`. None when upstream raises: `_bankers_rounding` and
/// `_bankers_rounding_legacy` call `math.floor` on the value after multiplying it by `10**precision` and
/// rounding it; an infinite value (`OverflowError`) or NaN (`ValueError`) fails there. `_round_away_from_zero`
/// does not call `math.floor` for an infinite value, so `inf`/`nan` are returned.
pub fn rounded_checked(num: f64, precision: i64, method: RoundingMethod) -> Option<f64> {
    match method {
        RoundingMethod::Bankers => bankers_rounding(num, precision),
        RoundingMethod::BankersLegacy => bankers_rounding_legacy(num, precision),
        RoundingMethod::Commercial => Some(round_away_from_zero(num, precision)),
    }
}

/// Python `10**precision`: int for precision >= 0, float for a negative one.
fn multiplier(precision: i64) -> f64 {
    10f64.powf(precision as f64)
}

/// `_bankers_rounding(num, precision)`; None = `math.floor` failed (infinite value or NaN).
fn bankers_rounding(num: f64, precision: i64) -> Option<f64> {
    if num == 0.0 {
        return Some(0.0);
    }
    let sign = if num < 0.0 { -1.0 } else { 1.0 };
    let m = multiplier(precision);
    let mut n = py_round(num.abs() * m, 12);
    if n == 0.0 {
        return Some(0.0);
    }
    if !n.is_finite() {
        return None;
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
    Some(sign * n / m)
}

/// `_bankers_rounding_legacy(num, precision)`; None = `math.floor` failed (infinite value or NaN). With
/// precision 0 upstream returns an `int`; here it stays an f64 with a whole value.
fn bankers_rounding_legacy(num: f64, precision: i64) -> Option<f64> {
    let m = multiplier(precision);
    let mut n = py_round(if precision != 0 { num * m } else { num }, 8);
    if !n.is_finite() {
        return None;
    }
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
    Some(if precision != 0 { n / m } else { n })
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

/// `float(Decimal(num).quantize(Decimal(1).scaleb(-precision), ROUND_HALF_UP))`: the exact decimal expansion of the
/// binary value, rounded half away from zero.
fn decimal_round_half_up(num: f64, precision: i64) -> f64 {
    if precision < 0 {
        let p = 10f64.powf(-(precision as f64));
        let q = num / p;
        return q.abs().add_half_floor().copysign(q) * p;
    }
    let Ok(p) = usize::try_from(precision) else {
        return num;
    };
    // Values that enter this branch have ulp >= 10^-p / 4, so they have <= 3.33p + 2 binary fraction digits: a format
    // with 4p + 8 digits is already exact.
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

/// `isinstance(v, int)` (including bool), used by `get_valid_dict` for Int.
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
    fn flt_like_docstring() {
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

    /// CPython golden values (`tests/data/round_gen.py`), including the nearest neighbours of ties and the sign of
    /// zero.
    #[test]
    fn negative_round_like_cpython() {
        type Case = (String, i64, Option<String>);
        let cases = include_str!("../tests/data/round.oracle.json");
        let cases: Vec<Case> = serde_json::from_str(cases).unwrap();
        assert_eq!(cases.len(), 590);
        let mut wrong = Vec::new();
        for (x, n, expected) in cases {
            let expected = expected.map_or(f64::INFINITY, |s| s.parse().unwrap());
            let got = py_round(x.parse().unwrap(), -n);
            if got.to_bits() != expected.to_bits() {
                wrong.push(format!("round({x}, -{n}) = {got:?}, CPython {expected:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
    }

    /// Values from Python 3.14.8 `sum(x for x in series)` in OE.
    #[test]
    fn sum_like_cpython() {
        let (inf, nan) = (f64::INFINITY, f64::NAN);
        let cases: [(&[f64], f64); 21] = [
            (&[], 0.0),
            (&[0.1, 0.2, 0.3], 0.6),
            (&[0.1; 10], 1.0),
            (&[0.25, 0.3, 0.005], 0.5549999999999999),
            (&[2.5, 1.7, 8.1, 0.3], 12.6),
            (&[-0.1, -0.2, -0.3], -0.6),
            (&[1.1, 2.2, -3.3], 4.440892098500626e-16),
            (&[1e16, 1.0, -1e16], 1.0),
            (&[1.0, 1e100, 1.0, -1e100], 2.0),
            (&[5e-324, 1.0, -1.0], 5e-324),
            (&[-0.0], 0.0),
            (&[-0.0, -0.0], 0.0),
            (&[1e308, 1e308], inf),
            (&[1e308, 1e308, -1e308], inf),
            (&[inf], inf),
            (&[inf, 1.0], inf),
            (&[1.0, inf, 2.0], inf),
            (&[-inf, 1.0], -inf),
            (&[inf, -inf], nan),
            (&[1.0, nan], nan),
            (&[nan, inf], nan),
        ];
        for (values, want) in cases {
            let got = sum(values.iter().copied());
            // `to_bits`: 0.0 and -0.0 are distinguished; any NaN counts as equal.
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "{values:?}: {got:?}, Python {want:?}"
            );
        }
    }

    #[test]
    fn cint_like_docstring() {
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

    /// K-M5-63 c: Python `cint('1'*400)` is a large non-zero int. [`cint`] saturates (a Check field becomes 1 like the
    /// oracle), [`cint_checked`] answers D-4 S-DOC-20; text of more than 4,300 digits stays 0 (G3A-1).
    #[test]
    fn cint_large_int_text() {
        let ones = |n: usize| "1".repeat(n);
        assert_eq!(cint(&Value::from(ones(400))), i64::MAX);
        assert_eq!(cint(&Value::from(format!("-{}", ones(400)))), i64::MIN);
        assert_eq!(cint(&Value::Json(Json::String(ones(4300)))), i64::MAX);
        assert_eq!(cint(&Value::from(ones(4301))), 0);
        for v in [
            Value::from(ones(400)),
            Value::from(ones(20)),
            Value::from(format!("-{}", ones(4300))),
            Value::Json(Json::String(ones(310))),
            Value::Float(1e19),
            Value::Float(-1e300),
            Value::Json(serde_json::json!(9_223_372_036_854_775_808_u64)),
            Value::Json(serde_json::json!(1e19)),
        ] {
            let err = cint_checked(&v).unwrap_err();
            assert_eq!(err.exc, ExcType::NotImplementedError, "{v:?}");
        }
        for (v, want) in [
            (Value::from(ones(4301)), 0),
            (Value::from("9223372036854775807"), i64::MAX),
            (Value::from("-9223372036854775808"), i64::MIN),
            (Value::Float(-9_223_372_036_854_775_808.0), i64::MIN),
            (Value::from(format!("{}5", "0".repeat(400))), 5),
            (Value::from("1e400"), 0),
            (Value::Float(f64::INFINITY), 0),
            (Value::from("x"), 0),
            (Value::Json(serde_json::json!(-3)), -3),
        ] {
            assert_eq!(cint_checked(&v).ok(), Some(want), "{v:?}");
        }
    }

    /// DOC-1: `flt("inf", 2)` = 0.0 for Banker's and legacy (`math.floor(inf)` -> `OverflowError` swallowed by
    /// `flt`), but `inf` for Commercial (`round(inf + inf)`). Also a finite value that overflows when multiplied by
    /// `10**precision`.
    #[test]
    fn flt_precision_of_infinite_values() {
        for m in [RoundingMethod::Bankers, RoundingMethod::BankersLegacy] {
            for s in ["inf", "-inf", "nan", "Infinity"] {
                assert_eq!(flt_prec(&Value::from(s), 2, m), 0.0, "{s} {m:?}");
            }
            assert_eq!(flt_prec(&Value::Float(1e308), 9, m), 0.0, "{m:?}");
            assert_eq!(rounded_checked(f64::INFINITY, 0, m), None);
        }
        let c = RoundingMethod::Commercial;
        assert_eq!(flt_prec(&Value::from("inf"), 2, c), f64::INFINITY);
        assert_eq!(flt_prec(&Value::from("-inf"), 2, c), f64::NEG_INFINITY);
        assert!(flt_prec(&Value::from("nan"), 2, c).is_nan());
        assert!(flt(&Value::from("inf")).is_infinite());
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

    /// Cases from `frappe/tests/test_utils.py:TestMathUtils` (rounding).
    #[test]
    fn bankers_rounding_like_upstream() {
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
    fn bankers_legacy_and_commercial() {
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
        // Decimal ROUND_HALF_UP branch (ulp >= step/4): 2**51 + 0.5 -> 2**51 + 1.
        assert_eq!(rounded(2251799813685248.5, 0, c), 2251799813685249.0);
        assert_eq!(rounded(-2251799813685248.5, 0, c), -2251799813685249.0);
    }

    #[test]
    fn method_from_settings() {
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
