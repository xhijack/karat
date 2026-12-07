//! Semantik nilai Python untuk [`Value`] dokumen: konversi dari JSON klien (`json.loads`), `bool(x)`, `x == y`,
//! dan `str(x)` (`cstr`). Dipakai serializer, validasi, dan diff Version supaya perbandingan dan koersi meniru
//! objek Python di `Document.__dict__`, bukan nilai yang sudah dinormalisasi.

use karat_core::Value;
use karat_core::json::py_float_repr;
use karat_core::value::{format_timedelta, py_str_date, py_str_datetime};
use serde_json::Value as Json;

/// `json.loads` -> objek Python -> [`Value`]: int JSON tetap int, desimal tetap float, `true`/`false` tetap bool
/// (`Value::Json(Bool)`, karena `bool` adalah subkelas `int` yang lolos `isinstance(v, int)`), string tetap
/// string (tanggal tidak di-parse), list dan dict tetap JSON.
pub fn from_json(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(_) | Json::Array(_) | Json::Object(_) => Value::Json(j.clone()),
        Json::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => Value::Int(i),
            (None, Some(f)) if !n.is_u64() => Value::Float(f),
            _ => Value::Json(j.clone()),
        },
        Json::String(s) => Value::Str(s.clone()),
    }
}

/// `type(x).__name__` Python untuk nilai dokumen (pesan `TypeError`/`AttributeError`).
pub fn py_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) => "str",
        Value::Date(_) => "datetime.date",
        Value::Datetime(_) => "datetime.datetime",
        Value::Time(_) => "datetime.timedelta",
        Value::Json(Json::Bool(_)) => "bool",
        Value::Json(Json::Array(_)) => "list",
        Value::Json(Json::Object(_)) => "dict",
        Value::Json(Json::String(_)) => "str",
        Value::Json(Json::Null) => "NoneType",
        Value::Json(Json::Number(n)) if n.is_f64() => "float",
        Value::Json(Json::Number(_)) => "int",
    }
}

/// `bool(x)`.
pub fn truthy(v: &Value) -> bool {
    karat_core::meta::value_truthy(Some(v))
}

/// `isinstance(v, bool)`.
pub fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Json(Json::Bool(b)) => Some(*b),
        _ => None,
    }
}

/// Nilai numerik Python (`int`, `bool`, `float`) sebagai f64, untuk perbandingan.
fn numeric(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Json(Json::Bool(b)) => Some(f64::from(u8::from(*b))),
        Value::Json(Json::Number(n)) => n.as_f64(),
        _ => None,
    }
}

/// `a == b` Python: `int`/`float`/`bool` dibandingkan secara numerik (`0 == 0.0`, `True == 1`), tipe lain harus
/// sama persis (`date != "2026-12-07"`, `date != datetime`, `None` hanya sama dengan `None`).
pub fn py_eq(a: &Value, b: &Value) -> bool {
    if let (Some(x), Some(y)) = (numeric(a), numeric(b)) {
        // Int vs Int dibandingkan tepat (tanpa lewat f64).
        if let (Value::Int(i), Value::Int(j)) = (a, b) {
            return i == j;
        }
        return x == y;
    }
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Date(x), Value::Date(y)) => x == y,
        (Value::Datetime(x), Value::Datetime(y)) => x == y,
        (Value::Time(x), Value::Time(y)) => x == y,
        (Value::Json(x), Value::Json(y)) => x == y,
        _ => false,
    }
}

/// `cstr(x)` = `frappe.as_unicode(x)`: `None` -> `""`, string apa adanya, selain itu `str(x)`.
///
/// `str(timedelta)` Python berbeda dengan `format_timedelta`; hanya bentuk tanpa hari yang sama, dan Karat M1
/// tidak memformat Time lewat jalur ini. `str()` list/dict memakai repr Python yang tidak di-port: hasilnya JSON
/// kompak (pemanggil yang hasilnya terlihat dari luar menolak list/dict lebih dulu).
pub fn cstr(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => py_float_repr(*f),
        Value::Str(s) => s.clone(),
        Value::Date(d) => py_str_date(d),
        Value::Datetime(dt) => py_str_datetime(dt),
        Value::Time(td) => format_timedelta(*td),
        Value::Json(Json::Bool(true)) => "True".to_owned(),
        Value::Json(Json::Bool(false)) => "False".to_owned(),
        Value::Json(Json::String(s)) => s.clone(),
        Value::Json(Json::Null) => String::new(),
        Value::Json(j) => j.to_string(),
    }
}

