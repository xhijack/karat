//! `frappe/model/utils/user_settings.py`: view settings per user per DocType (`get_user_settings`,
//! `update_user_settings`, the endpoints `get`/`save`).
//!
//! Karat's own Redis hash `_user_settings` (prefix `<db_name>|`, M2-D1), field `<doctype>::<user>`, value a string
//! `json.dumps(...)` (stored as a JSON string, not pickle; SPEC "no shared state"). A miss is read from
//! `__UserSettings`. The hash is synced to `__UserSettings` by the `hourly_maintenance` job
//! `frappe.model.utils.user_settings.sync_user_settings` ([`sync_user_settings`], M5 S20); settings that are not
//! synced yet are lost when the key `<db_name>|_user_settings` is cleared before the job runs, as upstream.

use crate::error::MetaError;
use karat_core::cache::CacheError;
use karat_core::json::py_json_dumps;
use karat_core::limits::USER_SETTINGS_BYTES;
use karat_core::{Ctx, ExcType, FrappeError, Site, Value};
use serde_json::{Map, Value as Json};

/// Name of the Redis hash (`frappe.cache.hget("_user_settings", ...)`).
pub const HASH: &str = "_user_settings";

fn key(ctx: &Ctx, doctype: &str) -> String {
    format!("{doctype}::{}", ctx.user)
}

fn cache_err(e: CacheError) -> MetaError {
    MetaError::Frappe(FrappeError::from(e))
}

/// `frappe.cache.hget("_user_settings", f"{doctype}::{user}")`: None when absent, when the value is `None`
/// (`hset(..., None)` from `update_user_settings_data`), or when Redis is unreachable.
async fn hget(ctx: &Ctx, doctype: &str) -> Result<Option<String>, MetaError> {
    let found: Option<Option<String>> = ctx
        .site
        .cache
        .hget(HASH, &key(ctx, doctype))
        .await
        .map_err(cache_err)?;
    Ok(found.flatten())
}

/// `frappe.cache.hset("_user_settings", f"{doctype}::{user}", value)`.
async fn hset(ctx: &Ctx, doctype: &str, value: String) -> Result<(), MetaError> {
    // Synced to `__UserSettings` by the `sync_user_settings` job.
    ctx.site
        .cache
        .hset(HASH, &key(ctx, doctype), &Some(value))
        .await
        .map_err(cache_err)
}

/// All entries of the hash per site (`hgetall`, sorted by field), for the M5 sync job and tests. As upstream, an
/// unreachable Redis is not swallowed.
pub async fn entries(site: &Site) -> Result<Vec<(String, String)>, CacheError> {
    let mut out: Vec<(String, String)> = site
        .cache
        .hgetall::<Option<String>>(HASH)
        .await?
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k, v)))
        .collect();
    out.sort();
    Ok(out)
}

/// `clear_user_settings_cache(doctype)`: drop the cached settings of all users for one DocType (`hkeys` then `hdel` of
/// the fields that start with `<doctype>::`). Settings of that DocType not yet synced to `__UserSettings` are lost too,
/// the same as upstream.
///
/// Once, without a repeat after commit, and not through `karat_doc::cache_keys::hdel`: the repeat of that function
/// drops the whole hash, while this hash is the only place for user settings until the [`SYNC_USER_SETTINGS`] job runs.
/// Its contents are also not read from the document being saved, so a reader in the middle of the transaction cannot
/// fill it with old state.
pub async fn clear_user_settings_cache(ctx: &Ctx, doctype: &str) -> Result<(), MetaError> {
    let prefix = format!("{doctype}::");
    let fields = ctx.site.cache.hkeys(HASH).await.map_err(cache_err)?;
    let hit: Vec<&str> = fields
        .iter()
        .map(String::as_str)
        .filter(|f| f.starts_with(&prefix))
        .collect();
    if hit.is_empty() {
        return Ok(());
    }
    ctx.site.cache.hdel(HASH, &hit).await.map_err(cache_err)
}

