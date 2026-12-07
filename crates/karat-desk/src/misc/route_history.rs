//! `frappe/desk/doctype/route_history/route_history.py:deferred_insert`. Dipanggil Desk
//! (`public/js/frappe/router_history.js:save_routes`, debounce 10 detik) setelah route yang "berguna" (mis. list
//! KT Simple), jadi muncul saat user diam di list atau form. Respons `{}` (fungsi mengembalikan None).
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
use karat_core::json::{parse_json, py_json_dumps};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// Path method.
pub const METHOD: &str = "frappe.desk.doctype.route_history.route_history.deferred_insert";

/// `type(x).__name__` untuk nilai hasil `parse_json`.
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

/// Karakter `str` Python satu per satu, malas (tanpa menyalin seluruh teks menjadi list).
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

/// `for route in parsed`: list per elemen, dict (`frappe._dict`) per key, str per karakter; skalar lain
/// `TypeError: 'X' object is not iterable`. Malas seperti iterasi Python (SEC-4): list comprehension upstream
/// berhenti di elemen pertama yang bukan dict, jadi string 2 juta karakter tidak boleh lebih dulu diubah menjadi
/// 2 juta nilai JSON (~100 byte per karakter).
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

/// Isi list `routes` upstream (urutan key dict literal: user, route, creation). `route.get(...)` pada elemen
/// bukan dict -> `AttributeError` (berhenti di elemen itu).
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
        // `frappe/deferred_insert.py:deferred_insert`: list -> `json.dumps(records)` lalu rpush.
        push_deferred(
            &ctx.site,
            "Route History",
            py_json_dumps(&Json::Array(records)),
        );
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` tanpa batasan method HTTP.
    reg.method(
        MethodSpec::new(METHOD, deferred_insert)
            .params(&[Param::required("routes", ParamType::StrOrListOfDict)]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn list(v: Json) -> Vec<Json> {
        py_iter(v).unwrap().collect()
    }

    #[test]
    fn iterasi_seperti_python() {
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
                panic!("{t} harus TypeError");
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

    /// SEC-4: string panjang gagal di karakter pertama tanpa dimaterialisasi per karakter.
    #[test]
    fn string_panjang_berhenti_di_karakter_pertama() {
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
        assert_eq!(it.1, 1, "hanya elemen pertama yang diambil");
        let e =
            route_records("Administrator", py_iter(json!({"a": 1, "b": 2})).unwrap()).unwrap_err();
        assert_eq!(e.message, "'str' object has no attribute 'get'");
    }
}
