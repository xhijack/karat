//! `frappe/desk/form/load.py:get_user_info_for_viewers(users: str | list[str])` (544-550, R8, M4-D11): Desk
//! calls it through `QUERY` after the realtime event `doc_viewers` (`public/js/frappe/form/form_viewers.js` 46-80)
//! for users that are not in `frappe.boot.user_info` yet.
//!
//! ```python
//! user_info = {}
//! for user in frappe.parse_json(users):
//!     frappe.utils.add_user_info(user, user_info)
//! return user_info
//! ```
//!
//! `frappe/utils/__init__.py:add_user_info(user, user_info)` (1170-1194): a falsy value is skipped, a `str` becomes
//! `[user]`, anything else is iterated as it is (`missing_users = [u for u in user if u not in user_info]`), then one
//! `frappe.get_all("User", {"name": ("in", missing_users)}, [...])`. `str` elements use
//! [`crate::reportview::add_user_info`] (S8 W4); other elements (list/dict from a JSON string, never from Desk)
//! use the same query for all `missing_users` at once ([`add_user_info_many`]).

use crate::reportview::add_user_info;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, py};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json};

/// `frappe.desk.form.load.get_user_info_for_viewers`.
const METHOD: &str = "frappe.desk.form.load.get_user_info_for_viewers";

/// `users: str | list[str]` (pydantic `transform_parameter_types`, otherwise 417 `FrappeTypeError`).
const USERS: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]);

/// `TypeError: '<type>' object is not iterable` (`for x in v` on a value that is not iterable).
fn not_iterable(v: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("'{}' object is not iterable", py::type_name(v)),
    )
}

/// Python's `for x in v` on a value from `orjson.loads`: a list per element, a dict per key, a str per character; other
/// values `TypeError` ([`not_iterable`]).
fn py_iter(v: &Json) -> FrappeResult<Vec<Json>> {
    match v {
        Json::Array(items) => Ok(items.clone()),
        Json::Object(m) => Ok(m.keys().map(|k| Json::String(k.clone())).collect()),
        Json::String(s) => Ok(s.chars().map(|c| Json::String(c.to_string())).collect()),
        other => Err(not_iterable(other)),
    }
}

/// `u not in user_info` for the elements of `missing_users`: dict keys are only str, so an element that is not a str is
/// never in it; list/dict are not hashable (`TypeError` with the Python 3.14 message).
fn is_missing(u: &Json, user_info: &Map<String, Json>) -> FrappeResult<bool> {
    match u {
        Json::String(s) => Ok(!user_info.contains_key(s)),
        Json::Array(_) | Json::Object(_) => {
            let t = py::type_name(u);
            Err(FrappeError::new(
                ExcType::TypeError,
                format!("cannot use '{t}' as a dict key (unhashable type: '{t}')"),
            ))
        }
        _ => Ok(true),
    }
}

/// Content of one `user_info` entry from a User row (`user_info.setdefault(info.name, frappe._dict()).update(...)`).
fn update_entry(user_info: &mut Map<String, Json>, info: &karat_db::Row) {
    let name = info.get("name").cloned().unwrap_or(Value::Null);
    let key = match &name {
        Value::Str(s) => s.clone(),
        other => match other.to_json() {
            Json::String(s) => s,
            j => j.to_string(),
        },
    };
    let fullname = match info.get("full_name") {
        Some(v) if karat_core::meta::value_truthy(Some(v)) => v.to_json(),
        _ => name.to_json(),
    };
    let get = |k: &str| info.get(k).map_or(Json::Null, Value::to_json);
    let entry = user_info
        .entry(key)
        .or_insert_with(|| Json::Object(Map::new()));
    if let Json::Object(m) = entry {
        m.insert("fullname".into(), fullname);
        m.insert("image".into(), get("user_image"));
        m.insert("name".into(), name.to_json());
        m.insert("email".into(), get("email"));
        m.insert("time_zone".into(), get("time_zone"));
    }
}

