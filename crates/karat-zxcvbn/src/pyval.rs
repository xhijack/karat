//! Nilai Python hasil zxcvbn dan encoder JSON-nya.
//!
//! [`Num`] menyimpan tipe angka Python yang terlihat dari luar: `int` (termasuk `10**n` di luar rentang 64-bit dari
//! `scoring.py:bruteforce_guesses`), `float`, dan `decimal.Decimal`. [`PyValue`] adalah pohon dict/list hasil
//! (urutan key dict Python). Dua encoder:
//!
//! - [`PyValue::to_json`]: `serde_json::Value` untuk jalur `orjson.dumps` respons Karat (Decimal -> float seperti
//!   `frappe/utils/response.py:json_handler`). Int di luar 64-bit menjadi float (lossy): orjson upstream gagal untuk
//!   nilai itu dan `frappe/utils/data.py:orjson_dumps` jatuh ke `json.dumps`, lihat [`PyValue::has_big_int`].
//! - [`PyValue::dumps`]: teks `json.dumps(obj, default=json_handler)` Python (`", "`/`": "`, `ensure_ascii`,
//!   `float.__repr__`, int presisi penuh, `Infinity`/`NaN`).

use crate::decimal::Dec;
use serde_json::{Map, Number, Value as Json};

/// Angka Python di hasil zxcvbn.
#[derive(Clone, Debug, PartialEq)]
pub enum Num {
    /// `int` dalam rentang i64.
    Int(i64),
    /// `int` `10**n` (n > 18), hanya dari `bruteforce_guesses`.
    Pow10(u32),
    /// `float`.
    Float(f64),
    /// `decimal.Decimal`.
    Dec(Dec),
}

impl Num {
    /// `Decimal(x)` (eksak).
    pub fn to_dec(&self) -> Dec {
        match self {
            Num::Int(v) => Dec::from_u64((*v).max(0) as u64),
            Num::Pow10(n) => Dec::pow10(*n),
            Num::Float(f) => Dec::from_f64(*f),
            Num::Dec(d) => d.clone(),
        }
    }

    /// `float(x)` (dibulatkan benar; `PyLong_AsDouble` dan `Decimal.__float__`).
    pub fn to_f64(&self) -> f64 {
        match self {
            Num::Int(v) => *v as f64,
            Num::Pow10(n) => format!("1e{n}").parse().unwrap_or(f64::INFINITY),
            Num::Float(f) => *f,
            Num::Dec(d) => d.to_f64(),
        }
    }

    /// `max(self, min)` Python: `min` hanya dipilih bila lebih besar (sama -> operand pertama).
    pub fn max_int(self, min: i64) -> Num {
        let less = match &self {
            Num::Int(v) => *v < min,
            Num::Pow10(_) => false,
            Num::Float(f) => *f < min as f64,
            Num::Dec(d) => {
                d.cmp_value(&Dec::from_u64(min.max(0) as u64)) == std::cmp::Ordering::Less
            }
        };
        if less { Num::Int(min) } else { self }
    }

    /// Nilai JSON (`json_handler`: Decimal -> float).
    pub fn to_py(&self) -> PyValue {
        match self {
            Num::Int(v) => PyValue::Int(*v),
            Num::Pow10(n) => PyValue::BigInt(format!("1{}", "0".repeat(*n as usize))),
            Num::Float(f) => PyValue::Float(*f),
            Num::Dec(d) => PyValue::Float(d.to_f64()),
        }
    }
}

/// `math.log(x, 10)` CPython: `log(x) / log(10.0)` (libm), bukan `log10`.
pub fn log10_py(x: f64) -> f64 {
    x.ln() / std::hint::black_box(10.0_f64).ln()
}

/// Pohon nilai Python (dict berurutan sisip).
#[derive(Clone, Debug, PartialEq)]
pub enum PyValue {
    None,
    Bool(bool),
    Int(i64),
    /// `int` di luar rentang 64-bit, digit desimal.
    BigInt(String),
    Float(f64),
    Str(String),
    List(Vec<PyValue>),
    Dict(Vec<(String, PyValue)>),
}

