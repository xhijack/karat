//! Perilaku Python yang terlihat dari luar mesin query: nama tipe, `repr`, `sbool`, dan operasi `len`/indeks
//! pada nilai hasil `json.loads` (pesan `TypeError`/`KeyError`/`IndexError` ikut masuk body error).

use serde_json::Value as Json;

/// `type(x).__name__` untuk nilai hasil `json.loads`.
pub fn type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `bool(x)`.
pub fn truthy(v: &Json) -> bool {
    karat_core::pystr::truthy(v)
}

/// `bool(frappe.utils.sbool(x))`: `"true"`/`"1"` -> True, `"false"`/`"0"` -> False (tanpa peka huruf), selain
/// itu kebenaran nilai aslinya.
pub fn sbool(v: &Json) -> bool {
    match v {
        Json::String(s) => match s.to_lowercase().as_str() {
            "true" | "1" => true,
            "false" | "0" => false,
            _ => !s.is_empty(),
        },
        other => truthy(other),
    }
}

/// `isinstance(x, FilterValue)` dengan `FilterValue = str | int | bool` (`database/utils.py`). Float dan None
/// bukan FilterValue.
pub fn is_filter_value(v: &Json) -> bool {
    match v {
        Json::String(_) | Json::Bool(_) => true,
        Json::Number(n) => !n.is_f64(),
        _ => false,
    }
}

/// `repr(s)` untuk `str` Python.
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

/// `repr(x)` untuk nilai hasil `json.loads` (dipakai pesan `ValueError`/`KeyError` upstream).
pub fn repr(v: &Json) -> String {
    match v {
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        Json::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => karat_core::json::py_float_repr(f),
            _ => n.to_string(),
        },
        Json::String(s) => repr_str(s),
        Json::Array(items) => {
            let parts: Vec<String> = items.iter().map(repr).collect();
            format!("[{}]", parts.join(", "))
        }
        Json::Object(m) => {
            let parts: Vec<String> = m
                .iter()
                .map(|(k, v)| format!("{}: {}", repr_str(k), repr(v)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

/// `str(x)` (`cstr` untuk nilai bukan None).
pub fn str_of(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => repr(other),
    }
}

/// Kelas exception builtin dari operasi Python pada nilai JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyExc {
    TypeError,
    KeyError,
    /// Tidak ada di `karat_core::ExcType`; dijawab D-4 oleh pemanggil (lihat `QueryError::from(PyErr)`).
    IndexError,
}

/// Kegagalan operasi Python pada nilai JSON: kelas exception builtin dan pesannya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyErr {
    pub exc: PyExc,
    pub message: String,
}

impl PyErr {
    fn new(exc: PyExc, message: impl Into<String>) -> Self {
        Self {
            exc,
            message: message.into(),
        }
    }
}

/// `len(x)`.
pub fn len(v: &Json) -> Result<usize, PyErr> {
    match v {
        Json::String(s) => Ok(s.chars().count()),
        Json::Array(a) => Ok(a.len()),
        Json::Object(m) => Ok(m.len()),
        other => Err(PyErr::new(
            PyExc::TypeError,
            format!("object of type '{}' has no len()", type_name(other)),
        )),
    }
}

/// `x[i]` untuk indeks int non-negatif.
pub fn index(v: &Json, i: usize) -> Result<Json, PyErr> {
    match v {
        Json::String(s) => s
            .chars()
            .nth(i)
            .map(|c| Json::String(c.to_string()))
            .ok_or_else(|| PyErr::new(PyExc::IndexError, "string index out of range")),
        Json::Array(a) => a
            .get(i)
            .cloned()
            .ok_or_else(|| PyErr::new(PyExc::IndexError, "list index out of range")),
        // Key dict hasil JSON selalu str, jadi indeks int tidak pernah cocok.
        Json::Object(_) => Err(PyErr::new(PyExc::KeyError, i.to_string())),
        other => Err(PyErr::new(
            PyExc::TypeError,
            format!("'{}' object is not subscriptable", type_name(other)),
        )),
    }
}

/// `for x in v`: elemen list, key dict, atau karakter str.
pub fn iterate(v: &Json) -> Result<Vec<Json>, PyErr> {
    match v {
        Json::String(s) => Ok(s.chars().map(|c| Json::String(c.to_string())).collect()),
        Json::Array(a) => Ok(a.clone()),
        Json::Object(m) => Ok(m.keys().map(|k| Json::String(k.clone())).collect()),
        other => Err(PyErr::new(
            PyExc::TypeError,
            format!("'{}' object is not iterable", type_name(other)),
        )),
    }
}

/// `str.isdigit()` (versi ASCII; digit Unicode lain tidak dipakai nama field Frappe).
pub fn is_digit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// `str.isalnum()`.
pub fn is_alnum(s: &str) -> bool {
    !s.is_empty() && s.chars().all(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn repr_seperti_python() {
        assert_eq!(repr(&json!("foo")), "'foo'");
        assert_eq!(repr(&json!("it's")), "\"it's\"");
        assert_eq!(
            repr(&json!(["a", 1, 1.5, true, null])),
            "['a', 1, 1.5, True, None]"
        );
        assert_eq!(repr(&json!({"k": [1]})), "{'k': [1]}");
        assert_eq!(repr(&json!(1e16)), "1e+16");
    }

    #[test]
    fn sbool_dan_filtervalue() {
        assert!(sbool(&json!("1")));
        assert!(!sbool(&json!("false")));
        assert!(sbool(&json!("yes")));
        assert!(!sbool(&json!(0)));
        assert!(is_filter_value(&json!(1)));
        assert!(!is_filter_value(&json!(1.5)));
        assert!(!is_filter_value(&json!(null)));
    }

    #[test]
    fn len_dan_indeks() {
        assert_eq!(len(&json!("abc")), Ok(3));
        assert_eq!(index(&json!("abc"), 1), Ok(json!("b")));
        assert_eq!(
            index(&json!({"a": 1}), 1).map_err(|e| e.message),
            Err("1".to_owned())
        );
        assert_eq!(
            len(&json!(5)).map_err(|e| e.message),
            Err("object of type 'int' has no len()".to_owned())
        );
    }
}