/// `repr(x)` Python untuk nilai hasil `json.loads` (`None`, `True`, int, float, str, list, dict). None bila ada
/// string dengan karakter non-ASCII: `repr` meng-escape karakter yang tidak `isprintable()` menurut kategori Unicode,
/// yang tidak di-port (pemanggil menjawab D-4).
pub fn py_repr_json(j: &Json) -> Option<String> {
    Some(match j {
        Json::Null => "None".to_owned(),
        Json::Bool(true) => "True".to_owned(),
        Json::Bool(false) => "False".to_owned(),
        Json::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (None, Some(u), _) => u.to_string(),
            (None, None, Some(f)) => py_float_repr(f),
            _ => return None,
        },
        Json::String(s) if s.is_ascii() => karat_core::pystr::repr_str(s),
        Json::String(_) => return None,
        Json::Array(items) => {
            let parts = items.iter().map(py_repr_json).collect::<Option<Vec<_>>>()?;
            format!("[{}]", parts.join(", "))
        }
        Json::Object(map) => {
            let mut parts = Vec::with_capacity(map.len());
            for (k, v) in map {
                if !k.is_ascii() {
                    return None;
                }
                parts.push(format!(
                    "{}: {}",
                    karat_core::pystr::repr_str(k),
                    py_repr_json(v)?
                ));
            }
            format!("{{{}}}", parts.join(", "))
        }
    })
}

/// Teks `str` Python bila nilainya `str`.
pub fn as_str(v: &Value) -> Option<&str> {
    match v {
        Value::Str(s) => Some(s),
        Value::Json(Json::String(s)) => Some(s),
        _ => None,
    }
}

/// `isinstance(v, list)`.
pub fn is_list(v: &Value) -> bool {
    matches!(v, Value::Json(Json::Array(_)))
}

/// `isinstance(v, dict)`.
pub fn is_dict(v: &Value) -> bool {
    matches!(v, Value::Json(Json::Object(_)))
}

/// `len(s)` Python untuk `str`: jumlah code point.
pub fn py_len(s: &str) -> usize {
    s.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn from_json_seperti_json_loads() {
        assert_eq!(from_json(&json!(3)), Value::Int(3));
        assert_eq!(from_json(&json!(3.0)), Value::Float(3.0));
        assert_eq!(from_json(&json!("3")), Value::from("3"));
        assert_eq!(from_json(&json!(null)), Value::Null);
        assert_eq!(from_json(&json!(true)), Value::Json(json!(true)));
        assert_eq!(from_json(&json!([1])), Value::Json(json!([1])));
    }

    #[test]
    fn eq_seperti_python() {
        assert!(py_eq(&Value::Int(0), &Value::Float(0.0)));
        assert!(py_eq(&Value::Json(json!(true)), &Value::Int(1)));
        assert!(!py_eq(&Value::Int(5), &Value::from("5")));
        assert!(!py_eq(&Value::Null, &Value::from("")));
        assert!(py_eq(&Value::Null, &Value::Null));
        let d = time::macros::date!(2026 - 12 - 07);
        assert!(!py_eq(&Value::Date(d), &Value::from("2026-12-07")));
        assert!(!py_eq(&Value::Date(d), &Value::Datetime(d.midnight())));
    }

    #[test]
    fn cstr_seperti_python() {
        assert_eq!(cstr(&Value::Null), "");
        assert_eq!(cstr(&Value::Float(1.0)), "1.0");
        assert_eq!(cstr(&Value::Float(1e16)), "1e+16");
        assert_eq!(cstr(&Value::Json(json!(true))), "True");
        assert_eq!(cstr(&Value::Int(7)), "7");
    }

    /// DOC-7: `str(list/dict)` Python untuk pesan AssertionError (dicek di oracle).
    #[test]
    fn repr_json_seperti_python() {
        assert_eq!(
            py_repr_json(&json!([1, "it's", null, true, 2.5, {"k": [1e16]}])).as_deref(),
            Some("[1, \"it's\", None, True, 2.5, {'k': [1e+16]}]")
        );
        assert_eq!(py_repr_json(&json!({"a": 1})).as_deref(), Some("{'a': 1}"));
        assert_eq!(py_repr_json(&json!(["\n"])).as_deref(), Some("['\\n']"));
        assert_eq!(py_repr_json(&json!(["é"])), None, "non-ASCII: D-4");
    }
}
