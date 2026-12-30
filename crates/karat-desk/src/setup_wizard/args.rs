//! Arguments of the setup wizard methods: `setup_wizard.py:sanitize_input` and `parse_args`.

use karat_core::pystr::{py_strip, truthy};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json};

/// `parse_args(sanitize_input(value))`: the JSON is read, HTML tags are removed from top-level string values, then
/// the whitespace at their edges. An empty dict means `frappe.local.form_dict`.
pub fn parse(ctx: &Ctx, value: Option<&Json>) -> FrappeResult<Map<String, Json>> {
    let value = match value {
        Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s)?,
        Some(v) => v.clone(),
        None => Json::Null,
    };
    let Json::Object(mut args) = value else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'items'",
                karat_db::query::py::type_name(&value)
            ),
        ));
    };
    for v in args.values_mut() {
        if let Json::String(s) = v
            && karat_core::markdown::is_html(s)
        {
            *s = crate::www::template_page::strip_html_tags(s);
        }
    }
    if args.is_empty() {
        args = ctx.form_dict.clone();
    }
    for v in args.values_mut() {
        if let Json::String(s) = v {
            let stripped = py_strip(s);
            if stripped.len() != s.len() {
                *s = stripped.to_owned();
            }
        }
    }
    Ok(args)
}

/// A truthy `args.get(key)` value as a string.
pub fn text<'a>(args: &'a Map<String, Json>, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
}

/// `bool(args.get(key))`.
pub fn is_set(args: &Map<String, Json>, key: &str) -> bool {
    args.get(key).is_some_and(truthy)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn text_and_truthy_values() {
        let args = json!({ "a": "x", "b": "", "c": 1, "d": 0 });
        let args = args.as_object().unwrap();
        assert_eq!(text(args, "a"), Some("x"));
        assert_eq!(text(args, "b"), None);
        assert_eq!(text(args, "c"), None);
        assert!(is_set(args, "c") && !is_set(args, "d") && !is_set(args, "e"));
    }
}
