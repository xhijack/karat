//! Python value semantics for the document [`Value`]: conversion from client JSON (`json.loads`), `bool(x)`, `x == y`,
//! and `str(x)` (`cstr`). Used by the serializer, validation, and the Version diff so that comparison and coercion
//! follow the Python objects in `Document.__dict__`, not values that are already normalised.

use karat_core::json::py_float_repr;
use karat_core::value::{format_timedelta, py_str_date, py_str_datetime};
use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::borrow::Cow;

/// `json.loads` -> Python object -> [`Value`]: a JSON int stays int, a decimal stays float, `true`/`false` stay bool
/// (`Value::Json(Bool)`, because `bool` is a subclass of `int` that passes `isinstance(v, int)`), a string stays a
/// string (dates are not parsed), list and dict stay JSON.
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

/// Python `type(x).__name__` for a document value (`TypeError`/`AttributeError` messages).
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

/// `list(x)` for a value from `json.loads`: list elements, dict keys, or the characters of a text. Other types
/// `TypeError`.
pub fn json_iter(v: &Json) -> FrappeResult<Cow<'_, [Json]>> {
    match v {
        Json::Array(items) => Ok(Cow::Borrowed(items)),
        Json::Object(map) => Ok(map.keys().map(|k| Json::String(k.clone())).collect()),
        Json::String(s) => Ok(s.chars().map(|c| Json::String(c.into())).collect()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "'{}' object is not iterable",
                karat_db::query::py::type_name(other)
            ),
        )),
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

/// Numeric Python value (`int`, `bool`, `float`) as f64, for comparison.
pub(crate) fn numeric(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Json(Json::Bool(b)) => Some(f64::from(u8::from(*b))),
        Value::Json(Json::Number(n)) => n.as_f64(),
        _ => None,
    }
}

/// Python `a == b`: `int`/`float`/`bool` are compared numerically (`0 == 0.0`, `True == 1`), other types must be
/// exactly equal (`date != "2026-12-07"`, `date != datetime`, `None` only equals `None`).
pub fn py_eq(a: &Value, b: &Value) -> bool {
    if let (Some(x), Some(y)) = (numeric(a), numeric(b)) {
        // Int vs Int is compared exactly (not through f64).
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

/// `cstr(x)` = `frappe.as_unicode(x)`: `None` -> `""`, a string as is, otherwise `str(x)`.
///
/// Python `str(timedelta)` differs from `format_timedelta`; only the form without days is the same, and Karat M1 does
/// not format Time through this path. `str()` of list/dict uses the Python repr, which is not ported: the result is
/// compact JSON (callers whose result is visible from outside reject list/dict first).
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

/// Python `repr(x)` for a value from `json.loads` (`None`, `True`, int, float, str, list, dict). None when there is a
/// string with a non-ASCII character: `repr` escapes characters that are not `isprintable()` by Unicode category,
/// which is not ported (the caller answers D-4).
pub fn py_repr_json(j: &Json) -> Option<String> {
    let mut out = String::new();
    write_repr_json(&mut out, j)?;
    Some(out)
}

/// All levels write to one `out`, so the cost is the length of the result, not multiplied by its depth.
fn write_repr_json(out: &mut String, j: &Json) -> Option<()> {
    let ascii = |s: &str| s.is_ascii().then(|| karat_core::pystr::repr_str(s));
    match j {
        Json::Null => out.push_str("None"),
        Json::Bool(true) => out.push_str("True"),
        Json::Bool(false) => out.push_str("False"),
        Json::Number(n) => out.push_str(&match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (None, Some(u), _) => u.to_string(),
            (None, None, f) => py_float_repr(f?),
        }),
        Json::String(s) => out.push_str(&ascii(s)?),
        Json::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_repr_json(out, v)?;
            }
            out.push(']');
        }
        Json::Object(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&ascii(k)?);
                out.push_str(": ");
                write_repr_json(out, v)?;
            }
            out.push('}');
        }
    }
    Some(())
}

/// Python `str` text when the value is a `str`.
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

/// Python `len(s)` for `str`: the number of code points.
pub fn py_len(s: &str) -> usize {
    s.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn from_json_like_json_loads() {
        assert_eq!(from_json(&json!(3)), Value::Int(3));
        assert_eq!(from_json(&json!(3.0)), Value::Float(3.0));
        assert_eq!(from_json(&json!("3")), Value::from("3"));
        assert_eq!(from_json(&json!(null)), Value::Null);
        assert_eq!(from_json(&json!(true)), Value::Json(json!(true)));
        assert_eq!(from_json(&json!([1])), Value::Json(json!([1])));
    }

    #[test]
    fn eq_like_python() {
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
    fn cstr_like_python() {
        assert_eq!(cstr(&Value::Null), "");
        assert_eq!(cstr(&Value::Float(1.0)), "1.0");
        assert_eq!(cstr(&Value::Float(1e16)), "1e+16");
        assert_eq!(cstr(&Value::Json(json!(true))), "True");
        assert_eq!(cstr(&Value::Int(7)), "7");
    }

    /// DOC-7: Python `str(list/dict)` for the AssertionError message (checked on the oracle).
    #[test]
    fn json_repr_like_python() {
        assert_eq!(
            py_repr_json(&json!([1, "it's", null, true, 2.5, {"k": [1e16]}])).as_deref(),
            Some("[1, \"it's\", None, True, 2.5, {'k': [1e+16]}]")
        );
        assert_eq!(py_repr_json(&json!({"a": 1})).as_deref(), Some("{'a': 1}"));
        assert_eq!(py_repr_json(&json!(["\n"])).as_deref(), Some("['\\n']"));
        assert_eq!(py_repr_json(&json!(["é"])), None, "non-ASCII: D-4");
        assert_eq!(py_repr_json(&json!([{"é": 1}])), None, "non-ASCII: D-4");
        assert_eq!(
            py_repr_json(&json!({"a": {"b": [], "c": {}}, "d": [[1, 2], 3]})).as_deref(),
            Some("{'a': {'b': [], 'c': {}}, 'd': [[1, 2], 3]}")
        );
    }

    /// The innermost content is copied once, not once per level: 1,000 levels are almost as fast as the content alone.
    #[test]
    fn repr_proportional_to_its_output() {
        let leaf = json!("x".repeat(1024 * 1024));
        let deep = (0..1_000).fold(leaf.clone(), |v, i| {
            if i % 2 == 0 {
                Json::Array(vec![v])
            } else {
                Json::Object([("k".to_owned(), v)].into_iter().collect())
            }
        });
        let fastest = |v| {
            let run = |_| {
                let start = std::time::Instant::now();
                let text = py_repr_json(v).unwrap();
                (start.elapsed(), text.len())
            };
            (0..3).map(run).min().unwrap()
        };
        let ((leaf, short), (deep, long)) = (fastest(&leaf), fastest(&deep));
        println!(
            "TIME repr {} us, its content only {} us",
            deep.as_micros(),
            leaf.as_micros()
        );
        assert_eq!(long, short + 500 * "[]".len() + 500 * "{'k': }".len());
        assert!(deep < leaf * 3, "{deep:?} {leaf:?}");
    }
}