/// `add_user_info(user, user_info)` for a `user` that is not a str (a list, or a dict that is iterated per key): one
/// `get_all("User", {"name": ("in", missing_users)}, ...)` through the query engine (default order of User
/// `creation desc`, non-str values are compared by MariaDB as they are, like the oracle).
async fn add_user_info_many(
    ctx: &mut Ctx,
    users: &[Json],
    user_info: &mut Map<String, Json>,
) -> FrappeResult<()> {
    let mut missing = Vec::new();
    for u in users {
        if is_missing(u, user_info)? {
            missing.push(u.clone());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let args = ExecuteArgs::new()
        .set("filters", serde_json::json!({"name": ["in", missing]}))
        .set(
            "fields",
            serde_json::json!(["full_name", "user_image", "name", "email", "time_zone"]),
        );
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "User", args).await?;
    for info in &rows {
        update_entry(user_info, info);
    }
    Ok(())
}

/// One round of `frappe.utils.add_user_info(user, user_info)`.
async fn add_one(
    ctx: &mut Ctx,
    user: &Json,
    user_info: &mut Map<String, Json>,
) -> FrappeResult<()> {
    if !py::truthy(user) {
        return Ok(());
    }
    match user {
        Json::String(s) => add_user_info(ctx, s, user_info).await,
        Json::Array(items) => add_user_info_many(ctx, items, user_info).await,
        Json::Object(m) => {
            let keys: Vec<Json> = m.keys().map(|k| Json::String(k.clone())).collect();
            add_user_info_many(ctx, &keys, user_info).await
        }
        other => Err(not_iterable(other)),
    }
}

/// `get_user_info_for_viewers(users)`: `{user: {fullname, image, name, email, time_zone}}`.
pub async fn get_user_info_for_viewers(
    ctx: &mut Ctx,
    users: &Json,
) -> FrappeResult<Map<String, Json>> {
    let parsed = karat_core::json::parse_json(users)?;
    let mut user_info = Map::new();
    for user in py_iter(&parsed)? {
        add_one(ctx, &user, &mut user_info).await?;
    }
    Ok(user_info)
}

fn method<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let users = args.get("users").cloned().unwrap_or(Json::Null);
        let info = get_user_info_for_viewers(ctx, &users).await?;
        Ok(Some(Json::Object(info)))
    })
}

/// Register `frappe.desk.form.load.get_user_info_for_viewers` (`@frappe.whitelist()`: all HTTP methods, not
/// Guest).
pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(METHOD, method).params(&[Param::required("users", USERS)]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn python_iteration() {
        assert_eq!(
            py_iter(&json!(["a", 1])).unwrap(),
            vec![json!("a"), json!(1)]
        );
        assert_eq!(
            py_iter(&json!({"x": 1, "y": 2})).unwrap(),
            vec![json!("x"), json!("y")]
        );
        assert_eq!(py_iter(&json!("ab")).unwrap(), vec![json!("a"), json!("b")]);
        for (v, t) in [
            (json!(5), "int"),
            (json!(1.5), "float"),
            (json!(true), "bool"),
            (json!(null), "NoneType"),
        ] {
            let e = py_iter(&v).unwrap_err();
            assert_eq!(e.exc, ExcType::TypeError);
            assert_eq!(e.message, format!("'{t}' object is not iterable"));
        }
    }

    #[test]
    fn user_info_membership() {
        let mut info = Map::new();
        info.insert("Administrator".into(), json!({}));
        assert!(!is_missing(&json!("Administrator"), &info).unwrap());
        assert!(is_missing(&json!("Guest"), &info).unwrap());
        assert!(is_missing(&json!(0), &info).unwrap());
        assert!(is_missing(&json!(null), &info).unwrap());
        let e = is_missing(&json!(["x"]), &info).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "cannot use 'list' as a dict key (unhashable type: 'list')"
        );
        let e = is_missing(&json!({"a": 1}), &info).unwrap_err();
        assert_eq!(
            e.message,
            "cannot use 'dict' as a dict key (unhashable type: 'dict')"
        );
    }

    /// `users: str | list[str]`: pydantic message with the full method name.
    #[test]
    fn users_type_validation() {
        let spec = MethodSpec::new(METHOD, method).params(&[Param::required("users", USERS)]);
        let bind = |v: Json| {
            let Json::Object(m) = v else { unreachable!() };
            spec.call_bind(Vec::new(), &m)
        };
        assert!(bind(json!({"users": "[\"a\"]"})).is_ok());
        assert!(bind(json!({"users": ["a", "b"]})).is_ok());
        for (v, t) in [(json!(5), "int"), (json!([1]), "list")] {
            let e = bind(json!({ "users": v })).unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError, "{t}");
        }
    }
}
