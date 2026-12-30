//! Request encoding as in a browser that runs Desk.
//!
//! - Desk builds GET queries with `encodeURIComponent` (space `%20`, HAR `getdoctype?doctype=KT%20Simple`).
//! - POST/QUERY bodies are sent as `application/x-www-form-urlencoded` in the style of `URLSearchParams`
//!   (space `+`, HAR `doctype=KT+Simple`).

use crate::template::value_text;
use serde_json::Value;
use std::fmt::Write;

fn push_pct(out: &mut String, b: u8) {
    // Writing to a String never fails.
    let _ = write!(out, "%{b:02X}");
}

/// `encodeURIComponent`: passes `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
pub fn uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            push_pct(&mut out, b);
        }
    }
    out
}

/// Serialization of `application/x-www-form-urlencoded` (WHATWG, the same as `URLSearchParams`):
/// passes `A-Z a-z 0-9 * - . _`, a space becomes `+`.
pub fn form_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"*-._".contains(&b) {
            out.push(char::from(b));
        } else if b == b' ' {
            out.push('+');
        } else {
            push_pct(&mut out, b);
        }
    }
    out
}

/// Parameter value as Desk sends it: objects/arrays go through `JSON.stringify`, null is empty.
pub fn param_text(v: &Value) -> String {
    match v {
        Value::Array(_) | Value::Object(_) => v.to_string(),
        other => value_text(other),
    }
}

/// Form body from a mapping, key order is kept.
pub fn form_body(map: &serde_json::Map<String, Value>) -> String {
    map.iter()
        .map(|(k, v)| format!("{}={}", form_component(k), form_component(&param_text(v))))
        .collect::<Vec<_>>()
        .join("&")
}

/// Query string from a mapping, key order is kept.
pub fn query_string(map: &serde_json::Map<String, Value>) -> String {
    map.iter()
        .map(|(k, v)| format!("{}={}", uri_component(k), uri_component(&param_text(v))))
        .collect::<Vec<_>>()
        .join("&")
}

/// Encode bytes that are invalid in a request target (e.g. a space in `/api/resource/KT Simple`).
/// `%` is left alone: a path in a scenario may already be encoded.
pub fn request_target(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?%".contains(&b) {
            out.push(char::from(b));
        } else {
            push_pct(&mut out, b);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn desk_reportview_body_matches_har() {
        // Part of the body of HAR #126 (QUERY frappe.desk.reportview.get).
        let form = json!({
            "doctype": "KT Simple",
            "fields": ["`tabKT Simple`.`name`"],
            "filters": [],
            "order_by": "`tabKT Simple`.`creation` desc",
            "group_by": "",
            "with_comment_count": 1
        });
        assert_eq!(
            form_body(form.as_object().unwrap()),
            "doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%5D&filters=%5B%5D\
             &order_by=%60tabKT+Simple%60.%60creation%60+desc&group_by=&with_comment_count=1"
        );
    }

    #[test]
    fn desk_get_query_matches_har() {
        // HAR #125: get_list (List Filter).
        let q = json!({"filters": {"reference_doctype": "KT Simple"}, "doctype": "List Filter", "_": "1"});
        assert_eq!(
            query_string(q.as_object().unwrap()),
            "filters=%7B%22reference_doctype%22%3A%22KT%20Simple%22%7D&doctype=List%20Filter&_=1"
        );
    }

    #[test]
    fn savedocs_doc_matches_desk() {
        let form =
            json!({"doc": {"name": "new-kt-simple-1", "qty": 3, "__islocal": 1}, "action": "Save"});
        assert_eq!(
            form_body(form.as_object().unwrap()),
            "doc=%7B%22name%22%3A%22new-kt-simple-1%22%2C%22qty%22%3A3%2C%22__islocal%22%3A1%7D&action=Save"
        );
    }

    #[test]
    fn component_differences() {
        assert_eq!(uri_component("a b!'()*~"), "a%20b!'()*~");
        assert_eq!(form_component("a b!'()*~"), "a+b%21%27%28%29*%7E");
        assert_eq!(uri_component("é"), "%C3%A9");
        assert_eq!(param_text(&Value::Null), "");
        assert_eq!(param_text(&json!(false)), "false");
    }

    #[test]
    fn request_target_encodes_space_only_where_needed() {
        assert_eq!(
            request_target("/api/resource/KT Simple?x=a%20b"),
            "/api/resource/KT%20Simple?x=a%20b"
        );
    }
}
