//! Utilitas kecil yang meniru fungsi Python/Frappe.

use serde_json::Value as Json;

/// `frappe.utils.cstr(s)`: string apa adanya, None menjadi `""`, selain itu `str(s)`.
pub fn cstr(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => py_str(other),
    }
}

/// `str(x)` Python untuk nilai JSON (repr untuk elemen list/dict).
fn py_str(v: &Json) -> String {
    match v {
        Json::Null => "None".to_owned(),
        Json::Bool(true) => "True".to_owned(),
        Json::Bool(false) => "False".to_owned(),
        Json::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (None, Some(u), _) => u.to_string(),
            (None, None, Some(f)) => karat_core::json::py_float_repr(f),
            _ => n.to_string(),
        },
        Json::String(s) => s.clone(),
        Json::Array(a) => {
            let items: Vec<String> = a.iter().map(py_repr).collect();
            format!("[{}]", items.join(", "))
        }
        Json::Object(o) => {
            let items: Vec<String> = o
                .iter()
                .map(|(k, v)| format!("{}: {}", py_repr(&Json::String(k.clone())), py_repr(v)))
                .collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

/// `repr(x)`: string dalam kutip tunggal (kutip ganda bila memuat `'` tanpa `"`).
fn py_repr(v: &Json) -> String {
    match v {
        Json::String(s) => {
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
                    c => out.push(c),
                }
            }
            out.push(quote);
            out
        }
        other => py_str(other),
    }
}

/// `type(x).__name__` untuk nilai JSON.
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
    fn cstr_seperti_python() {
        assert_eq!(cstr(&json!("abc")), "abc");
        assert_eq!(cstr(&json!(null)), "");
        assert_eq!(cstr(&json!(12)), "12");
        assert_eq!(cstr(&json!(1.5)), "1.5");
        assert_eq!(cstr(&json!(true)), "True");
        assert_eq!(cstr(&json!(["a", 1])), "['a', 1]");
        assert_eq!(cstr(&json!({"k": "it's"})), "{'k': \"it's\"}");
    }
}
