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
use karat_perm::user_perm::UpEntry;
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

/// `frappe.defaults.get_global_default(key)`: dari `get_defaults()` user sesi (global + user), lalu
/// `not_in_user_permission(key, value)` (User Permission session user untuk `frappe.unscrub(key)`).
pub async fn get_global_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<Json>> {
    let user = ctx.user.clone();
    let defaults = get_defaults(ctx, &user).await?;
    let value = first_of(defaults.get(key));
    let probe = value.clone().unwrap_or(Json::Null);
    if karat_perm::user_perm::not_in_user_permission(ctx, key, &probe, &user).await? {
        return Ok(None);
    }
    Ok(value)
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

    // set_user_and_static_default_values: User Permission dan default session user.
    let user_permissions = karat_perm::get_user_permissions(ctx, &user).await?;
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
        // `user_permissions.get(df.options, [])`, lalu `filter_allowed_docs_for_doctype(..., df.parent)`.
        let up = user_permissions.get(options);
        let (allowed, default_doc) =
            karat_perm::user_perm::filter_allowed_docs_for_doctype(up, &meta.name);
        let user_default = get_user_default_value(df, &defaults, up, &allowed, default_doc);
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
        if let Some(v) = static_default(ctx, df, &user, up, &allowed)? {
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

/// `create_new.py:user_permissions_exist(df, doctype_user_permissions)`.
fn user_permissions_exist(df: &karat_core::MetaRow, up: &[UpEntry]) -> bool {
    df.fieldtype() == "Link" && !df.truthy("ignore_user_permissions") && !up.is_empty()
}

/// `create_new.py:validate_value_via_user_permissions(df, doctype_user_permissions, allowed_records,
/// user_default)`: bila ada User Permission untuk target Link dan `allowed_records` tidak kosong, nilai
/// (`user_default or df.default`) harus ada di `allowed_records` (`value in list`; list default tidak pernah cocok).
fn validate_value_via_user_permissions(
    df: &karat_core::MetaRow,
    up: &[UpEntry],
    allowed: &[Option<String>],
    user_default: Option<&Json>,
) -> bool {
    if !(user_permissions_exist(df, up) && !allowed.is_empty()) {
        return true;
    }
    let value = match user_default.filter(|v| karat_core::pystr::truthy(v)) {
        Some(v) => v.clone(),
        None => df.get("default").map_or(Json::Null, Value::to_json),
    };
    match value {
        Json::String(v) => allowed.iter().any(|a| a.as_deref() == Some(v.as_str())),
        Json::Null => allowed.iter().any(Option::is_none),
        _ => false,
    }
}

/// `create_new.py:get_user_default_value(df, defaults, doctype_user_permissions, allowed_records, default_doc)`:
/// hanya Link bukan ke User; `default_doc` User Permission (`is_default` atau entri tunggal) didahulukan kecuali
/// `ignore_user_permissions`, lalu default user bila diizinkan User Permission.
fn get_user_default_value(
    df: &karat_core::MetaRow,
    defaults: &Map<String, Json>,
    up: &[UpEntry],
    allowed: &[Option<String>],
    default_doc: Option<String>,
) -> Option<Json> {
    if df.fieldtype() != "Link" || df.options() == Some("User") {
        return None;
    }
    if !df.truthy("ignore_user_permissions")
        && let Some(doc) = default_doc.filter(|d| !d.is_empty())
    {
        return Some(Json::String(doc));
    }
    let user_default = df.fieldname().and_then(|f| defaults.get(f));
    let allowed_by = validate_value_via_user_permissions(df, up, allowed, user_default);
    user_default
        .filter(|v| karat_core::pystr::truthy(v) && allowed_by)
        .cloned()
}

/// `get_static_default_value(df, doctype_user_permissions, allowed_records)`.
fn static_default(
    ctx: &Ctx,
    df: &karat_core::MetaRow,
    user: &str,
    up: &[UpEntry],
    allowed: &[Option<String>],
) -> FrappeResult<Option<Value>> {
    let default = df.get_str("default").unwrap_or_default();
    if !default.is_empty() {
        return Ok(match default {
            "__user" => Some(Value::from(user)),
            "Today" => Some(Value::Str(karat_core::value::py_str_date(
                &ctx.now()?.date(),
            ))),
            d if d.starts_with(':') => None,
            d => {
                let is_allowed = validate_value_via_user_permissions(df, up, allowed, None);
                (df.fieldtype() != "Link" || df.options() == Some("User") || is_allowed)
                    .then(|| Value::from(d))
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::MetaRow;
    use karat_perm::user_perm::PyNum;
    use serde_json::json;

    fn link(options: &str, extra: &[(&str, Value)]) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from("simple"));
        v.insert("fieldtype".into(), Value::from("Link"));
        v.insert("options".into(), Value::from(options));
        for (k, val) in extra {
            v.insert((*k).into(), val.clone());
        }
        MetaRow::new("DocField", v)
    }

    fn up(doc: &str, applicable_for: Option<&str>, is_default: i64) -> UpEntry {
        UpEntry {
            doc: Some(doc.to_owned()),
            applicable_for: applicable_for.map(str::to_owned),
            is_default: PyNum::Int(is_default),
            hide_descendants: PyNum::Int(0),
        }
    }

    /// `create_new.py:get_user_default_value`: `default_doc` User Permission menang kecuali
    /// `ignore_user_permissions`; default user hanya dipakai bila ada di `allowed_records`.
    #[test]
    fn default_user_dari_user_permission() {
        let df = link("KT Simple", &[]);
        let entries = [up("seed-1", None, 0), up("m2-002", None, 1)];
        let (allowed, default_doc) =
            karat_perm::user_perm::filter_allowed_docs_for_doctype(&entries, "KT Parent");
        let mut defaults = Map::new();
        defaults.insert("simple".into(), json!("seed-1"));
        assert_eq!(
            get_user_default_value(&df, &defaults, &entries, &allowed, default_doc),
            Some(json!("m2-002"))
        );
        // ignore_user_permissions: default user tetap dicek tetapi tanpa batasan.
        let ignore = link("KT Simple", &[("ignore_user_permissions", Value::Int(1))]);
        assert_eq!(
            get_user_default_value(
                &ignore,
                &defaults,
                &entries,
                &allowed,
                Some("m2-002".into())
            ),
            Some(json!("seed-1"))
        );
        // Default user di luar User Permission dibuang.
        defaults.insert("simple".into(), json!("seed-2"));
        assert_eq!(
            get_user_default_value(&df, &defaults, &entries, &allowed, None),
            None
        );
        // Link ke User tidak pernah memakai User Permission.
        let user = link("User", &[]);
        assert_eq!(
            get_user_default_value(&user, &defaults, &entries, &allowed, Some("x".into())),
            None
        );
    }

    /// `validate_value_via_user_permissions`: tanpa User Permission atau `allowed_records` kosong selalu sah; nilai
    /// list tidak pernah ada di `allowed_records`.
    #[test]
    fn validasi_nilai_lewat_user_permission() {
        let df = link("KT Simple", &[("default", Value::from("seed-3"))]);
        let entries = [up("seed-1", None, 0), up("seed-3", Some("KT Parent"), 0)];
        let only_simple = vec![Some("seed-1".to_owned())];
        assert!(!validate_value_via_user_permissions(
            &df,
            &entries,
            &only_simple,
            None
        ));
        let with_parent = vec![Some("seed-1".to_owned()), Some("seed-3".to_owned())];
        assert!(validate_value_via_user_permissions(
            &df,
            &entries,
            &with_parent,
            None
        ));
        assert!(!validate_value_via_user_permissions(
            &df,
            &entries,
            &with_parent,
            Some(&json!(["seed-1"]))
        ));
        assert!(validate_value_via_user_permissions(&df, &[], &[], None));
        assert!(validate_value_via_user_permissions(
            &df,
            &entries,
            &[],
            Some(&json!("apa-saja"))
        ));
    }
}
