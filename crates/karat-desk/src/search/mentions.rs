//! `frappe/desk/search.py:get_names_for_mentions` (564-600, M5 S19, M5-D13): `@mention` suggestions of the comment
//! editor.
//!
//! Cache (G3C-3, K-M5-50): as upstream, `get_users_for_mentions` and `get_user_groups` are read through
//! `frappe.cache.get_value("users_for_mentions" | "user_groups", generator)`: Karat Redis keys in the site prefix
//! (`<db>|users_for_mentions`, `<db>|user_groups`), without a TTL. The keys are only dropped at the upstream
//! points: `User.after_insert` (`user.py` 230), `User.on_update` if `enabled`, `allowed_in_mentions`, or
//! `user_type` changed (374-377), `User.on_trash` (674, D-4 S-DOC-21 in Karat), `UserGroup.after_insert`/`on_trash`
//! (`user_group.py` 24/27, `karat_doc::user_group`), and a full `frappe.clear_cache()` (`clear_site`). A change of
//! `full_name` (`first_name`/`last_name`) or `email` is therefore NOT visible until one of those points, the same
//! as on an oracle with a warm cache (review G3 item C15).
//!
//! Filling (the generator on a miss): read through a detached autocommit connection (`karat_db::detached`), stored
//! without a TTL, then read once more; if the two differ (a commit of another process fell between the read and the
//! SET, after its drop), the key is dropped and the second read is used (the pattern of
//! `karat_perm::cache::refill_checked`, G3-fix-a). A request whose transaction has already written reads through
//! its own transaction and does not fill Redis (rule A9, K-M5-9). The drop in the controllers is repeated after
//! commit and after rollback (M5-D11 a). Both only make the value fresher in a race window, and are not visible
//! outside it (not a DEV).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
// `frappe.cache` keys (`search.py:570-571`), dropped by the User and User Group controllers.
use karat_doc::user::update::USERS_FOR_MENTIONS_KEY;
use karat_doc::user_group::USER_GROUPS_KEY;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

const GET_NAMES_FOR_MENTIONS: &str = "frappe.desk.search.get_names_for_mentions";

/// `MAX_MENTIONS_PAGE_LENGTH`.
const MAX_MENTIONS_PAGE_LENGTH: i64 = 20;

/// Generator result rows (a `frappe._dict` per row of `frappe.get_all`).
type Rows = Vec<Map<String, Json>>;

/// Generator cache mention.
#[derive(Debug, Clone, Copy)]
enum Source {
    /// `get_users_for_mentions()`: `frappe.get_all("User", fields=["name as id", "full_name as value", "email"],
    /// filters={name not in (Administrator, Guest), allowed_in_mentions, System User, enabled})`, default order
    /// `creation desc`.
    Users,
    /// `get_user_groups()`: `frappe.get_all("User Group", fields=["name as id", "name as value"],
    /// update={"is_group": True})`.
    Groups,
}

impl Source {
    fn key(self) -> &'static str {
        match self {
            Source::Users => USERS_FOR_MENTIONS_KEY,
            Source::Groups => USER_GROUPS_KEY,
        }
    }

    fn query(self) -> &'static str {
        match self {
            Source::Users => {
                "SELECT `name` AS `id`, `full_name` AS `value`, `email` FROM `tabUser` \
                 WHERE `name` NOT IN ('Administrator', 'Guest') AND `allowed_in_mentions` = 1 \
                 AND `user_type` = 'System User' AND `enabled` = 1 ORDER BY `creation` DESC"
            }
            Source::Groups => {
                "SELECT `name` AS `id`, `name` AS `value` FROM `tabUser Group` ORDER BY `creation` DESC"
            }
        }
    }

    /// Runs the generator: through a detached connection if `detached`, otherwise in the request transaction.
    async fn load(self, ctx: &mut Ctx, detached: bool) -> FrappeResult<Rows> {
        let rows = if detached {
            karat_db::detached::sql(&ctx.site, &mut ctx.db, self.query(), &[]).await?
        } else {
            karat_db::sql(&mut ctx.db, self.query(), &[]).await?
        };
        Ok(rows
            .into_iter()
            .map(|r| {
                let mut m: Map<String, Json> =
                    r.into_iter().map(|(k, v)| (k, v.to_json())).collect();
                if matches!(self, Source::Groups) {
                    m.insert("is_group".to_owned(), Json::Bool(true));
                }
                m
            })
            .collect())
    }
}

/// `frappe.cache.get_value(key, generator)` (`utils/redis_wrapper.py:_get_value_with_size` 109-142): Redis, then
/// the generator + `set_value` without expiry (see the module docs for the second read and rule A9). Broken Redis
/// content or an unreachable Redis counts as a miss.
async fn cached(ctx: &mut Ctx, source: Source) -> FrappeResult<Rows> {
    let key = source.key();
    if let Ok(Some(rows)) = ctx.site.cache.get::<Rows>(key).await {
        return Ok(rows);
    }
    if ctx.db.has_writes() {
        return source.load(ctx, false).await;
    }
    let first = source.load(ctx, true).await?;
    if ctx.site.cache.set(key, &first, None).await.is_err() {
        return Ok(first);
    }
    let again = source.load(ctx, true).await?;
    if again == first {
        Ok(first)
    } else {
        let _ = ctx.site.cache.delete(&[key]).await;
        Ok(again)
    }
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

/// `sorted(filtered, key=lambda d: d["value"])[:page_length]` (stable, code point order).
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
        let mut all = cached(ctx, Source::Users).await?;
        all.extend(cached(ctx, Source::Groups).await?);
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
    fn page_length_is_limited() {
        assert_eq!(clamp_page_length(None), 10);
        assert_eq!(clamp_page_length(Some(&json!(0))), 1);
        assert_eq!(clamp_page_length(Some(&json!(-5))), 1);
        assert_eq!(clamp_page_length(Some(&json!(100))), 20);
        assert_eq!(clamp_page_length(Some(&json!(3))), 3);
    }

    #[test]
    fn stable_sort_then_cut() {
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
