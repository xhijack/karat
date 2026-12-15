//! `frappe/model/utils/user_settings.py`: setelan view per user per DocType (`get_user_settings`,
//! `update_user_settings`, endpoint `get`/`save`).
//!
//! Hash Redis `_user_settings` milik Karat (prefix `<db_name>|`, M2-D1), field `<doctype>::<user>`, nilai string
//! `json.dumps(...)` (disimpan sebagai JSON string, bukan pickle; SPEC "Larangan berbagi state"). Miss dibaca dari
//! `__UserSettings`. Hash disinkronkan ke `__UserSettings` oleh job `hourly_maintenance`
//! `frappe.model.utils.user_settings.sync_user_settings` ([`sync_user_settings`], M5 S20); setelan yang belum
//! tersinkron hilang bila kunci `<db_name>|_user_settings` dikosongkan sebelum job berjalan, seperti upstream.

use crate::error::MetaError;
use karat_core::cache::CacheError;
use karat_core::json::py_json_dumps;
use karat_core::{Ctx, ExcType, FrappeError, Site, Value};
use serde_json::{Map, Value as Json};

/// Nama hash Redis (`frappe.cache.hget("_user_settings", ...)`).
pub const HASH: &str = "_user_settings";

fn key(ctx: &Ctx, doctype: &str) -> String {
    format!("{doctype}::{}", ctx.user)
}

fn cache_err(e: CacheError) -> MetaError {
    MetaError::Frappe(FrappeError::from(e))
}

/// `frappe.cache.hget("_user_settings", f"{doctype}::{user}")`: None bila tidak ada, bernilai `None`
/// (`hset(..., None)` dari `update_user_settings_data`), atau Redis tidak terjangkau.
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
    // Sinkron ke `__UserSettings` oleh job `sync_user_settings`.
    ctx.site
        .cache
        .hset(HASH, &key(ctx, doctype), &Some(value))
        .await
        .map_err(cache_err)
}

/// Semua entri hash per site (`hgetall`, terurut field), untuk job sinkron M5 dan uji. Seperti upstream, Redis
/// yang tidak terjangkau tidak ditelan.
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

/// Path bertitik job `sync_user_settings` (`hooks.py:scheduler_events` `hourly_maintenance`).
pub const SYNC_USER_SETTINGS: &str = "frappe.model.utils.user_settings.sync_user_settings";

/// `sync_user_settings()`: setiap field hash `_user_settings` (`hgetall`, galat Redis diteruskan) dipecah
/// `key.split("::")` (harus tepat dua bagian, selain itu `ValueError` seperti unpack Python), lalu `INSERT INTO
/// __UserSettings(user, doctype, data) VALUES (...) ON DUPLICATE KEY UPDATE data=...`. Nilai `None` (`hset(...,
/// None)`) ditulis NULL. Commit oleh pelaksana job.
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

/// Daftarkan job `sync_user_settings`.
pub fn register(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        SYNC_USER_SETTINGS,
        sync_user_settings_job,
    ));
}

/// `json.loads(s)` dengan error `JSONDecodeError`.
pub fn json_loads(s: &str) -> Result<Json, MetaError> {
    // Literal `-0` = int 0 seperti `json.loads` (temuan review L1d-23); panjang teks tidak berubah.
    let s = karat_core::json::normalize_neg_zero(s);
    serde_json::from_str(&s).map_err(|e| MetaError::Json(py_json_error(&e)))
}

/// `json.loads(s)` modul `json` stdlib di jalur tulis M3: `frappe/desk/form/save.py:savedocs`,
/// `frappe/client.py:insert/insert_many/save/submit/bulk_update/set_value`, `frappe/desk/reportview.py:delete_items`.
///
/// Keputusan terima/tolak mengikuti `json/decoder.py` + `Modules/_json.c:scan_once_unicode` lewat
/// [`karat_core::html::check_json_py`] (temuan review L1a-33, L1d-31, L1d-41), bukan serde_json:
///
/// - ditolak Python: `JSONDecodeError` dengan pesan dari serde_json (DEV-11/DEV-23; `ValueError` Python yang tidak
///   ditolak serde_json, yaitu `int` lebih dari 4.300 digit, dijawab D-4);
/// - nesting lebih dari [`karat_core::html::PY_JSON_MAX_DEPTH`]: `RecursionError` (DEV-28);
/// - diterima Python: di-parse tanpa batas rekursi 128 serde_json sampai kedalaman orjson 1024
///   ([`karat_core::json::loads_depth_limited`]; nilai sedalam itu sudah aman di pipeline sejak RF2-6). Nilai yang
///   tidak bisa diwakili `serde_json::Value` (`NaN`, `Infinity`, `-Infinity`, float di luar rentang seperti `1e400`,
///   surrogate tunggal), integer di luar i64..u64, dan nesting 1025..52145 dijawab D-4 (S-DOC-20).
pub fn json_loads_stdlib(s: &str) -> Result<Json, FrappeError> {
    use karat_core::html::{JsonCheck, check_json_py};
    use karat_core::json::DeepError;
    match check_json_py(s) {
        JsonCheck::TooDeep(e) => return Err(e.into()),
        JsonCheck::Invalid => {
            return match json_loads(s) {
                Err(e) => Err(e.into()),
                // STUB S-DOC-20: `ValueError` Python (`int()` > 4.300 digit) yang diterima serde_json.
                Ok(_) => Err(FrappeError::not_implemented(
                    "json.loads dengan integer lebih dari 4300 digit",
                )),
            };
        }
        JsonCheck::Valid => {}
    }
    let v = match karat_core::json::loads_depth_limited(s) {
        Ok(v) => v,
        // STUB S-DOC-20: nesting yang diterima `json.loads` tetapi lebih dalam dari batas aman Karat.
        Err(DeepError::TooDeep { .. }) => {
            return Err(FrappeError::not_implemented(format!(
                "json.loads dengan nesting lebih dari {} tingkat",
                karat_core::json::ORJSON_MAX_DEPTH
            )));
        }
        // STUB S-DOC-20: teks yang diterima `json.loads` (NaN/Infinity/-Infinity, float tak hingga, surrogate
        // tunggal) tetapi tidak bisa diwakili serde_json.
        Err(DeepError::Syntax(e)) => {
            return Err(FrappeError::not_implemented(format!(
                "json.loads dengan nilai yang tidak bisa diwakili ({})",
                py_json_error(&e)
            )));
        }
        Err(DeepError::Thread(e)) => return Err(FrappeError::internal(e)),
    };
    if let Some(lit) = karat_core::json::big_int_literal(s) {
        // STUB S-DOC-20: literal integer di luar i64..u64 di teks `json.loads` stdlib (int Python tak terbatas).
        return Err(FrappeError::not_implemented(format!(
            "json.loads dengan integer di luar 64-bit ({lit})"
        )));
    }
    Ok(v)
}