impl PyValue {
    /// Isi/ganti key dict (posisi key lama dipertahankan seperti dict Python).
    pub fn dict_set(&mut self, key: &str, value: PyValue) {
        if let PyValue::Dict(items) = self {
            match items.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = value,
                None => items.push((key.to_owned(), value)),
            }
        }
    }

    /// Hapus key dict (`dict.pop(key, None)`).
    pub fn dict_remove(&mut self, key: &str) -> Option<PyValue> {
        if let PyValue::Dict(items) = self {
            let pos = items.iter().position(|(k, _)| k == key)?;
            return Some(items.remove(pos).1);
        }
        None
    }

    /// Ambil nilai key dict.
    pub fn dict_get(&self, key: &str) -> Option<&PyValue> {
        match self {
            PyValue::Dict(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Ada int di luar rentang `[-2^63, 2^64 - 1]`: `orjson.dumps` upstream (orjson 3.11.9) melempar `JSONEncodeError`
    /// ("Integer exceeds 64-bit range") dan `utils/data.py:orjson_dumps` memakai `json.dumps` ([`PyValue::dumps`]).
    /// `10 ** 19` (token bruteforce 19 karakter, `zxcvbn/scoring.py:bruteforce_guesses`) masih diterima orjson (G1D-2
    /// review G1).
    pub fn has_big_int(&self) -> bool {
        match self {
            PyValue::BigInt(s) => orjson_int(s).is_none(),
            PyValue::List(items) => items.iter().any(PyValue::has_big_int),
            PyValue::Dict(items) => items.iter().any(|(_, v)| v.has_big_int()),
            _ => false,
        }
    }

    /// `serde_json::Value` (int besar menjadi float, NaN/inf menjadi null seperti orjson).
    pub fn to_json(&self) -> Json {
        match self {
            PyValue::None => Json::Null,
            PyValue::Bool(b) => Json::Bool(*b),
            PyValue::Int(v) => Json::from(*v),
            PyValue::BigInt(s) => orjson_int(s).unwrap_or_else(|| {
                s.parse::<f64>()
                    .ok()
                    .and_then(Number::from_f64)
                    .map_or(Json::Null, Json::Number)
            }),
            PyValue::Float(f) => Number::from_f64(*f).map_or(Json::Null, Json::Number),
            PyValue::Str(s) => Json::String(s.clone()),
            PyValue::List(items) => Json::Array(items.iter().map(PyValue::to_json).collect()),
            PyValue::Dict(items) => {
                let mut m = Map::new();
                for (k, v) in items {
                    m.insert(k.clone(), v.to_json());
                }
                Json::Object(m)
            }
        }
    }

    /// `json.dumps(obj)` Python dengan argumen bawaan.
    pub fn dumps(&self) -> String {
        let mut out = String::new();
        self.dumps_into(&mut out);
        out
    }

    fn dumps_into(&self, out: &mut String) {
        match self {
            PyValue::None => out.push_str("null"),
            PyValue::Bool(true) => out.push_str("true"),
            PyValue::Bool(false) => out.push_str("false"),
            PyValue::Int(v) => out.push_str(&v.to_string()),
            PyValue::BigInt(s) => out.push_str(s),
            PyValue::Float(f) => out.push_str(&json_float(*f)),
            PyValue::Str(s) => push_ascii_str(out, s),
            PyValue::List(items) => {
                out.push('[');
                for (n, it) in items.iter().enumerate() {
                    if n > 0 {
                        out.push_str(", ");
                    }
                    it.dumps_into(out);
                }
                out.push(']');
            }
            PyValue::Dict(items) => {
                out.push('{');
                for (n, (k, v)) in items.iter().enumerate() {
                    if n > 0 {
                        out.push_str(", ");
                    }
                    push_ascii_str(out, k);
                    out.push_str(": ");
                    v.dumps_into(out);
                }
                out.push('}');
            }
        }
    }
}

/// Int teks desimal yang masih diterima `orjson.dumps` (`[-2^63, 2^64 - 1]`) sebagai angka JSON bulat.
fn orjson_int(s: &str) -> Option<Json> {
    if let Ok(v) = s.parse::<u64>() {
        return Some(Json::from(v));
    }
    s.parse::<i64>().ok().map(Json::from)
}

/// `json.encoder.py_encode_basestring_ascii`: `ensure_ascii=True`.
fn push_ascii_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// `json.encoder.floatstr` (`allow_nan=True`): `float.__repr__`, `NaN`, `Infinity`, `-Infinity`.
fn json_float(f: f64) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        }
    } else {
        py_float_repr(f)
    }
}