/// Dotted path of the `sync_user_settings` job (`hooks.py:scheduler_events` `hourly_maintenance`).
pub const SYNC_USER_SETTINGS: &str = "frappe.model.utils.user_settings.sync_user_settings";

/// `sync_user_settings()`: every field of the hash `_user_settings` (`hgetall`, Redis errors are passed on) is split
/// with `key.split("::")` (must give exactly two parts, otherwise `ValueError` like Python unpacking), then
/// `INSERT INTO __UserSettings(user, doctype, data) VALUES (...) ON DUPLICATE KEY UPDATE data=...`. The value `None`
/// (`hset(..., None)`) is written as NULL. The job runner commits.
pub async fn sync_user_settings(ctx: &mut Ctx) -> Result<(), FrappeError> {
    let entries = ctx
        .site
        .cache
        .hgetall::<Option<String>>(HASH)
        .await
        .map_err(FrappeError::from)?;
    for (key, data) in entries {
        let parts: Vec<&str> = key.split("::").collect();
        let (doctype, user) = match parts.as_slice() {
            [d, u] => (*d, *u),
            [_] => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    "not enough values to unpack (expected 2, got 1)",
                ));
            }
            _ => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    "too many values to unpack (expected 2)",
                ));
            }
        };
        let data = data.map_or(Value::Null, Value::Str);
        karat_db::sql(
            &mut ctx.db,
            "INSERT INTO `__UserSettings`(`user`, `doctype`, `data`) VALUES (?, ?, ?) \
             ON DUPLICATE key UPDATE `data`=?",
            &[Value::from(user), Value::from(doctype), data.clone(), data],
        )
        .await?;
    }
    Ok(())
}

fn sync_user_settings_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> karat_core::BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        sync_user_settings(ctx).await?;
        Ok(None)
    })
}

/// Register the `sync_user_settings` job.
pub fn register(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        SYNC_USER_SETTINGS,
        sync_user_settings_job,
    ));
}

/// `json.loads(s)` with the error `JSONDecodeError`.
pub fn json_loads(s: &str) -> Result<Json, MetaError> {
    if !karat_core::json::within_limits(s) {
        return Err(too_large());
    }
    // The literal `-0` = int 0 as in `json.loads` (review finding L1d-23); the text length does not change.
    let s = karat_core::json::normalize_neg_zero(s);
    serde_json::from_str(&s).map_err(|e| MetaError::Json(py_json_error(&e)))
}

/// Text above the size limit for client JSON (`karat_core::limits`, DEV-82).
fn too_large() -> MetaError {
    MetaError::Json(karat_core::json::TOO_LARGE.to_owned())
}

