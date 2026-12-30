//! Python behaviour that is visible from outside the query engine: type names, `repr`, `sbool`, and `len`/index
//! operations on `json.loads` values (the `TypeError`/`KeyError`/`IndexError` messages end up in the error body).

use serde_json::Value as Json;

/// `type(x).__name__` for a `json.loads` value.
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

/// `bool(frappe.utils.sbool(x))`: `"true"`/`"1"` -> True, `"false"`/`"0"` -> False (case insensitive), otherwise
/// the truth value of the original value.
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

/// `isinstance(x, FilterValue)` with `FilterValue = str | int | bool` (`database/utils.py`). Float and None
/// are not a FilterValue.
pub fn is_filter_value(v: &Json) -> bool {
    match v {
        Json::String(_) | Json::Bool(_) => true,
        Json::Number(n) => !n.is_f64(),
        _ => false,
    }
}

pub use karat_core::pystr::repr_str;

/// `repr(x)` for a `json.loads` value (used by upstream's `ValueError`/`KeyError` messages).
pub fn repr(v: &Json) -> String {
    let mut out = String::new();
    write_repr(&mut out, v);
    out
}

/// All levels write to one `out`, so the cost is the length of the result, not multiplied by its depth.
fn write_repr(out: &mut String, v: &Json) {
    match v {
        Json::Null => out.push_str("None"),
        Json::Bool(true) => out.push_str("True"),
        Json::Bool(false) => out.push_str("False"),
        Json::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => out.push_str(&karat_core::json::py_float_repr(f)),
            _ => out.push_str(&n.to_string()),
        },
        Json::String(s) => out.push_str(&repr_str(s)),
        Json::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_repr(out, v);
            }
            out.push(']');
        }
        Json::Object(m) => {
            out.push('{');
            for (i, (k, v)) in m.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&repr_str(k));
                out.push_str(": ");
                write_repr(out, v);
            }
            out.push('}');
        }
    }
}

/// `str(x)` (`cstr` for a value that is not None).
pub fn str_of(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => repr(other),
    }
}

/// Builtin exception class of a Python operation on a JSON value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyExc {
    TypeError,
    KeyError,
    /// `ExcType::IndexError` (builtins, 500).
    IndexError,
}

/// Failure of a Python operation on a JSON value: the builtin exception class and its message.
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

/// `x[i]` for a non-negative int index.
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
        // Dict keys from JSON are always str, so an int index never matches.
        Json::Object(_) => Err(PyErr::new(PyExc::KeyError, i.to_string())),
        other => Err(PyErr::new(
            PyExc::TypeError,
            format!("'{}' object is not subscriptable", type_name(other)),
        )),
    }
}

/// `for x in v`: list elements, dict keys, or str characters.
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

/// `str.isdigit()` (ASCII version; Frappe field names do not use other Unicode digits).
pub fn is_digit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// `str.isalnum()`.
pub fn is_alnum(s: &str) -> bool {
    !s.is_empty() && s.chars().all(char::is_alphanumeric)
}

/// `Python/suggestions.c`: the cost of a move and of an upper/lower case difference.
const MOVE_COST: usize = 2;
const CASE_COST: usize = 1;
const MAX_STRING_SIZE: usize = 40;
const MAX_CANDIDATE_ITEMS: usize = 750;

/// `substitution_cost(a, b)` (byte UTF-8).
fn substitution_cost(a: u8, b: u8) -> usize {
    if a & 31 != b & 31 {
        return MOVE_COST;
    }
    if a == b {
        return 0;
    }
    if a.eq_ignore_ascii_case(&b) {
        CASE_COST
    } else {
        MOVE_COST
    }
}

