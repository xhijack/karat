//! `frappe/desk/doctype/route_history/route_history.py:deferred_insert`. Called by Desk
//! (`public/js/frappe/router_history.js:save_routes`, 10 second debounce) after a "useful" route (e.g. the KT
//! Simple list), so it appears while the user idles on a list or form. The response is `{}` (the function returns
//! None).
//!
//! ```python
//! @frappe.whitelist()
//! def deferred_insert(routes: str | list[dict[str, Any]]):
//!     routes = [
//!         {"user": frappe.session.user, "route": route.get("route"), "creation": route.get("creation")}
//!         for route in frappe.parse_json(routes)
//!     ]
//!     _deferred_insert("Route History", routes)
//! ```

use crate::deferred_insert::deferred_insert as push_deferred;
use karat_core::json::parse_json;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// Path method.
pub const METHOD: &str = "frappe.desk.doctype.route_history.route_history.deferred_insert";

/// `type(x).__name__` for a value from `parse_json`.
fn py_type(v: &Json) -> &'static str {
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

/// The characters of a Python `str` one by one, lazily (without copying the whole text into a list).
struct PyStrIter {
    s: String,
    pos: usize,
}

impl Iterator for PyStrIter {
    type Item = Json;

    fn next(&mut self) -> Option<Json> {
        let c = self.s.get(self.pos..)?.chars().next()?;
        self.pos += c.len_utf8();
        Some(Json::String(c.to_string()))
    }
}

/// `for route in parsed`: list per element, dict (`frappe._dict`) per key, str per character; other scalars give
/// `TypeError: 'X' object is not iterable`. Lazy like Python iteration (SEC-4): upstream's list comprehension
/// stops at the first element that is not a dict, so a string of 2 million characters must not first be turned into
/// 2 million JSON values (~100 bytes per character).
fn py_iter(parsed: Json) -> Result<Box<dyn Iterator<Item = Json> + Send>, FrappeError> {
    match parsed {
        Json::Array(items) => Ok(Box::new(items.into_iter())),
        Json::Object(m) => Ok(Box::new(m.into_iter().map(|(k, _)| Json::String(k)))),
        Json::String(s) => Ok(Box::new(PyStrIter { s, pos: 0 })),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py_type(&other)),
        )),
    }
}

/// The contents of upstream's `routes` list (key order of the dict literal: user, route, creation).
/// `route.get(...)` on an element that is not a dict -> `AttributeError` (stops at that element).
fn route_records(user: &str, items: impl Iterator<Item = Json>) -> Result<Vec<Json>, FrappeError> {
    items
        .map(|item| match item {
            Json::Object(m) => {
                let mut r = Map::new();
                r.insert("user".into(), Json::String(user.to_owned()));
                r.insert(
                    "route".into(),
                    m.get("route").cloned().unwrap_or(Json::Null),
                );
                r.insert(
                    "creation".into(),
                    m.get("creation").cloned().unwrap_or(Json::Null),
                );
                Ok(Json::Object(r))
            }
            other => Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'get'", py_type(&other)),
            )),
        })
        .collect()
}

fn deferred_insert<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let routes = args.get("routes").cloned().unwrap_or(Json::Null);
        let records = route_records(&ctx.user, py_iter(parse_json(&routes)?)?)?;
        // `frappe/deferred_insert.py:deferred_insert`: list -> `json.dumps(records)`, then rpush.
        push_deferred(ctx, "Route History", &Json::Array(records)).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` without an HTTP method restriction.
    reg.method(
        MethodSpec::new(METHOD, deferred_insert)
            .params(&[Param::required("routes", ParamType::StrOrListOfDict)]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::json::py_json_dumps;
    use serde_json::json;

    fn list(v: Json) -> Vec<Json> {
        py_iter(v).unwrap().collect()
    }

    #[test]
    fn iteration_like_python() {
        assert_eq!(list(json!([1, 2])), vec![json!(1), json!(2)]);
        assert_eq!(list(json!({"a": 1})), vec![json!("a")]);
        assert_eq!(list(json!("ab")), vec![json!("a"), json!("b")]);
        assert_eq!(
            list(json!("é\u{1F600}")),
            vec![json!("é"), json!("\u{1F600}")]
        );
        assert!(list(json!("")).is_empty());
        for (v, t) in [
            (json!(null), "NoneType"),
            (json!(1), "int"),
            (json!(true), "bool"),
            (json!(1.5), "float"),
        ] {
            let Err(e) = py_iter(v) else {
                panic!("{t} must be a TypeError");
            };
            assert_eq!(e.exc, ExcType::TypeError);
            assert_eq!(e.message, format!("'{t}' object is not iterable"));
        }
    }

    #[test]
    fn record_route() {
        let r = route_records(
            "Administrator",
            vec![
                json!({"creation": "2026-12-07 16:06:01", "route": "List/KT Simple/List", "x": 1}),
                json!({}),
            ]
            .into_iter(),
        )
        .unwrap();
        assert_eq!(
            py_json_dumps(&Json::Array(r)),
            r#"[{"user": "Administrator", "route": "List/KT Simple/List", "creation": "2026-12-07 16:06:01"}, {"user": "Administrator", "route": null, "creation": null}]"#
        );
        let e =
            route_records("Administrator", vec![json!({}), json!(null)].into_iter()).unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError);
        assert_eq!(e.message, "'NoneType' object has no attribute 'get'");
    }

    /// SEC-4: a long string fails at the first character without being materialized per character.
    #[test]
    fn long_string_stops_at_first_character() {
        struct Counted<I>(I, usize);
        impl<I: Iterator> Iterator for Counted<I> {
            type Item = I::Item;
            fn next(&mut self) -> Option<I::Item> {
                self.1 += 1;
                self.0.next()
            }
        }
        let mut it = Counted(py_iter(json!("a".repeat(1 << 20))).unwrap(), 0);
        let e = route_records("Administrator", &mut it).unwrap_err();
        assert_eq!(e.message, "'str' object has no attribute 'get'");
        assert_eq!(it.1, 1, "only the first element is taken");
        let e =
            route_records("Administrator", py_iter(json!({"a": 1, "b": 2})).unwrap()).unwrap_err();
        assert_eq!(e.message, "'str' object has no attribute 'get'");
    }
}
