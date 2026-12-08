//! Nilai default: `frappe/defaults.py` (`get_defaults_for`, `get_defaults`, `get_global_default`),
//! `frappe.db.get_default`, dan template dokumen baru `model/create_new.py` (`get_new_doc`, `make_new_doc`,
//! `set_user_and_static_default_values`, `get_static_default_value`, `set_dynamic_default_values`,
//! `get_default_based_on_another_field`).
//!
//! Aturan listify sama dengan `karat_desk::boot::defaults` (tahap boot); karat-doc tidak bisa bergantung pada
//! karat-desk (karat-desk memakai crate ini), jadi bagian kecil ini diduplikasi.
//!
//! Cache (M3-D5, M3-D14): upstream menyimpan `get_defaults_for(parent)` di `client_cache` dengan kunci
//! `defaults::<parent>`. Karat menyimpannya di Redis Karat dengan kunci yang sama (invalidasi `karat_auth`
//! `clear_default`/`clear_user_cache` dan `flush_karat_redis` saat restore ikut berlaku), tanpa L1 in-process; miss
//! dibaca lewat koneksi lepas (`karat_db::detached`) supaya insert tidak melakukan consistent read sebelum
//! `getseries`. Request yang sudah [`karat_perm::cache::bypass`] membaca di transaksinya sendiri tanpa Redis.

use crate::serialize::{ValidDict, get_valid_dict};
use crate::{load, pyval};
use indexmap::IndexMap;
use karat_core::meta::is_data_fieldtype;
use karat_core::{Ctx, DocMeta, Document, FrappeResult, MetaRow, Value};
use karat_perm::user_perm::UpEntry;
use serde_json::{Map, Value as Json};

const DEFAULTS_SQL: &str =
    "SELECT `defkey`, `defvalue` FROM `tabDefaultValue` WHERE `parent` = ? ORDER BY `creation`";

/// `get_defaults_for(parent)`: `SELECT defkey, defvalue FROM tabDefaultValue WHERE parent = %s ORDER BY creation`,
/// key berulang menjadi list. Cache Redis `defaults::<parent>` (lihat dokumentasi modul).
pub async fn get_defaults_for(ctx: &mut Ctx, parent: &str) -> FrappeResult<Map<String, Json>> {
    let key = format!("defaults::{parent}");
    let bypass = karat_perm::cache::bypassed(ctx);
    if !bypass && let Ok(Some(Json::Object(cached))) = ctx.site.cache.get::<Json>(&key).await {
        return Ok(cached);
    }
    let params = [Value::from(parent)];
    let rows = if bypass {
        karat_db::sql(&mut ctx.db, DEFAULTS_SQL, &params).await?
    } else {
        karat_db::detached::sql(&ctx.site, &mut ctx.db, DEFAULTS_SQL, &params).await?
    };
    let defaults = listify(rows);
    if !bypass {
        // Cache fail-open: gagal tulis hanya berarti miss berikutnya.
        let _ = ctx
            .site
            .cache
            .set(&key, &Json::Object(defaults.clone()), None)
            .await;
    }
    Ok(defaults)
}