/// `json.loads(s)` of the stdlib `json` module on the M3 write paths: `frappe/desk/form/save.py:savedocs`,
/// `frappe/client.py:insert/insert_many/save/submit/bulk_update/set_value`, `frappe/desk/reportview.py:delete_items`.
///
/// The accept/reject decision follows `json/decoder.py` + `Modules/_json.c:scan_once_unicode` through
/// [`karat_core::html::check_json_py`] (review findings L1a-33, L1d-31, L1d-41), not serde_json:
///
/// - rejected by Python: `JSONDecodeError` with the message from serde_json (DEV-11/DEV-23; a Python `ValueError` that
///   serde_json does not reject, namely an `int` of more than 4,300 digits, is answered with D-4);
/// - nesting deeper than [`karat_core::html::PY_JSON_MAX_DEPTH`]: `RecursionError` (DEV-28);
/// - accepted by Python: parsed without serde_json's recursion limit of 128 up to orjson's depth of 1024
///   ([`karat_core::json::loads_depth_limited`]; values that deep are safe in the pipeline since RF2-6). Values that
///   `serde_json::Value` cannot represent (`NaN`, `Infinity`, `-Infinity`, floats out of range such as `1e400`,
///   lone surrogates), integers outside i64..u64, and nesting 1025..52145 are answered with D-4 (S-DOC-20).
pub fn json_loads_stdlib(s: &str) -> Result<Json, FrappeError> {
    use karat_core::html::{JsonCheck, check_json_py};
    use karat_core::json::DeepError;
    match check_json_py(s) {
        JsonCheck::TooDeep(e) => return Err(e.into()),
        JsonCheck::Invalid => {
            return match json_loads(s) {
                Err(e) => Err(e.into()),
                // STUB S-DOC-20: a Python `ValueError` (`int()` > 4,300 digits) that serde_json accepts.
                Ok(_) => Err(FrappeError::not_implemented(
                    "json.loads with an integer longer than 4300 digits",
                )),
            };
        }
        JsonCheck::Valid => {}
    }
    let v = match karat_core::json::loads_depth_limited(s) {
        Ok(v) => v,
        // STUB S-DOC-20: nesting that `json.loads` accepts but that is deeper than Karat's safe limit.
        Err(DeepError::TooDeep { .. }) => {
            return Err(FrappeError::not_implemented(format!(
                "json.loads with nesting deeper than {} levels",
                karat_core::json::ORJSON_MAX_DEPTH
            )));
        }
        // STUB S-DOC-20: text that `json.loads` accepts (NaN/Infinity/-Infinity, infinite float, lone
        // surrogate) but that serde_json cannot represent.
        Err(DeepError::Syntax(e)) => {
            return Err(FrappeError::not_implemented(format!(
                "json.loads with a value that cannot be represented ({})",
                py_json_error(&e)
            )));
        }
        Err(DeepError::TooLarge { .. }) => return Err(too_large().into()),
        Err(DeepError::Thread(e)) => return Err(FrappeError::internal(e)),
    };
    if let Some(lit) = karat_core::json::big_int_literal(s) {
        // STUB S-DOC-20: integer literal outside i64..u64 in stdlib `json.loads` text (Python int is unbounded).
        return Err(FrappeError::not_implemented(format!(
            "json.loads with an integer outside 64 bits ({lit})"
        )));
    }
    Ok(v)
}

