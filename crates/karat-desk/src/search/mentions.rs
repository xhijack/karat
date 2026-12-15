//! `frappe/desk/search.py:get_names_for_mentions` (564-600, M5 S19, M5-D13): saran `@mention` editor komentar.
//!
//! `get_users_for_mentions` dan `get_user_groups` di-cache upstream (`frappe.cache.get_value("users_for_mentions")`,
//! `"user_groups"`) dan dihapus setiap User/User Group berubah (`user.py` 230/374/377/674, `user_group.py` 24/27).
//! Karat membaca DB setiap request: hasilnya sama selama invalidasi upstream lengkap (tanpa kunci Redis bersama
//! yang perlu dijaga sinkron dengan controller User).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

const GET_NAMES_FOR_MENTIONS: &str = "frappe.desk.search.get_names_for_mentions";

/// `MAX_MENTIONS_PAGE_LENGTH`.
const MAX_MENTIONS_PAGE_LENGTH: i64 = 20;

/// `get_users_for_mentions()`: `frappe.get_all("User", fields=["name as id", "full_name as value", "email"],
/// filters={name not in (Administrator, Guest), allowed_in_mentions, System User, enabled})`, urut bawaan
/// `creation desc`.
async fn users_for_mentions(ctx: &mut Ctx) -> FrappeResult<Vec<Map<String, Json>>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` AS `id`, `full_name` AS `value`, `email` FROM `tabUser` \
         WHERE `name` NOT IN ('Administrator', 'Guest') AND `allowed_in_mentions` = 1 \
         AND `user_type` = 'System User' AND `enabled` = 1 ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| r.into_iter().map(|(k, v)| (k, v.to_json())).collect())
        .collect())
}

/// `get_user_groups()`: `frappe.get_all("User Group", fields=["name as id", "name as value"], update={"is_group":
/// True})`.
async fn user_groups(ctx: &mut Ctx) -> FrappeResult<Vec<Map<String, Json>>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` AS `id`, `name` AS `value` FROM `tabUser Group` ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let mut m: Map<String, Json> = r.into_iter().map(|(k, v)| (k, v.to_json())).collect();
            m.insert("is_group".to_owned(), Json::Bool(true));
            m
        })
        .collect())
}

/// `min(max(cint(page_length), 1), MAX_MENTIONS_PAGE_LENGTH)`.
fn clamp_page_length(v: Option<&Json>) -> i64 {
    let n = v.map_or(10, karat_core::pystr::cint);
    n.clamp(1, MAX_MENTIONS_PAGE_LENGTH)
}

/// `mention_data.value.lower()`: `value` None -> `AttributeError` (500).
fn value_lower(m: &Map<String, Json>) -> FrappeResult<String> {
    match m.get("value") {
        Some(Json::String(s)) => Ok(s.to_lowercase()),
        _ => Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'lower'",
        )),
    }
}

/// `sorted(filtered, key=lambda d: d["value"])[:page_length]` (stabil, urut code point).
fn sort_and_cut(mut v: Vec<Map<String, Json>>, page_length: i64) -> Vec<Json> {
    v.sort_by(|a, b| {
        let ka = a.get("value").and_then(Json::as_str).unwrap_or_default();
        let kb = b.get("value").and_then(Json::as_str).unwrap_or_default();
        ka.cmp(kb)
    });
    v.into_iter()
        .take(usize::try_from(page_length).unwrap_or(0))
        .map(Json::Object)
        .collect()
}

/// `get_names_for_mentions(search_term: str, page_length: int = 10)`.
fn get_names_for_mentions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let search_term = args.str("search_term").unwrap_or_default().to_owned();
        if karat_core::pystr::py_strip(&search_term).is_empty() {
            return Ok(Some(Json::Array(Vec::new())));
        }
        let page_length = clamp_page_length(args.get("page_length"));
        let mut all = users_for_mentions(ctx).await?;
        all.extend(user_groups(ctx).await?);
        let needle = search_term.to_lowercase();
        let mut filtered = Vec::new();
        for mut m in all {
            if !value_lower(&m)?.contains(&needle) {
                continue;
            }
            let is_group = m
                .get("is_group")
                .is_some_and(|v| matches!(v, Json::Bool(true)));
            let id = match m.get("id") {
                Some(Json::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            let doctype = if is_group { "User Group" } else { "User" };
            let link = karat_core::urls::get_url_to_form(ctx, doctype, Some(&id));
            m.insert("link".to_owned(), Json::String(link));
            filtered.push(m);
        }
        Ok(Some(Json::Array(sort_and_cut(filtered, page_length))))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(GET_NAMES_FOR_MENTIONS, get_names_for_mentions).params(&[
            Param::required("search_term", ParamType::Str),
            Param::with_default("page_length", ParamType::Int),
        ]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn m(v: &str) -> Map<String, Json> {
        let mut x = Map::new();
        x.insert("id".to_owned(), json!(v));
        x.insert("value".to_owned(), json!(v));
        x
    }

    #[test]
    fn page_length_dibatasi() {
        assert_eq!(clamp_page_length(None), 10);
        assert_eq!(clamp_page_length(Some(&json!(0))), 1);
        assert_eq!(clamp_page_length(Some(&json!(-5))), 1);
        assert_eq!(clamp_page_length(Some(&json!(100))), 20);
        assert_eq!(clamp_page_length(Some(&json!(3))), 3);
    }

    #[test]
    fn urut_stabil_lalu_potong() {
        let out = sort_and_cut(vec![m("b"), m("a"), m("B"), m("a")], 3);
        let vals: Vec<&str> = out
            .iter()
            .map(|x| x.get("value").and_then(Json::as_str).unwrap_or_default())
            .collect();
        assert_eq!(vals, vec!["B", "a", "a"]);
    }

    #[test]
    fn value_none_attribute_error() {
        let mut x = Map::new();
        x.insert("value".to_owned(), Json::Null);
        assert_eq!(value_lower(&x).unwrap_err().exc, ExcType::AttributeError);
    }
}
