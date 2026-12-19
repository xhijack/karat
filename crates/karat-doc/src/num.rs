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

pub use karat_core::pystr::{py_float_str, py_int_str};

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

/// `flt(s, precision, rounding_method)`. `rounded` yang gagal (`math.floor` pada nilai tak hingga/NaN di
/// `_bankers_rounding` dan `_bankers_rounding_legacy`: `OverflowError`/`ValueError`) ditelan `flt` menjadi 0.0.
pub fn flt_prec(v: &Value, precision: i64, method: RoundingMethod) -> f64 {
    rounded_checked(flt(v), precision, method).unwrap_or(0.0)
}

/// `cint(s)`: `int(s)`, lalu `int(float(s))`, gagal -> 0. Hasil di luar i64 jenuh ke `i64::MIN`/`i64::MAX` (tanda dan
/// "bukan nol" sama dengan `int` Python tak terbatas), termasuk teks bilangan bulat sah 310..4.300 digit yang dulu 0
/// ([`karat_core::pystr::cint_str`], K-M5-63 c). Pemakai yang nilai tepatnya terlihat memakai [`cint_checked`].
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

/// `int(float)`: dipotong ke nol; `inf`/`nan` gagal (OverflowError/ValueError) -> default 0.
fn float_to_int(f: f64) -> i64 {
    if f.is_finite() { f.trunc() as i64 } else { 0 }
}

/// `int(f)` untuk float hingga berada di luar i64.
fn float_beyond_i64(f: f64) -> bool {
    f.is_finite()
        && !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&f.trunc())
}

/// `cint(v)` untuk pemakai yang nilai tepatnya terlihat dari luar (mis. `utils/data.py:cast_fieldtype` Int/Check, yang
/// mengembalikan `int` Python apa adanya). Hasil di luar i64 (teks bilangan bulat sah sampai 4.300 digit, float hingga
/// sebesar 2^63 atau lebih, int JSON di atas `i64::MAX`) tidak bisa diwakili: D-4 S-DOC-20 (K-M5-63 c), bukan nilai
/// jenuh [`cint`]. Teks lebih dari 4.300 digit bukan `int` Python dan tetap mengikuti [`cint`] (G3A-1).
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
        // STUB S-DOC-20: `cint(v)` di luar i64 di jalur yang memakai nilai tepatnya (int Python tak terbatas).
        return Err(FrappeError::not_implemented(
            "nilai cint di luar i64 (int Python tak terbatas)",
        ));
    }
    Ok(cint(v))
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

/// `rounded(num, precision, rounding_method)` untuk nilai yang tidak membuat upstream melempar exception (lihat
/// [`rounded_checked`]); selain itu nilai masukan dikembalikan apa adanya.
pub fn rounded(num: f64, precision: i64, method: RoundingMethod) -> f64 {
    rounded_checked(num, precision, method).unwrap_or(num)
}

/// `rounded(num, precision, rounding_method)`. None bila upstream melempar: `_bankers_rounding` dan
/// `_bankers_rounding_legacy` memanggil `math.floor` pada nilai yang sudah dikali `10**precision` dan
/// dibulatkan; nilai tak hingga (`OverflowError`) atau NaN (`ValueError`) gagal di sana. `_round_away_from_zero`
/// tidak memanggil `math.floor` untuk nilai tak hingga, jadi `inf`/`nan` dikembalikan.
pub fn rounded_checked(num: f64, precision: i64, method: RoundingMethod) -> Option<f64> {
    match method {
        RoundingMethod::Bankers => bankers_rounding(num, precision),
        RoundingMethod::BankersLegacy => bankers_rounding_legacy(num, precision),
        RoundingMethod::Commercial => Some(round_away_from_zero(num, precision)),
    }
}

/// `10**precision` Python: int untuk precision >= 0, float untuk negatif.
fn multiplier(precision: i64) -> f64 {
    10f64.powf(precision as f64)
}

/// `_bankers_rounding(num, precision)`; None = `math.floor` gagal (nilai tak hingga atau NaN).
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

/// `_bankers_rounding_legacy(num, precision)`; None = `math.floor` gagal (nilai tak hingga atau NaN). Dengan
/// presisi 0 upstream mengembalikan `int`; di sini tetap f64 bernilai bulat.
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

    /// K-M5-63 c: `cint('1'*400)` Python adalah int besar bukan nol. [`cint`] jenuh (field Check menjadi 1 seperti
    /// oracle), [`cint_checked`] menjawab D-4 S-DOC-20; teks lebih dari 4.300 digit tetap 0 (G3A-1).
    #[test]
    fn cint_teks_int_besar() {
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

    /// DOC-1: `flt("inf", 2)` = 0.0 untuk Banker's dan legacy (`math.floor(inf)` -> `OverflowError` ditelan
    /// `flt`), tetapi `inf` untuk Commercial (`round(inf + inf)`). Juga nilai hingga yang meluap saat dikali
    /// `10**precision`.
    #[test]
    fn flt_presisi_nilai_tak_hingga() {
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
