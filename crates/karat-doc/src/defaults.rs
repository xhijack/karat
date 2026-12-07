//! Nilai default: `frappe/defaults.py` (`get_defaults_for`, `get_defaults`, `get_global_default`),
//! `frappe.db.get_default`, dan template dokumen baru `model/create_new.py` (`make_new_doc`,
//! `set_user_and_static_default_values`, `get_static_default_value`, `set_dynamic_default_values`).
//!
//! Aturan listify sama dengan `karat_desk::boot::defaults` (tahap boot); karat-doc tidak bisa bergantung pada
//! karat-desk (karat-desk memakai crate ini), jadi bagian kecil ini diduplikasi. Upstream meng-cache
//! `get_defaults_for` di `client_cache`; Karat M1 membaca DB setiap kali, hasilnya sama.

use crate::serialize::{ValidDict, get_valid_dict};
use crate::{load, pyval};
use indexmap::IndexMap;
use karat_core::meta::is_data_fieldtype;
use karat_core::{Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `get_defaults_for(parent)`: `SELECT defkey, defvalue FROM tabDefaultValue WHERE parent = %s ORDER BY creation`,
/// key berulang menjadi list.
pub async fn get_defaults_for(ctx: &mut Ctx, parent: &str) -> FrappeResult<Map<String, Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `defkey`, `defvalue` FROM `tabDefaultValue` WHERE `parent` = ? ORDER BY `creation`",
        &[Value::from(parent)],
    )
    .await?;
    let mut defaults = Map::new();
    for r in rows {
        let key = r.get("defkey").map(pyval::cstr).unwrap_or_default();
        let value = match r.get("defvalue") {
            None | Some(Value::Null) => None,
            Some(v) => Some(pyval::cstr(v)),
        };
        let new = value.clone().map_or(Json::Null, Json::String);
        match defaults.get_mut(&key) {
            Some(existing) => {
                if !existing.is_array() && *existing != new {
                    *existing = Json::Array(vec![existing.clone()]);
                }
                let contained = match &*existing {
                    Json::Array(items) => items.contains(&new),
                    // `d.defvalue not in defaults[key]` pada string: cek substring.
                    Json::String(s) => matches!(&new, Json::String(n) if s.contains(n.as_str())),
                    _ => false,
                };
                if !contained && let Json::Array(items) = existing {
                    items.push(new);
                }
            }
            None => {
                if value.is_some() {
                    defaults.insert(key, new);
                }
            }
        }
    }
    Ok(defaults)
}

