//! `frappe/defaults.py`: `get_defaults_for`, `get_defaults`, and `frappe.db.get_default` (boot.md §2.7).
//!
//! Upstream caches the result of `get_defaults_for` in `client_cache` (`defaults::<parent>`); Karat M1 reads the DB
//! on every request (boot.md §7 item 4), so the result always equals the content of `tabDefaultValue`.

use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// One `tabDefaultValue` row (`defkey`, `defvalue`).
pub type DefaultRow = (String, Option<String>);

/// The listify rule of `defaults.py:get_defaults_for` on rows ordered by `creation`.
///
/// - A new key with a NULL value is skipped.
/// - A key that appears again: a different scalar value becomes a list, then the new value is added if it is not there
///   yet (`d.defvalue not in defaults[key]`; for a string scalar this is Python's substring check).
pub fn listify(rows: &[DefaultRow]) -> Map<String, Json> {
    let mut defaults = Map::new();
    for (key, value) in rows {
        let new = value.clone().map_or(Json::Null, Json::String);
        match defaults.get_mut(key) {
            Some(existing) => {
                if !existing.is_array() && *existing != new {
                    *existing = Json::Array(vec![existing.clone()]);
                }
                let contained = match &*existing {
                    Json::Array(items) => items.contains(&new),
                    // `"b" in "abc"`: substring; a None value never gets here (scalar == None is handled above).
                    Json::String(s) => match &new {
                        Json::String(n) => s.contains(n.as_str()),
                        _ => false,
                    },
                    _ => false,
                };
                if !contained && let Json::Array(items) = existing {
                    items.push(new);
                }
            }
            None => {
                if value.is_some() {
                    defaults.insert(key.clone(), new);
                }
            }
        }
    }
    defaults
}

/// `get_defaults_for(parent)`: `SELECT defkey, defvalue FROM tabDefaultValue WHERE parent = %s ORDER BY creation`.
pub async fn get_defaults_for(ctx: &mut Ctx, parent: &str) -> FrappeResult<Map<String, Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `defkey`, `defvalue` FROM `tabDefaultValue` WHERE `parent` = ? ORDER BY `creation`",
        &[Value::from(parent)],
    )
    .await?;
    let rows: Vec<DefaultRow> = rows
        .into_iter()
        .map(|r| {
            let key = match r.get("defkey") {
                Some(Value::Str(s)) => s.clone(),
                Some(other) => super::query::json_text(&other.to_json()),
                None => String::new(),
            };
            let value = match r.get("defvalue") {
                Some(Value::Str(s)) => Some(s.clone()),
                Some(Value::Null) | None => None,
                Some(other) => Some(super::query::json_text(&other.to_json())),
            };
            (key, value)
        })
        .collect();
    Ok(listify(&rows))
}

/// `frappe.defaults.get_defaults(user)`: the global defaults, overridden by the user's defaults, then `user` and
/// `owner`.
pub async fn get_defaults(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let mut defaults = get_defaults_for(ctx, "__default").await?;
    for (k, v) in get_defaults_for(ctx, user).await? {
        defaults.insert(k, v);
    }
    defaults.insert("user".into(), Json::String(user.to_owned()));
    defaults.insert("owner".into(), Json::String(user.to_owned()));
    Ok(defaults)
}

/// `frappe.db.get_default(key)` (`parent='__default'`): the first element if it is a list.
pub async fn get_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<Json>> {
    let defaults = get_defaults_for(ctx, "__default").await?;
    Ok(first_of(defaults.get(key)))
}

/// `(isinstance(d, list) and d[0]) or d`.
pub fn first_of(v: Option<&Json>) -> Option<Json> {
    match v {
        None => None,
        Some(Json::Array(items)) => match items.first() {
            Some(first) if karat_core::pystr::truthy(first) => Some(first.clone()),
            _ => Some(Json::Array(items.clone())),
        },
        Some(other) => Some(other.clone()),
    }
}

/// Default value as text (`None` if missing or empty).
pub fn as_text(v: Option<&Json>) -> Option<String> {
    match v {
        Some(Json::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(k: &str, v: Option<&str>) -> DefaultRow {
        (k.into(), v.map(str::to_owned))
    }

    #[test]
    fn listify_like_get_defaults_for() {
        let d = listify(&[
            row("a", Some("1")),
            row("b", None),
            row("c", Some("")),
            row("a", Some("2")),
            row("a", Some("2")),
            row("d", Some("x")),
            row("d", Some("x")),
        ]);
        assert_eq!(Json::Object(d), json!({"a": ["1", "2"], "c": "", "d": "x"}));
    }

    #[test]
    fn listify_substring_and_null() {
        // Scalar "abc", then "b": different -> list ["abc"], then "b" is not there yet -> added.
        let d = listify(&[row("k", Some("abc")), row("k", Some("b"))]);
        assert_eq!(d["k"], json!(["abc", "b"]));
        // An existing value, then NULL: a list that contains None.
        let d = listify(&[row("k", Some("v")), row("k", None)]);
        assert_eq!(d["k"], json!(["v", null]));
    }

    #[test]
    fn first_of_list() {
        assert_eq!(first_of(Some(&json!(["a", "b"]))), Some(json!("a")));
        assert_eq!(first_of(Some(&json!("x"))), Some(json!("x")));
        assert_eq!(first_of(None), None);
    }
}