/// `json.loads(s)` in a `try` block that swallows `ValueError`: `None` = `s` is not JSON. JSON above the limit (DEV-82)
/// is still an error, like [`karat_core::json::loads_if_json`].
pub fn json_loads_if_json(s: &str) -> Result<Option<Json>, FrappeError> {
    match json_loads_stdlib(s) {
        Ok(v) => Ok(Some(v)),
        Err(e)
            if matches!(e.exc, ExcType::JSONDecodeError | ExcType::ValueError)
                && !karat_core::json::is_json_too_large(s) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// `JSONDecodeError` message in Python form (`<message>: line L column C (char P)`). Common serde_json messages are
/// mapped to the text of Python's `json` module; the position comes from serde_json, so it is not guaranteed to be
/// equal for multi-line input or an unclosed string (DEV-11).
fn py_json_error(e: &serde_json::Error) -> String {
    let full = e.to_string();
    let msg = full.split(" at line ").next().unwrap_or(&full);
    let py = match msg {
        "expected value" | "EOF while parsing a value" | "expected ident" => "Expecting value",
        "key must be a string" | "EOF while parsing an object" => {
            "Expecting property name enclosed in double quotes"
        }
        "expected `:`" => "Expecting ':' delimiter",
        "expected `,` or `}`" | "expected `,` or `]`" | "EOF while parsing a list" => {
            "Expecting ',' delimiter"
        }
        "trailing characters" | "trailing comma" => "Extra data",
        "EOF while parsing a string" => "Unterminated string starting at",
        "invalid escape" => "Invalid \\escape",
        m if m.starts_with("control character") => "Invalid control character at",
        m => m,
    };
    format!(
        "{py}: line {} column {} (char {})",
        e.line(),
        e.column(),
        e.column().saturating_sub(1)
    )
}

/// `get_user_settings(doctype, for_update)`: a JSON string (always a string, `"{}"` when empty).
pub async fn get_user_settings(
    ctx: &mut Ctx,
    doctype: &str,
    for_update: bool,
) -> Result<String, MetaError> {
    if let Some(v) = hget(ctx, doctype).await? {
        return Ok(if v.is_empty() { "{}".into() } else { v });
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select data from `__UserSettings` where `user`=? and `doctype`=?",
        &[Value::from(ctx.user.as_str()), Value::from(doctype)],
    )
    .await?;
    // `(user_settings and user_settings[0][0]) or "{}"`
    let raw = rows
        .first()
        .and_then(|r| r.values().next())
        .and_then(|v| match v {
            Value::Str(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "{}".to_owned());
    if !for_update {
        // `update_user_settings(doctype, user_settings, True)`: the cache is filled with `json.dumps(json.loads(raw))`,
        // but this call returns the raw string from the DB.
        let parsed = json_loads(&raw)?;
        hset(ctx, doctype, py_json_dumps(&parsed)).await?;
    }
    Ok(raw)
}

/// `update_user_settings(doctype, user_settings)`: a shallow merge into the stored settings (`dict.update`), then
/// store `json.dumps(current)`.
pub async fn update_user_settings(
    ctx: &mut Ctx,
    doctype: &str,
    user_settings: &Json,
) -> Result<(), MetaError> {
    let current_raw = get_user_settings(ctx, doctype, true).await?;
    let mut current = match json_loads(&current_raw)? {
        Json::Object(m) => m,
        // "corrupt due to old code"
        Json::String(_) => Map::new(),
        other => {
            return Err(MetaError::Py {
                exc: ExcType::AttributeError,
                message: format!("'{}' object has no attribute 'update'", py_type(&other)),
            });
        }
    };
    dict_update(&mut current, user_settings)?;
    hset(ctx, doctype, settings_text(doctype, current)?).await?;
    Ok(())
}

/// `json.dumps(current)`; rejected above [`USER_SETTINGS_BYTES`].
fn settings_text(doctype: &str, settings: Map<String, Json>) -> Result<String, MetaError> {
    let text = py_json_dumps(&Json::Object(settings));
    if text.len() > USER_SETTINGS_BYTES {
        let message = format!("User settings for {doctype} are too large");
        return Err(FrappeError::throw(ExcType::ValidationError, message).into());
    }
    Ok(text)
}

/// Endpoint `save(doctype, user_settings)`: return the parsed input (not the merge result).
pub async fn save(ctx: &mut Ctx, doctype: &str, user_settings: &str) -> Result<Json, MetaError> {
    let raw = if user_settings.is_empty() {
        "{}"
    } else {
        user_settings
    };
    let parsed = json_loads(raw)?;
    update_user_settings(ctx, doctype, &parsed).await?;
    Ok(parsed)
}

/// Python type name for a value from `json.loads`.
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

/// Dict key produced by `json.dumps` for a non-string key (`1` -> `"1"`, `True` -> `"true"`, `None` -> `"null"`).
/// Note: a Python dict distinguishes `1` and `"1"` (both can appear as a duplicate key in `json.dumps`);
/// Karat's map merges them.
fn dict_key(v: &Json) -> Result<String, MetaError> {
    match v {
        Json::String(s) => Ok(s.clone()),
        Json::Null => Ok("null".into()),
        Json::Bool(b) => Ok(if *b { "true" } else { "false" }.into()),
        Json::Number(n) => Ok(match n.as_f64() {
            Some(f) if n.is_f64() => karat_core::json::py_float_repr(f),
            _ => n.to_string(),
        }),
        Json::Array(_) | Json::Object(_) => Err(MetaError::Py {
            exc: ExcType::TypeError,
            message: format!(
                "cannot use '{t}' as a dict key (unhashable type: '{t}')",
                t = py_type(v)
            ),
        }),
    }
}

/// `dict.update(other)` for `other` from `json.loads`.
fn dict_update(current: &mut Map<String, Json>, other: &Json) -> Result<(), MetaError> {
    match other {
        Json::Object(m) => {
            for (k, v) in m {
                current.insert(k.clone(), v.clone());
            }
            Ok(())
        }
        // Sequence of (key, value) pairs; a string = a sequence of characters.
        Json::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let seq: Vec<Json> = match item {
                    Json::Array(a) => a.clone(),
                    Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
                    Json::Object(o) => o.keys().map(|k| Json::String(k.clone())).collect(),
                    _ => {
                        // Python 3.14: `TypeError: object is not iterable` with a note (`add_note`); the last line of
                        // the traceback is that note [oracle].
                        return Err(MetaError::Py {
                            exc: ExcType::TypeError,
                            message: format!(
                                "object is not iterable\nCannot convert dictionary update sequence element #{i} to a sequence"
                            ),
                        });
                    }
                };
                let [k, v] = seq.as_slice() else {
                    return Err(MetaError::Py {
                        exc: ExcType::ValueError,
                        message: format!(
                            "dictionary update sequence element #{i} has length {}; 2 is required",
                            seq.len()
                        ),
                    });
                };
                current.insert(dict_key(k)?, v.clone());
            }
            Ok(())
        }
        // Every character is an element of length 1.
        Json::String(s) if s.is_empty() => Ok(()),
        Json::String(_) => Err(MetaError::Py {
            exc: ExcType::ValueError,
            message: "dictionary update sequence element #0 has length 1; 2 is required".into(),
        }),
        other => Err(MetaError::Py {
            exc: ExcType::TypeError,
            message: format!("'{}' object is not iterable", py_type(other)),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Only syntax errors become `None`; JSON above the limit, `RecursionError`, and D-4 are passed on.
    #[test]
    fn only_syntax_errors_are_swallowed() {
        assert_eq!(json_loads_if_json("[1]").unwrap(), Some(json!([1])));
        let commas = ",0".repeat(karat_core::limits::JSON_VALUES);
        for text in ["", "abc", "[1", &commas] {
            assert_eq!(json_loads_if_json(text).unwrap(), None, "{:.10}", text);
        }
        let deep = "[".repeat(karat_core::html::PY_JSON_MAX_DEPTH + 1);
        for (text, exc) in [
            (format!("[0{commas}]"), ExcType::JSONDecodeError),
            (deep, ExcType::RecursionError),
            ("NaN".to_owned(), ExcType::NotImplementedError),
        ] {
            assert_eq!(json_loads_if_json(&text).unwrap_err().exc, exc);
        }
    }

    /// Merged settings are limited to the size of the column `__UserSettings.data` (DEV-82).
    #[test]
    fn settings_size_is_limited() {
        let settings = |n: usize| Map::from_iter([("a".to_owned(), json!("x".repeat(n)))]);
        // `{"a": "..."}`: nine bytes besides the value.
        let fit = USER_SETTINGS_BYTES - 9;
        let text = settings_text("User", settings(fit)).map(|t| t.len());
        assert_eq!(text.ok(), Some(USER_SETTINGS_BYTES));
        let err = settings_text("User", settings(fit + 1)).map_err(FrappeError::from);
        assert_eq!(err.err().map(|e| e.exc), Some(ExcType::ValidationError));
    }

    /// Review finding L1a-33/L1d-31/L1d-41: the decision of stdlib `json.loads`, not serde_json.
    #[test]
    fn json_loads_stdlib_matches_python() {
        let exc = |s: &str| json_loads_stdlib(s).err().map(|e| e.exc);
        // Real nesting 128..1024 (default serde_json rejects from 128 on).
        let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(json_loads_stdlib(&deep(128)).is_ok());
        assert!(json_loads_stdlib(&format!("{{\"a\": {}}}", deep(1023))).is_ok());
        assert_eq!(exc(&deep(1025)), Some(ExcType::NotImplementedError));
        assert_eq!(
            exc(&"[".repeat(karat_core::html::PY_JSON_MAX_DEPTH + 1)),
            Some(ExcType::RecursionError)
        );
        // Accepted by Python, cannot be represented: D-4.
        for t in [
            r#"{"qty": NaN}"#,
            r#"{"qty": Infinity}"#,
            r#"[-Infinity]"#,
            r#"{"qty": 1e400}"#,
            r#"{"zz": "\ud800"}"#,
            r#"{"t": 99999999999999999999}"#,
        ] {
            assert_eq!(exc(t), Some(ExcType::NotImplementedError), "{t}");
        }
        // Rejected by Python: JSONDecodeError as before.
        assert_eq!(
            json_loads_stdlib("{").err().map(|e| e.exception_line()),
            json_loads("{")
                .err()
                .map(|e| FrappeError::from(e).exception_line())
        );
        assert_eq!(exc("nan"), Some(ExcType::JSONDecodeError));
        assert_eq!(
            json_loads_stdlib(r#"{"a": -0}"#).ok(),
            Some(json!({"a": 0}))
        );
    }

    #[test]
    fn shallow_merge_keeps_order() {
        // HAR #127, #128 (meta §3.4): result = the string in §3.3.
        let mut cur = Map::new();
        dict_update(
            &mut cur,
            &json!({"updated_on": "Mon Dec 07 2026 09:21:15 GMT+0700", "last_view": "List"}),
        )
        .unwrap();
        dict_update(
            &mut cur,
            &json!({"updated_on": "Mon Dec 07 2026 09:21:15 GMT+0700",
                    "List": {"filters": [], "sort_by": "creation", "sort_order": "desc"}}),
        )
        .unwrap();
        assert_eq!(
            py_json_dumps(&Json::Object(cur)),
            r#"{"updated_on": "Mon Dec 07 2026 09:21:15 GMT+0700", "last_view": "List", "List": {"filters": [], "sort_by": "creation", "sort_order": "desc"}}"#
        );
    }

    #[test]
    fn update_with_non_dict() {
        let mut cur = Map::new();
        dict_update(&mut cur, &json!([["a", 1], [2, true], "xy"])).unwrap();
        assert_eq!(
            Json::Object(cur.clone()),
            json!({"a": 1, "2": true, "x": "y"})
        );
        assert!(dict_update(&mut cur, &json!("")).is_ok());
        let err = |v: Json| {
            let mut c = Map::new();
            match dict_update(&mut c, &v) {
                Err(MetaError::Py { exc, message }) => format!("{exc}: {message}"),
                other => format!("{other:?}"),
            }
        };
        assert_eq!(err(json!(5)), "TypeError: 'int' object is not iterable");
        assert_eq!(
            err(json!(null)),
            "TypeError: 'NoneType' object is not iterable"
        );
        assert_eq!(
            err(json!("abc")),
            "ValueError: dictionary update sequence element #0 has length 1; 2 is required"
        );
        assert_eq!(
            err(json!([[1, 2, 3]])),
            "ValueError: dictionary update sequence element #0 has length 3; 2 is required"
        );
        assert_eq!(
            err(json!([1])),
            "TypeError: object is not iterable\nCannot convert dictionary update sequence element #0 to a sequence"
        );
        assert_eq!(
            err(json!([[[1], 2]])),
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')"
        );
        assert_eq!(
            err(json!([{"a": 1}])),
            "ValueError: dictionary update sequence element #0 has length 1; 2 is required"
        );
    }

    #[test]
    fn json_decode_error_message() {
        let msg = |s: &str| match json_loads(s) {
            Err(MetaError::Json(m)) => m,
            other => format!("{other:?}"),
        };
        // Oracle text: `Expecting value: line 1 column 1 (char 0)`.
        assert_eq!(msg("abc"), "Expecting value: line 1 column 1 (char 0)");
    }

    #[test]
    fn json_dumps_python_ensure_ascii() {
        assert_eq!(
            py_json_dumps(&json!({"a": "\u{e9}", "b": 1.0, "c": [1, 2]})),
            r#"{"a": "\u00e9", "b": 1.0, "c": [1, 2]}"#
        );
    }
}