/// CPython's `levenshtein_distance(a, b, max_cost)`: common affixes are dropped, a result > `max_cost` means failure.
fn levenshtein(a: &[u8], b: &[u8], max_cost: usize) -> usize {
    let (mut a, mut b) = (a, b);
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        if x != y {
            break;
        }
        a = &a[1..];
        b = &b[1..];
    }
    while let (Some(x), Some(y)) = (a.last(), b.last()) {
        if x != y {
            break;
        }
        a = &a[..a.len() - 1];
        b = &b[..b.len() - 1];
    }
    if a.is_empty() || b.is_empty() {
        return (a.len() + b.len()) * MOVE_COST;
    }
    if a.len() > MAX_STRING_SIZE || b.len() > MAX_STRING_SIZE {
        return max_cost + 1;
    }
    if b.len() < a.len() {
        std::mem::swap(&mut a, &mut b);
    }
    if (b.len() - a.len()) * MOVE_COST > max_cost {
        return max_cost + 1;
    }
    let mut buffer: Vec<usize> = (1..=a.len()).map(|i| i * MOVE_COST).collect();
    let mut result = 0;
    for (b_index, &code) in b.iter().enumerate() {
        let mut distance = b_index * MOVE_COST;
        result = distance;
        let mut minimum = usize::MAX;
        for (index, slot) in buffer.iter_mut().enumerate() {
            let substitute = distance + substitution_cost(code, a[index]);
            distance = *slot;
            let insert_delete = result.min(distance) + MOVE_COST;
            result = insert_delete.min(substitute);
            *slot = result;
            minimum = minimum.min(result);
        }
        if minimum > max_cost {
            return max_cost + 1;
        }
    }
    result
}

/// `_Py_CalculateSuggestions(dir, name)`: the closest candidate for the `Did you mean '...'?` message (CPython 3.14:
/// `got an unexpected keyword argument`, `AttributeError`). A candidate equal to `name` is skipped; the first one
/// wins if the distance is the same.
pub fn suggestion<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    if candidates.len() >= MAX_CANDIDATE_ITEMS {
        return None;
    }
    let mut best: Option<(&'a str, usize)> = None;
    for &item in candidates {
        if item == name {
            continue;
        }
        let mut max_distance = (name.len() + item.len() + 3) * MOVE_COST / 6;
        if let Some((_, d)) = best {
            max_distance = max_distance.min(d.saturating_sub(1));
        }
        let distance = levenshtein(name.as_bytes(), item.as_bytes(), max_distance);
        if distance > max_distance {
            continue;
        }
        if best.is_none_or(|(_, d)| distance < d) {
            best = Some((item, distance));
        }
    }
    best.map(|(s, _)| s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn repr_like_python() {
        assert_eq!(repr(&json!("foo")), "'foo'");
        assert_eq!(repr(&json!("it's")), "\"it's\"");
        assert_eq!(
            repr(&json!(["a", 1, 1.5, true, null])),
            "['a', 1, 1.5, True, None]"
        );
        assert_eq!(repr(&json!({"k": [1]})), "{'k': [1]}");
        assert_eq!(repr(&json!(1e16)), "1e+16");
        assert_eq!(
            repr(&json!({"a": {"b": [], "c": {}}, "d\n": [[1, 2], "x"]})),
            "{'a': {'b': [], 'c': {}}, 'd\\n': [[1, 2], 'x']}"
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
                let text = repr(v);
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

    #[test]
    fn sbool_and_filtervalue() {
        assert!(sbool(&json!("1")));
        assert!(!sbool(&json!("false")));
        assert!(sbool(&json!("yes")));
        assert!(!sbool(&json!(0)));
        assert!(is_filter_value(&json!(1)));
        assert!(!is_filter_value(&json!(1.5)));
        assert!(!is_filter_value(&json!(null)));
    }

    /// Comparison with the oracle's CPython 3.14.8 (`execute(None, **{k: 1})` with the signature of
    /// `DatabaseQuery.execute`).
    #[test]
    fn suggestions_like_cpython() {
        let params = [
            "self",
            "fields",
            "filters",
            "or_filters",
            "group_by",
            "order_by",
            "limit",
            "limit_start",
            "as_list",
            "debug",
            "ignore_permissions",
            "user",
            "pluck",
            "parent_doctype",
        ];
        for (name, want) in [
            ("parenttype", Some("parent_doctype")),
            ("docstatus", None),
            ("foo", None),
            ("Fields", Some("fields")),
            ("filter", Some("filters")),
            ("orderby", Some("order_by")),
            ("limitstart", Some("limit_start")),
            ("self_", Some("self")),
            ("slf", Some("self")),
            ("as_dict", Some("as_list")),
            ("ignore_permission", Some("ignore_permissions")),
            ("userx", Some("user")),
            ("debu", Some("debug")),
            ("fields_", Some("fields")),
            ("PLUCK", None),
            ("or-filters", Some("or_filters")),
            ("x", None),
        ] {
            assert_eq!(suggestion(name, &params), want, "{name}");
        }
        assert_eq!(suggestion(&"a".repeat(45), &params), None);
    }

    #[test]
    fn len_and_index() {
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
