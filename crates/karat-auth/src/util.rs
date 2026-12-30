//! Small utilities that replicate Python/Frappe functions.

use serde_json::Value as Json;

/// `frappe.utils.cstr(s)`: a string as is, None becomes `""`, otherwise `str(s)`.
pub fn cstr(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => py_str(other),
    }
}

/// Python's `str(x)` for a JSON value (repr for list/dict elements).
fn py_str(v: &Json) -> String {
    let mut out = String::new();
    write_str(&mut out, v);
    out
}

/// [`py_str`] into one shared buffer, so that element text is not copied again at every level.
fn write_str(out: &mut String, v: &Json) {
    match v {
        Json::Null => out.push_str("None"),
        Json::Bool(true) => out.push_str("True"),
        Json::Bool(false) => out.push_str("False"),
        Json::Number(n) => out.push_str(&match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (None, Some(u), _) => u.to_string(),
            (None, None, Some(f)) => karat_core::json::py_float_repr(f),
            _ => n.to_string(),
        }),
        Json::String(s) => out.push_str(s),
        Json::Array(a) => {
            out.push('[');
            for (i, v) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_repr(out, v);
            }
            out.push(']');
        }
        Json::Object(o) => {
            out.push('{');
            for (i, (k, v)) in o.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_repr_str(out, k);
                out.push_str(": ");
                write_repr(out, v);
            }
            out.push('}');
        }
    }
}

/// `repr(x)`.
fn write_repr(out: &mut String, v: &Json) {
    match v {
        Json::String(s) => write_repr_str(out, s),
        other => write_str(out, other),
    }
}

/// `repr(str)`: in single quotes (double quotes if it contains `'` without `"`).
fn write_repr_str(out: &mut String, s: &str) {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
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
            c => out.push(c),
        }
    }
    out.push(quote);
}

/// `type(x).__name__` for a JSON value.
pub fn py_type_name(v: &Json) -> &'static str {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cstr_like_python() {
        assert_eq!(cstr(&json!("abc")), "abc");
        assert_eq!(cstr(&json!(null)), "");
        assert_eq!(cstr(&json!(12)), "12");
        assert_eq!(cstr(&json!(1.5)), "1.5");
        assert_eq!(cstr(&json!(true)), "True");
        assert_eq!(cstr(&json!(["a", 1])), "['a', 1]");
        assert_eq!(cstr(&json!({"k": "it's"})), "{'k': \"it's\"}");
        assert_eq!(
            cstr(&json!([[], {}, [null, {"a\\": [-1, "'\"\n", false]}], 2.0])),
            r#"[[], {}, [None, {'a\\': [-1, '\'"\n', False]}], 2.0]"#
        );
    }

    /// Element text is not copied again at every level.
    #[test]
    fn cstr_linear_in_depth() {
        const DEPTH: usize = 900;
        let leaf = "x".repeat(4 << 20);
        let nested = (0..DEPTH).fold(json!(leaf), |v, _| Json::Array(vec![v]));
        let started = std::time::Instant::now();
        let text = cstr(&nested);
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(1), "{elapsed:?}");
        let (open, close) = ("[".repeat(DEPTH), "]".repeat(DEPTH));
        assert!(text == format!("{open}'{leaf}'{close}"));
    }
}