/// Pesan `JSONDecodeError` berbentuk Python (`<pesan>: line L column C (char P)`). Pesan serde_json yang umum
/// dipetakan ke teks modul `json` Python; posisi diambil dari serde_json, jadi tidak dijamin sama untuk input
/// multi-baris atau string yang tidak tertutup (DEV-11).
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

/// `get_user_settings(doctype, for_update)`: string JSON (selalu string, `"{}"` bila kosong).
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
        // `update_user_settings(doctype, user_settings, True)`: cache diisi `json.dumps(json.loads(raw))`,
        // tetapi yang dikembalikan panggilan ini adalah string mentah dari DB.
        let parsed = json_loads(&raw)?;
        hset(ctx, doctype, py_json_dumps(&parsed)).await?;
    }
    Ok(raw)
}

/// `update_user_settings(doctype, user_settings)`: merge dangkal ke setelan tersimpan (`dict.update`), lalu
/// simpan `json.dumps(current)`.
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
    hset(ctx, doctype, py_json_dumps(&Json::Object(current))).await?;
    Ok(())
}

/// Endpoint `save(doctype, user_settings)`: kembalikan input yang di-parse (bukan hasil merge).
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

/// Nama tipe Python untuk nilai hasil `json.loads`.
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

/// Key dict hasil `json.dumps` untuk key non-string (`1` -> `"1"`, `True` -> `"true"`, `None` -> `"null"`).
/// Catatan: dict Python membedakan `1` dan `"1"` (keduanya bisa muncul sebagai key ganda di `json.dumps`);
/// map Karat menyatukannya.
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

/// `dict.update(other)` untuk `other` hasil `json.loads`.
fn dict_update(current: &mut Map<String, Json>, other: &Json) -> Result<(), MetaError> {
    match other {
        Json::Object(m) => {
            for (k, v) in m {
                current.insert(k.clone(), v.clone());
            }
            Ok(())
        }
        // Urutan pasangan (key, value); string = urutan karakter.
        Json::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let seq: Vec<Json> = match item {
                    Json::Array(a) => a.clone(),
                    Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
                    Json::Object(o) => o.keys().map(|k| Json::String(k.clone())).collect(),
                    _ => {
                        // Python 3.14: `TypeError: object is not iterable` dengan catatan (`add_note`); baris
                        // terakhir traceback adalah catatannya [oracle].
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
        // Setiap karakter adalah elemen berpanjang 1.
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

    /// Temuan review L1a-33/L1d-31/L1d-41: keputusan `json.loads` stdlib, bukan serde_json.
    #[test]
    fn json_loads_stdlib_seperti_python() {
        let exc = |s: &str| json_loads_stdlib(s).err().map(|e| e.exc);
        // Nesting 128..1024 nyata (serde_json bawaan menolak mulai 128).
        let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(json_loads_stdlib(&deep(128)).is_ok());
        assert!(json_loads_stdlib(&format!("{{\"a\": {}}}", deep(1023))).is_ok());
        assert_eq!(exc(&deep(1025)), Some(ExcType::NotImplementedError));
        assert_eq!(
            exc(&"[".repeat(karat_core::html::PY_JSON_MAX_DEPTH + 1)),
            Some(ExcType::RecursionError)
        );
        // Diterima Python, tidak bisa diwakili: D-4.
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
        // Ditolak Python: JSONDecodeError seperti sebelumnya.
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
    fn merge_dangkal_menjaga_urutan() {
        // HAR #127, #128 (meta §3.4): hasil = string di §3.3.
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
    fn update_bukan_dict() {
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
    fn pesan_json_decode_error() {
        let msg = |s: &str| match json_loads(s) {
            Err(MetaError::Json(m)) => m,
            other => format!("{other:?}"),
        };
        // Teks oracle: `Expecting value: line 1 column 1 (char 0)`.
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