/// `frappe.defaults.get_defaults(user)`: global, ditimpa default user, lalu `user` dan `owner`.
pub async fn get_defaults(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let mut defaults = get_defaults_for(ctx, "__default").await?;
    for (k, v) in get_defaults_for(ctx, user).await? {
        defaults.insert(k, v);
    }
    defaults.insert("user".into(), Json::String(user.to_owned()));
    defaults.insert("owner".into(), Json::String(user.to_owned()));
    Ok(defaults)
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

/// `frappe.db.get_default(key)` (`parent='__default'`).
pub async fn get_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<Json>> {
    let defaults = get_defaults_for(ctx, "__default").await?;
    Ok(first_of(defaults.get(key)))
}

/// `frappe.defaults.get_global_default(key)`: dari `get_defaults()` user sesi (global + user). Bypass
/// `not_in_user_permission` M1: hanya Administrator yang sampai di jalur ini (STUB S-DOC-02).
pub async fn get_global_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<Json>> {
    let user = ctx.user.clone();
    let defaults = get_defaults(ctx, &user).await?;
    Ok(first_of(defaults.get(key)))
}

/// Nilai default sebagai teks (None bila tidak ada).
pub fn as_text(v: Option<&Json>) -> Option<String> {
    match v {
        Some(Json::String(s)) => Some(s.clone()),
        Some(Json::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// `frappe.utils.now()`: `now_datetime().strftime("%Y-%m-%d %H:%M:%S.%f")`, selalu 6 digit mikrodetik.
pub fn now_str(ctx: &Ctx) -> FrappeResult<String> {
    let dt = ctx.now()?;
    Ok(format!(
        "{} {:02}:{:02}:{:02}.{:06}",
        karat_core::value::py_str_date(&dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.microsecond()
    ))
}

/// `frappe.new_doc(doctype, as_dict=True)` tanpa parent: `get_new_doc` (`make_new_doc` +
/// `set_dynamic_default_values`). Urutan key: valid field, `doctype`, `__islocal`, `__unsaved` (bukan Single).
pub async fn new_doc_template(
    ctx: &mut Ctx,
    meta: &DocMeta,
) -> FrappeResult<IndexMap<String, Value>> {
    let user = ctx.user.clone();
    let mut doc = Document::new(meta.name.clone());
    doc.set("__islocal", Value::Int(1));
    doc.set("owner", Value::from(user.as_str()));
    doc.set("docstatus", Value::Int(0));
    load::init_valid_columns(&mut doc, meta);

    // set_user_and_static_default_values. Bypass user permission M1 (Administrator, STUB S-DOC-02).
    let defaults = get_defaults(ctx, &user).await?;
    let title_field = meta.get_str("title_field").unwrap_or_default().to_owned();
    for df in &meta.fields {
        let fieldtype = df.fieldtype();
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if !is_data_fieldtype(fieldtype) {
            continue;
        }
        let options = df.options().unwrap_or_default();
        // get_user_default_value: hanya Link bukan ke User.
        let user_default = if fieldtype == "Link" && options != "User" {
            defaults
                .get(fieldname)
                .filter(|v| karat_core::pystr::truthy(v))
                .cloned()
        } else {
            None
        };
        if let Some(value) = user_default {
            let Json::String(text) = value else {
                // STUB S-DOC-02: default user ganda (list) untuk field Link.
                return Err(FrappeError::not_implemented(format!(
                    "default user ganda untuk {}.{fieldname}",
                    meta.name
                )));
            };
            if link_exists(ctx, options, &text).await? {
                doc.set(fieldname, Value::Str(text));
            }
            continue;
        }
        if fieldname == title_field {
            continue;
        }
        if let Some(v) = static_default(ctx, df, &user)? {
            doc.set(fieldname, v);
        }
    }
    load::fix_numeric_types(&mut doc, meta);
    let mut out = get_valid_dict(
        &doc,
        meta,
        ValidDict {
            sanitize: false,
            ..ValidDict::default()
        },
    )?;
    out.insert("doctype".into(), Value::from(meta.name.as_str()));
    out.insert("__islocal".into(), Value::Int(1));
    if !meta.issingle() {
        out.insert("__unsaved".into(), Value::Int(1));
    }

    // set_dynamic_default_values (tanpa parent_doc).
    for df in &meta.fields {
        let (Some(fieldname), Some(default)) = (df.fieldname(), df.get_str("default")) else {
            continue;
        };
        if default.is_empty() {
            continue;
        }
        if default.starts_with(':') {
            // STUB S-DOC-02: default dari dokumen lain (`get_default_based_on_another_field`).
            return Err(FrappeError::not_implemented(format!(
                "default ':' untuk {}.{fieldname}",
                meta.name
            )));
        }
        let is_now = default.eq_ignore_ascii_case("now");
        match df.fieldtype() {
            "Datetime" if is_now => {
                out.insert(fieldname.to_owned(), Value::Datetime(ctx.now()?));
            }
            "Time" if is_now => {
                let now = ctx.now()?;
                out.insert(
                    fieldname.to_owned(),
                    Value::Str(format!(
                        "{:02}:{:02}:{:02}.{:06}",
                        now.hour(),
                        now.minute(),
                        now.second(),
                        now.microsecond()
                    )),
                );
            }
            _ => {}
        }
    }
    Ok(out)
}

/// `get_static_default_value(df, ...)` tanpa user permission.
fn static_default(ctx: &Ctx, df: &karat_core::MetaRow, user: &str) -> FrappeResult<Option<Value>> {
    let default = df.get_str("default").unwrap_or_default();
    if !default.is_empty() {
        return Ok(match default {
            "__user" => Some(Value::from(user)),
            "Today" => Some(Value::Str(karat_core::value::py_str_date(
                &ctx.now()?.date(),
            ))),
            d if d.starts_with(':') => None,
            d => Some(Value::from(d)),
        });
    }
    if df.fieldtype() == "Select"
        && let Some(options) = df.options()
        && !options.is_empty()
        && !matches!(options, "[Select]" | "Loading...")
    {
        let first = options.split('\n').next().unwrap_or_default();
        return Ok(Some(Value::from(first)));
    }
    Ok(None)
}

/// `frappe.db.exists(doctype, name)`.
async fn link_exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.issingle() {
        return Ok(true);
    }
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name` = ? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(&meta.name))
    );
    Ok(!karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)])
        .await?
        .is_empty())
}