/// Aturan listify `get_defaults_for` atas baris berurutan `creation`.
fn listify(rows: Vec<karat_db::Row>) -> Map<String, Json> {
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
    defaults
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

/// `frappe.db.get_default(key)` (`parent='__default'`): `get_defaults(key)` = `defaults[key]` bila ada, selain itu
/// `defaults.get(frappe.scrub(key))`, lalu `(isinstance(d, list) and d[0]) or d`.
pub async fn get_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<Json>> {
    let defaults = get_defaults_for(ctx, "__default").await?;
    let d = match defaults.get(key) {
        Some(v) => Some(v),
        None => defaults.get(&karat_perm::user_perm::scrub(key)),
    };
    Ok(first_of(d))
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
    new_doc_template_for(ctx, meta, None, None).await
}

/// Template baris child untuk `Document._set_defaults()` (`document.py` 1352–1359):
/// `frappe.new_doc(df.options, parent_doc=self, parentfield=df.fieldname, as_dict=True)`. Default `:DocType` baris
/// child dibaca dari `parent_doc.get(<ref_fieldname>)` (`create_new.py:get_default_based_on_another_field`), bukan
/// `frappe.db.get_default`; lalu `parent = parent_doc.name`, `parenttype = parent_doc.doctype`, dan `parentfield`
/// (`create_new.py:set_dynamic_default_values`).
pub async fn new_child_template(
    ctx: &mut Ctx,
    child_meta: &DocMeta,
    parent: &Document,
    parentfield: &str,
) -> FrappeResult<IndexMap<String, Value>> {
    new_doc_template_for(ctx, child_meta, Some(parent), Some(parentfield)).await
}

/// `frappe.new_doc(doctype, parent_doc=parent_doc, parentfield=parentfield, as_dict=True)` (template baris child di
/// `Document._set_defaults`): default `:DocType` membaca `parent_doc.get(<ref>)`, lalu `parent`/`parenttype` dari
/// induk dan `parentfield`.
pub async fn new_doc_template_for(
    ctx: &mut Ctx,
    meta: &DocMeta,
    parent_doc: Option<&Document>,
    parentfield: Option<&str>,
) -> FrappeResult<IndexMap<String, Value>> {
    let mut out = make_new_doc(ctx, meta).await?;
    set_dynamic_default_values(ctx, meta, &mut out, parent_doc, parentfield).await?;
    Ok(out)
}

/// `create_new.py:make_new_doc(doctype)`: `__islocal`, `owner`, `docstatus`, default user dan statis,
/// `_fix_numeric_types`, `get_valid_dict(sanitize=False)` (nilai list -> "Value for X cannot be a list").
async fn make_new_doc(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<IndexMap<String, Value>> {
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
            // `df.fieldtype != "Link" or frappe.db.exists(df.options, value, cache=True)`; nilai list (default
            // ganda) ikut di-set lalu ditolak `get_valid_dict`.
            if fieldtype != "Link" || db_exists(ctx, options, &value).await? {
                doc.set(fieldname, pyval::from_json(&value));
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
    Ok(out)
}

/// `create_new.py:set_dynamic_default_values(doc, parent_doc, parentfield)`.
async fn set_dynamic_default_values(
    ctx: &mut Ctx,
    meta: &DocMeta,
    out: &mut IndexMap<String, Value>,
    parent_doc: Option<&Document>,
    parentfield: Option<&str>,
) -> FrappeResult<()> {
    let user = ctx.user.clone();
    let user_permissions = karat_perm::get_user_permissions(ctx, &user).await?;
    for df in &meta.fields {
        let (Some(fieldname), Some(default)) = (df.fieldname(), df.get_str("default")) else {
            continue;
        };
        if default.is_empty() {
            continue;
        }
        if let Some(ref_doctype) = default.strip_prefix(':') {
            let value = get_default_based_on_another_field(
                ctx,
                df,
                ref_doctype,
                &user_permissions,
                parent_doc,
            )
            .await?;
            if let Some(v) = value
                && !out.get(fieldname).is_some_and(pyval::truthy)
            {
                out.insert(fieldname.to_owned(), v);
            }
            continue;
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
    if let Some(parent) = parent_doc {
        out.insert(
            "parent".into(),
            parent.get("name").cloned().unwrap_or(Value::Null),
        );
        out.insert("parenttype".into(), Value::from(parent.doctype.as_str()));
    }
    if let Some(pf) = parentfield.filter(|p| !p.is_empty()) {
        out.insert("parentfield".into(), Value::from(pf));
    }
    Ok(())
}

/// `create_new.py:get_default_based_on_another_field(df, user_permissions, parent_doc)`: `ref_doctype =
/// df.default[1:]`, nama acuan dari `parent_doc.get(scrub sederhana)` atau `frappe.db.get_default(...)`, lalu
/// `frappe.db.get_value(ref_doctype, reference_name, df.fieldname)`. Nilai Link yang dibatasi User Permission harus
/// ada di `get_allowed_docs_for_doctype`. `None` = tidak ada default.
async fn get_default_based_on_another_field(
    ctx: &mut Ctx,
    df: &MetaRow,
    ref_doctype: &str,
    user_permissions: &karat_perm::UserPerms,
    parent_doc: Option<&Document>,
) -> FrappeResult<Option<Value>> {
    let Some(fieldname) = df.fieldname() else {
        return Ok(None);
    };
    // `ref_doctype.lower().replace(" ", "_")`.
    let ref_fieldname = ref_doctype.to_lowercase().replace(' ', "_");
    let reference_name = match parent_doc {
        Some(p) => p.get(&ref_fieldname).cloned().unwrap_or(Value::Null),
        None => get_default(ctx, &ref_fieldname)
            .await?
            .map_or(Value::Null, |j| pyval::from_json(&j)),
    };
    let default_value = db_get_value(ctx, ref_doctype, &reference_name, fieldname).await?;
    let options = df.options().unwrap_or_default();
    let up = user_permissions.get(options);
    let parent = df.get_str("parent").unwrap_or_default();
    let allowed = !user_permissions_exist(df, up)
        || match &default_value {
            Some(Value::Str(v)) => karat_perm::user_perm::get_allowed_docs_for_doctype(up, parent)
                .iter()
                .any(|a| a.as_deref() == Some(v.as_str())),
            None | Some(Value::Null) => {
                karat_perm::user_perm::get_allowed_docs_for_doctype(up, parent)
                    .iter()
                    .any(Option::is_none)
            }
            Some(_) => false,
        };
    Ok(if allowed { default_value } else { None })
}

/// `frappe.db.get_value(doctype, name, fieldname)` dengan `name` apa adanya (`database.py:get_values`): `None` untuk
/// DocType biasa -> `None`; Single dengan nama `None` atau sama dengan nama DocType -> tabSingles; nama lain di-SELECT
/// ke `tab<DocType>` (Single: 1146 dari MariaDB); list -> `name IN (...)` dengan urutan default DocType. Nilai
/// tidak ditemukan -> `None`.
async fn db_get_value(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    fieldname: &str,
) -> FrappeResult<Option<Value>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let is_doctype_name = matches!(name, Value::Str(s) if s == doctype) && doctype != "DocType";
    if name.is_null() || is_doctype_name {
        if !meta.issingle() {
            return Ok(None);
        }
        // `get_values_from_single`: nilai mentah teks tabSingles.
        let single = karat_db::singles::get(&ctx.site, &mut ctx.db, doctype).await?;
        return Ok(single
            .values
            .get(fieldname)
            .cloned()
            .flatten()
            .map(Value::Str));
    }
    let table = karat_db::quote_ident(&karat_db::table_name(doctype));
    let column = karat_db::quote_ident(fieldname);
    let rows = if let Value::Json(Json::Array(items)) = name {
        let names: Vec<Value> = items
            .iter()
            .filter(|v| !v.is_null())
            .map(pyval::from_json)
            .collect();
        if names.is_empty() {
            return Ok(None);
        }
        let marks = vec!["?"; names.len()].join(", ");
        let order = meta
            .get_str("sort_field")
            .filter(|s| !s.is_empty())
            .unwrap_or("creation");
        let dir = match meta.get_str("sort_order").filter(|s| !s.is_empty()) {
            Some(d) if d.eq_ignore_ascii_case("asc") => "ASC",
            _ => "DESC",
        };
        let order_sql = order
            .split(',')
            .filter_map(|spec| {
                let mut words = spec.split_whitespace();
                let f = words.next()?;
                let d = match words.next() {
                    Some(w) if w.eq_ignore_ascii_case("asc") => "ASC",
                    Some(_) => "DESC",
                    None => dir,
                };
                Some(format!("{} {d}", karat_db::quote_ident(f)))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT {column} FROM {table} WHERE `name` IN ({marks}) ORDER BY {order_sql} LIMIT 1"
        );
        karat_db::sql(&mut ctx.db, &sql, &names).await?
    } else {
        let sql = format!("SELECT {column} FROM {table} WHERE `name` = ? LIMIT 1");
        karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await?
    };
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| r.into_iter().next().map(|(_, v)| v)))
}

/// `create_new.py:user_permissions_exist(df, doctype_user_permissions)`.
fn user_permissions_exist(df: &MetaRow, up: &[UpEntry]) -> bool {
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

/// `frappe.db.exists(doctype, name, cache=True)` (`database.py:exists`): `doctype == name` (bukan DocType) selalu
/// ada; selain itu `get_value(..., ignore=True)`: list -> salah satu nama ada; tabel tidak ada (Single dengan nama
/// lain) -> tidak ada.
async fn db_exists(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<bool> {
    if doctype != "DocType" && matches!(name, Json::String(s) if s == doctype) {
        return Ok(true);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.issingle() || meta.is_virtual() {
        // `get_value(..., ignore=True)`: tabel `tab<Single>` tidak ada (1146 ditelan).
        return Ok(false);
    }
    let names: Vec<Value> = match name {
        Json::Array(items) => items
            .iter()
            .filter(|v| !v.is_null())
            .map(pyval::from_json)
            .collect(),
        other => vec![pyval::from_json(other)],
    };
    if names.is_empty() {
        return Ok(false);
    }
    let marks = vec!["?"; names.len()].join(", ");
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name` IN ({marks}) LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(&meta.name))
    );
    Ok(!karat_db::sql(&mut ctx.db, &sql, &names).await?.is_empty())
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

    /// Ctx uji atas DB pribadi (`KARAT_TEST_SITES`, snapshot v3) dengan session user `user`; `None` bila env tidak ada.
    async fn db_ctx(user: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        let user_type = karat_perm::roles::user_type(&mut ctx, user).await.unwrap();
        ctx.set_user(user, user_type);
        Some(ctx)
    }

    fn text(t: &IndexMap<String, Value>, key: &str) -> Option<String> {
        t.get(key).filter(|v| !v.is_null()).map(pyval::cstr)
    }

    /// `Document._set_defaults()` baris child (`frappe.new_doc(df.options, parent_doc=self, parentfield=...)`):
    /// default `:KT Simple` KT Validate Row.qty dibaca dari `parent_doc.kt_simple`, bukan `frappe.db.get_default`.
    /// Nilai acuan dari konsol oracle (snapshot v3, user_perm, rollback): induk `kt_simple` = `kt-simple-seed-1` -> qty 1
    /// dan `parent` = nama induk; `kt-m2-002` -> qty 0 dan `simple` = `kt-m2-002` (User Permission `is_default`);
    /// `None`, `""`, atau nama yang tidak ada -> qty None; tanpa `parent_doc` -> `frappe.db.get_default("kt_simple")`
    /// = `kt-simple-seed-2` -> qty 2, `parenttype` None. Template induk KT Validate memakai `kt-m2-002` (default user).
    #[tokio::test]
    async fn template_child_dari_parent_doc() {
        let Some(mut ctx) = db_ctx("user_perm@example.com").await else {
            return;
        };
        let parent_meta = karat_meta::get_meta(&mut ctx, "KT Validate").await.unwrap();
        let row_meta = karat_meta::get_meta(&mut ctx, "KT Validate Row")
            .await
            .unwrap();
        let template = new_doc_template(&mut ctx, &parent_meta).await.unwrap();
        assert_eq!(text(&template, "kt_simple").as_deref(), Some("kt-m2-002"));
        assert_eq!(text(&template, "rate").as_deref(), Some("2000.5"));

        let mut parent = Document::new("KT Validate");
        parent.set("kt_simple", Value::from("kt-simple-seed-1"));
        parent.set("name", Value::from("ktv-x"));
        let row = new_child_template(&mut ctx, &row_meta, &parent, "items")
            .await
            .unwrap();
        assert_eq!(row.get("qty"), Some(&Value::Int(1)));
        assert_eq!(text(&row, "parent").as_deref(), Some("ktv-x"));
        assert_eq!(text(&row, "parenttype").as_deref(), Some("KT Validate"));
        assert_eq!(text(&row, "parentfield").as_deref(), Some("items"));
        assert_eq!(text(&row, "simple").as_deref(), Some("kt-m2-002"));
        assert_eq!(
            text(&row, "owner").as_deref(),
            Some("user_perm@example.com")
        );

        parent.set("kt_simple", Value::from("kt-m2-002"));
        let row = new_child_template(&mut ctx, &row_meta, &parent, "items")
            .await
            .unwrap();
        assert_eq!(row.get("qty"), Some(&Value::Int(0)));

        for missing in [Value::Null, Value::from(""), Value::from("tidak-ada")] {
            parent.set("kt_simple", missing);
            let row = new_child_template(&mut ctx, &row_meta, &parent, "items")
                .await
                .unwrap();
            assert!(row.get("qty").is_none_or(Value::is_null), "{row:?}");
        }

        // Tanpa parent_doc (`reset_values_if_no_permlevel_access` baris baru): `frappe.db.get_default("kt_simple")`.
        let row = new_doc_template(&mut ctx, &row_meta).await.unwrap();
        assert_eq!(row.get("qty"), Some(&Value::Int(2)));
        assert!(row.get("parenttype").is_none_or(Value::is_null));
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
