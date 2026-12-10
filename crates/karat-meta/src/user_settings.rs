//! `frappe/model/utils/user_settings.py`: setelan view per user per DocType (`get_user_settings`,
//! `update_user_settings`, endpoint `get`/`save`).
//!
//! Hash Redis `_user_settings` milik Karat (prefix `<db_name>|`, M2-D1), field `<doctype>::<user>`, nilai string
//! `json.dumps(...)` (disimpan sebagai JSON string, bukan pickle; SPEC "Larangan berbagi state"). Miss dibaca dari
//! `__UserSettings`. Upstream menyinkronkan hash ke `__UserSettings` lewat job `hourly_maintenance`
//! (`sync_user_settings`); STUB S-META-02: job itu belum ada (M5, FR-JOB), jadi setelan yang belum tersinkron hilang
//! saat kunci `<db_name>|_user_settings` di Redis Karat dikosongkan (harness setelah DB dipulihkan).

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
    // STUB S-META-02: hanya hash Redis, tanpa sinkron ke `__UserSettings` (job M5).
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

/// `json.loads(s)` dengan error `JSONDecodeError`.
pub fn json_loads(s: &str) -> Result<Json, MetaError> {
    // Literal `-0` = int 0 seperti `json.loads` (temuan review L1d-23); panjang teks tidak berubah.
    let s = karat_core::json::normalize_neg_zero(s);
    serde_json::from_str(&s).map_err(|e| MetaError::Json(py_json_error(&e)))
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
