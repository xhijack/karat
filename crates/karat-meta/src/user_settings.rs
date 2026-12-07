//! `frappe/model/utils/user_settings.py`: setelan view per user per DocType (`get_user_settings`,
//! `update_user_settings`, endpoint `get`/`save`).
//!
//! Upstream menyimpan string `json.dumps(...)` di hash Redis `_user_settings` (field `<doctype>::<user>`) dan
//! menyinkronkannya ke `__UserSettings` lewat job `hourly_maintenance`. Karat M1 (D-1): hash yang sama in-process
//! per site; miss dibaca dari `__UserSettings`. STUB S-META-02: belum ada `sync_user_settings` (M5, FR-JOB), jadi
//! setelan yang belum tersinkron hilang saat Karat restart.

use crate::error::MetaError;
use karat_core::json::py_json_dumps;
use karat_core::{Ctx, ExcType, Value};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Hash `_user_settings` satu site: field -> string JSON (`None` = `hset(..., None)`).
#[derive(Default)]
struct UserSettingsCache(RwLock<HashMap<String, Option<String>>>);

fn cache(ctx: &Ctx) -> Arc<UserSettingsCache> {
    ctx.site.ext.get_or_default::<UserSettingsCache>()
}

fn key(ctx: &Ctx, doctype: &str) -> String {
    format!("{doctype}::{}", ctx.user)
}

fn hget(ctx: &Ctx, doctype: &str) -> Option<String> {
    let c = cache(ctx);
    let k = key(ctx, doctype);
    let found = match c.0.read() {
        Ok(g) => g.get(&k).cloned(),
        Err(p) => p.into_inner().get(&k).cloned(),
    };
    found.flatten()
}

fn hset(ctx: &Ctx, doctype: &str, value: String) {
    // STUB S-META-02: hanya cache in-process, tanpa sinkron ke `__UserSettings`.
    let c = cache(ctx);
    let k = key(ctx, doctype);
    match c.0.write() {
        Ok(mut g) => {
            g.insert(k, Some(value));
        }
        Err(p) => {
            p.into_inner().insert(k, Some(value));
        }
    }
}

/// Semua entri hash per site (`hgetall`), untuk job sinkron M5 dan uji.
pub fn entries(site: &karat_core::Site) -> Vec<(String, String)> {
    let c = site.ext.get_or_default::<UserSettingsCache>();
    let g = match c.0.read() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let mut out: Vec<(String, String)> = g
        .iter()
        .filter_map(|(k, v)| v.as_ref().map(|v| (k.clone(), v.clone())))
        .collect();
    out.sort();
    out
}

/// `json.loads(s)` dengan error `JSONDecodeError`.
pub fn json_loads(s: &str) -> Result<Json, MetaError> {
    serde_json::from_str(s).map_err(|e| MetaError::Json(py_json_error(&e)))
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
    if let Some(v) = hget(ctx, doctype) {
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
        hset(ctx, doctype, py_json_dumps(&parsed));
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
    hset(ctx, doctype, py_json_dumps(&Json::Object(current)));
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