/// `float.__repr__` CPython (`float_repr_style == 'short'`, `Python/pystrtod.c:format_float_short` mode `r`): satu
/// implementasi dengan `karat_core::json::py_float_repr` (digit terpendek dengan tie setengah-ke-genap seperti
/// `_Py_dg_dtoa` mode 0, G1D-3 review G1).
pub fn py_float_repr(f: f64) -> String {
    karat_core::json::py_float_repr(f)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn repr_float_python() {
        for (f, s) in [
            (716.0, "716.0"),
            (2.8549130223078554, "2.8549130223078554"),
            (1.283811813712e23, "1.283811813712e+23"),
            (7.16e-08, "7.16e-08"),
            (0.0716, "0.0716"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (0.0, "0.0"),
            (25776.0, "25776.0"),
            (71.6, "71.6"),
        ] {
            assert_eq!(py_float_repr(f), s, "{f}");
        }
    }

    #[test]
    fn dumps_python() {
        let v = PyValue::Dict(vec![
            (
                "a".into(),
                PyValue::List(vec![PyValue::Int(1), PyValue::Float(1e-7), PyValue::None]),
            ),
            ("\u{e9}\"\n".into(), PyValue::Str("x\u{7f}\u{1f600}".into())),
            ("b".into(), PyValue::BigInt("100000000000000000000".into())),
            ("c".into(), PyValue::Bool(false)),
        ]);
        assert_eq!(
            v.dumps(),
            r#"{"a": [1, 1e-07, null], "\u00e9\"\n": "x\u007f\ud83d\ude00", "b": 100000000000000000000, "c": false}"#
        );
        assert!(v.has_big_int());
        assert_eq!(v.to_json()["b"], serde_json::json!(1e20));
    }

    /// G1D-2: orjson 3.11.9 menerima int `[-2^63, 2^64 - 1]`; hanya di luar itu `orjson_dumps` jatuh ke `json.dumps`.
    #[test]
    fn batas_int_orjson() {
        let big = |s: &str| PyValue::BigInt(s.to_owned());
        assert!(!big("10000000000000000000").has_big_int());
        assert!(!big("18446744073709551615").has_big_int());
        assert!(!big("-9223372036854775808").has_big_int());
        assert!(big("18446744073709551616").has_big_int());
        assert!(big("100000000000000000000").has_big_int());
        assert!(big("-9223372036854775809").has_big_int());
        assert!(PyValue::List(vec![PyValue::Int(1), big("100000000000000000000")]).has_big_int());
        assert_eq!(
            big("10000000000000000000").to_json().to_string(),
            "10000000000000000000"
        );
        assert_eq!(Num::Pow10(19).to_py(), big("10000000000000000000"));
        assert!(!Num::Pow10(19).to_py().has_big_int());
        assert!(Num::Pow10(20).to_py().has_big_int());
    }

    #[test]
    fn num_max_dan_log() {
        assert_eq!(Num::Float(50.0).max_int(50), Num::Float(50.0));
        assert_eq!(Num::Float(2.0).max_int(50), Num::Int(50));
        assert_eq!(
            Num::Pow10(20).to_py(),
            PyValue::BigInt(format!("1{}", "0".repeat(20)))
        );
        assert_eq!(log10_py(716.0), 2.8549130223078554);
        assert_eq!(log10_py(715.0), 2.85430604180108);
    }
}
