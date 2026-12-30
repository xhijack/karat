//! Default values: `frappe/defaults.py` (`get_defaults_for`, `get_defaults`, `get_global_default`),
//! `frappe.db.get_default`, and the new document template of `model/create_new.py` (`get_new_doc`, `make_new_doc`,
//! `set_user_and_static_default_values`, `get_static_default_value`, `set_dynamic_default_values`,
//! `get_default_based_on_another_field`).
//!
//! The listify rules are the same as in `karat_desk::boot::defaults` (boot stage); karat-doc cannot depend on
//! karat-desk (karat-desk uses this crate), so this small part is duplicated.
//!
//! Cache (M3-D5, M3-D14): upstream stores `get_defaults_for(parent)` in `client_cache` under the key
//! `defaults::<parent>`. Karat stores it in Karat's Redis under the same key (the invalidation by `karat_auth`
//! `clear_default`/`clear_user_cache` and `flush_karat_redis` on restore apply too), without an in-process L1; a
//! miss is read through a detached connection (`karat_db::detached`) so that an insert does no consistent read
//! before `getseries`. A request that is already in [`karat_perm::cache::bypass`] reads in its own transaction
//! without Redis.

use crate::serialize::{ValidDict, get_valid_dict};
use crate::{load, pyval};
use indexmap::IndexMap;
use karat_core::meta::is_data_fieldtype;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value};
use karat_db::query::dbutil::{self, OneValue, ValuesOpts};
use karat_perm::user_perm::UpEntry;
use serde_json::{Map, Value as Json};

const DEFAULTS_SQL: &str =
    "SELECT `defkey`, `defvalue` FROM `tabDefaultValue` WHERE `parent` = ? ORDER BY `creation`";

/// `get_defaults_for(parent)`: `SELECT defkey, defvalue FROM tabDefaultValue WHERE parent = %s ORDER BY creation`,
/// repeated keys become a list. Redis cache `defaults::<parent>` (see the module documentation).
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
        // Fail-open cache: a failed write only means that the next read is a miss.
        let _ = ctx
            .site
            .cache
            .set(&key, &Json::Object(defaults.clone()), None)
            .await;
    }
    Ok(defaults)
}

/// The listify rules of `get_defaults_for` over rows in `creation` order.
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
                    // `d.defvalue not in defaults[key]` on a string: a substring check.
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

/// `frappe.defaults.get_defaults(user)`: global, overridden by the user's defaults, then `user` and `owner`.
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

/// `frappe.db.get_default(key)` (`parent='__default'`): `get_defaults(key)` = `defaults[key]` if present, otherwise
/// `defaults.get(frappe.scrub(key))`, then `(isinstance(d, list) and d[0]) or d`.
pub async fn get_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<Json>> {
    let defaults = get_defaults_for(ctx, "__default").await?;
    let d = match defaults.get(key) {
        Some(v) => Some(v),
        None => defaults.get(&karat_perm::user_perm::scrub(key)),
    };
    Ok(first_of(d))
}

/// `frappe.defaults.get_global_default(key)`: from `get_defaults()` of the session user (global + user), then
/// `not_in_user_permission(key, value)` (the session user's User Permissions for `frappe.unscrub(key)`).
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

/// A default value as text (None when there is none).
pub fn as_text(v: Option<&Json>) -> Option<String> {
    match v {
        Some(Json::String(s)) => Some(s.clone()),
        Some(Json::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// `frappe.utils.now()`: `now_datetime().strftime("%Y-%m-%d %H:%M:%S.%f")`, always 6 microsecond digits.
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

/// `frappe.new_doc(doctype, as_dict=True)` without a parent: `get_new_doc` (`make_new_doc` +
/// `set_dynamic_default_values`). Key order: valid fields, `doctype`, `__islocal`, `__unsaved` (Single too, see
/// [`make_new_doc`]).
pub async fn new_doc_template(
    ctx: &mut Ctx,
    meta: &DocMeta,
) -> FrappeResult<IndexMap<String, Value>> {
    new_doc_template_for(ctx, meta, None, None).await
}

/// Child row template for `Document._set_defaults()` (`document.py` 1352–1359): `frappe.new_doc(df.options,
/// parent_doc=self, parentfield=df.fieldname, as_dict=True)`. A `:DocType` default of a child row is read from
/// `parent_doc.get(<ref_fieldname>)` (`create_new.py:get_default_based_on_another_field`), not
/// `frappe.db.get_default`; then `parent = parent_doc.name`, `parenttype = parent_doc.doctype`, and `parentfield`
/// (`create_new.py:set_dynamic_default_values`).
pub async fn new_child_template(
    ctx: &mut Ctx,
    child_meta: &DocMeta,
    parent: &Document,
    parentfield: &str,
) -> FrappeResult<IndexMap<String, Value>> {
    new_doc_template_for(ctx, child_meta, Some(parent), Some(parentfield)).await
}

/// `frappe.new_doc(doctype, parent_doc=parent_doc, parentfield=parentfield, as_dict=True)` (child row template in
/// `Document._set_defaults`): a `:DocType` default reads `parent_doc.get(<ref>)`, then `parent`/`parenttype` from
/// the parent, and `parentfield`.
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

/// `create_new.py:make_new_doc(doctype)`: `__islocal`, `owner`, `docstatus`, user and static defaults,
/// `_fix_numeric_types`, `get_valid_dict(sanitize=False)` (a list value -> "Value for X cannot be a list"), then
/// `__unsaved: 1` for all DocTypes including Single (K-M5-44).
async fn make_new_doc(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<IndexMap<String, Value>> {
    let user = ctx.user.clone();
    let mut doc = Document::new(meta.name.clone());
    doc.set("__islocal", Value::Int(1));
    doc.set("owner", Value::from(user.as_str()));
    doc.set("docstatus", Value::Int(0));
    load::init_valid_columns(&mut doc, meta);

    // set_user_and_static_default_values: User Permissions and defaults of the session user.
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
        // `user_permissions.get(df.options, [])`, then `filter_allowed_docs_for_doctype(..., df.parent)`.
        let up = user_permissions.get(options);
        let (allowed, default_doc) =
            karat_perm::user_perm::filter_allowed_docs_for_doctype(up, &meta.name);
        let user_default = get_user_default_value(df, &defaults, up, &allowed, default_doc);
        if let Some(value) = user_default {
            // `df.fieldtype != "Link" or frappe.db.exists(df.options, value, cache=True)`; a list value (duplicate
            // defaults) is set too and then rejected by `get_valid_dict`.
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
    load::fix_numeric_types(&mut doc, meta)?;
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
    // `if not getattr(doc.meta, "issingle", False): doc["__unsaved"] = 1` (create_new.py 44-45) is checked on the
    // `frappe._dict` returned by `get_valid_dict`: `_dict.__getattr__` = `dict.get`, so `doc.meta` is None,
    // `getattr(None, "issingle", False)` is False, and `__unsaved` is always set, for Single too (K-M5-44, P1
    // handoff-s16). Visible in `getdoc`/`frappe.client.get`/REST of a Single without `tabSingles` rows
    // (`model/document.py:load_from_db` -> `frappe.new_doc(as_dict=True)`, e.g. Customize Form) and in a Single insert
    // (`_set_defaults` -> `update_if_missing`).
    out.insert("__unsaved".into(), Value::Int(1));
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

/// `create_new.py:get_default_based_on_another_field(df, user_permissions, parent_doc)`:
/// `ref_doctype = df.default[1:]`, the reference name from `parent_doc.get(simple scrub)` or
/// `frappe.db.get_default(...)`, then `frappe.db.get_value(ref_doctype, reference_name, df.fieldname)`. A Link
/// value restricted by User Permission must be in `get_allowed_docs_for_doctype`. `None` = no default.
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

/// `frappe.db.get_value(doctype, name, fieldname)` with `name` as is, through the port of
/// `database/database.py: get_values` ([`dbutil::get_value`], default `order_by` `creation` DESC). Upstream rules
/// that the former hand-written query skipped (review findings L1d-04, L1d-21, L1d-22):
///
/// - `database/query.py:Engine.apply_filters` + `database/utils.py:convert_to_value`: str/int/bool = `{name: v}`
///   (bool becomes 0/1, compared numerically by MariaDB); float and other types
///   `ValueError: Unsupported filters type`; dict = dict filter (unknown column 1054); list = one filter
///   `[f, op, v]`, `name IN (...)` for a list of names, or a nested structure ("Error parsing nested filters");
/// - `None` or the DocType name (not `DocType`): Single -> `get_values_from_single` with `cast` by the Single's
///   fieldtype (`Data` NULL -> `""`, Int -> int, ...), other DocTypes -> None without a query.
async fn db_get_value(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    fieldname: &str,
) -> FrappeResult<Option<Value>> {
    let filters = match name {
        Value::Null | Value::Json(Json::Null) => None,
        // `type(filters).__name__` for `date`/`datetime`/`timedelta` (the value of a parent Date/Datetime/Time column
        // from the DB or the default `now`): rejected by `Engine.apply_filters` before the query, not ISO text looked
        // up as a name (review finding L1d-42).
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => {
            let ty = pyval::py_type_name(name).trim_start_matches("datetime.");
            return Err(FrappeError::new(
                ExcType::ValueError,
                format!("Unsupported filters type: {ty}"),
            ));
        }
        other => Some(other.to_json()),
    };
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::get_value(
            &mut env,
            doctype,
            filters.as_ref(),
            &Json::String(fieldname.to_owned()),
            &ValuesOpts::default(),
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(match res? {
        None => None,
        Some(OneValue::Scalar(v)) => Some(v),
        Some(OneValue::Tuple(row)) => row.into_iter().next(),
        Some(OneValue::Dict(row)) => row.into_values().next(),
    })
}

/// `create_new.py:user_permissions_exist(df, doctype_user_permissions)`.
fn user_permissions_exist(df: &MetaRow, up: &[UpEntry]) -> bool {
    df.fieldtype() == "Link" && !df.truthy("ignore_user_permissions") && !up.is_empty()
}

/// `create_new.py:validate_value_via_user_permissions(df, doctype_user_permissions, allowed_records,
/// user_default)`: when there is a User Permission for the Link target and `allowed_records` is not empty, the
/// value (`user_default or df.default`) must be in `allowed_records` (`value in list`; a list default never
/// matches).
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
/// only for a Link that does not point to User; the User Permission `default_doc` (`is_default` or a single entry)
/// comes first unless `ignore_user_permissions`, then the user's default when User Permission allows it.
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

/// `frappe.db.exists(doctype, name, cache=True)` (`database.py:exists`): `doctype == name` (not DocType) always
/// exists; otherwise `get_value(..., ignore=True)`: list -> one of the names exists; no table (a Single with
/// another name) -> does not exist.
async fn db_exists(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<bool> {
    if doctype != "DocType" && matches!(name, Json::String(s) if s == doctype) {
        return Ok(true);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.issingle() || meta.is_virtual() {
        // `get_value(..., ignore=True)`: table `tab<Single>` does not exist (1146 is swallowed).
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

// ---------------------------------------------------------------------------------------------------------
// Writing defaults (M5 S17, plan section 9: `defaults.rs` wave 3): `frappe/defaults.py:set_default` (149-178),
// `add_default` (181-193), `clear_default` (196-234), `_clear_cache` (272-275), and
// `cache_manager.py:clear_defaults_cache(user)` (124-129).

/// `common_default_keys` (`frappe/cache_manager.py`): `["__default", "__global"]`.
pub const COMMON_DEFAULT_KEYS: [&str; 2] = ["__default", "__global"];

/// `clear_defaults_cache(user)` with a truthy `user`: `defaults::<user>`, `defaults::__default`,
/// `defaults::__global`; without a user: all `defaults::*`, except while installing frappe (`cache_manager.py`
/// 128).
pub async fn clear_defaults_cache(ctx: &mut Ctx, user: Option<&str>) -> FrappeResult<()> {
    let cache = ctx.site.cache.clone();
    match user.filter(|u| !u.is_empty()) {
        Some(u) => {
            let k = format!("defaults::{u}");
            cache
                .delete(&[k.as_str(), "defaults::__default", "defaults::__global"])
                .await?;
        }
        None if crate::dispatch::installing_frappe(&ctx.flags) => {}
        None => {
            cache.delete_keys("defaults::").await?;
        }
    }
    Ok(())
}

/// `_clear_cache(parent)`: `frappe.clear_cache(user=parent if parent not in common_default_keys else None)`, that
/// is the cache of user `parent`, or the full site cache ([`crate::custom::clear_cache_for`]) for `None`,
/// `"__default"`, `"__global"`. While installing an app nothing is dropped (`defaults.py:_clear_cache` 273).
async fn clear_cache_for(ctx: &mut Ctx, parent: Option<&str>) -> FrappeResult<()> {
    if ctx.flags.in_install.is_some() {
        return Ok(());
    }
    match parent.filter(|p| !p.is_empty() && !COMMON_DEFAULT_KEYS.contains(p)) {
        Some(user) => karat_auth::session::clear_user_cache(ctx, user).await,
        None => crate::custom::clear_cache_for(ctx, None).await,
    }
}

/// Dropping the defaults cache is repeated after the commit and after a rollback (M5-D11 a): before that, other
/// readers still see the old value, and may already have filled a cache that does not expire with it.
pub(crate) fn repeat_clear(ctx: &mut Ctx, parent: &str) {
    let mut keys = COMMON_DEFAULT_KEYS.to_vec();
    if !parent.is_empty() && !keys.contains(&parent) {
        keys.push(parent);
    }
    let keys: Vec<String> = keys.iter().map(|k| format!("defaults::{k}")).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    crate::cache_keys::repeat(ctx, &keys);
}

/// `add_default(key, value, parent, parenttype=None)`: DocType DefaultValue `{parent, parenttype or "__default",
/// parentfield: "system_defaults", defkey, defvalue}` with `insert(ignore_permissions=True)`, then
/// `_clear_cache(parent)`.
pub async fn add_default(
    ctx: &mut Ctx,
    key: &str,
    value: &Value,
    parent: &str,
    parenttype: Option<&str>,
) -> FrappeResult<()> {
    let mut values = IndexMap::new();
    values.insert("parent".to_owned(), Value::from(parent));
    values.insert(
        "parenttype".to_owned(),
        Value::from(parenttype.filter(|p| !p.is_empty()).unwrap_or("__default")),
    );
    values.insert("parentfield".to_owned(), Value::from("system_defaults"));
    values.insert("defkey".to_owned(), Value::from(key));
    values.insert("defvalue".to_owned(), value.clone());
    let mut d = crate::DocState::from_values(ctx, "DefaultValue", values).await?;
    d.flags.ignore_permissions = true;
    Box::pin(crate::lifecycle::insert(ctx, &mut d)).await?;
    // The rest of the request reads the new default in its own transaction (the detached defaults cache connection
    // does not see it yet).
    karat_perm::cache::bypass(ctx);
    repeat_clear(ctx, parent);
    clear_cache_for(ctx, Some(parent)).await
}

/// `set_default(key, value, parent, parenttype="__default")`: the row `(defkey, parent)` is read `FOR UPDATE`;
/// equal to `cstr(value)` -> nothing; exists -> deleted; `value` None without a row -> return; `value` not None ->
/// [`add_default`], otherwise `_clear_cache(parent)`; then `clear_defaults_cache(parent)` when `parent` is truthy.
pub async fn set_default(
    ctx: &mut Ctx,
    key: &str,
    value: &Value,
    parent: &str,
    parenttype: Option<&str>,
) -> FrappeResult<()> {
    let current = karat_db::sql(
        &mut ctx.db,
        "SELECT `defvalue` FROM `tabDefaultValue` WHERE `defkey` = ? AND `parent` = ? FOR UPDATE",
        &[Value::from(key), Value::from(parent)],
    )
    .await?;
    if let Some(row) = current.first() {
        let cur = row.get("defvalue").cloned().unwrap_or(Value::Null);
        if pyval::py_eq(&cur, &Value::Str(pyval::cstr(value))) {
            return Ok(());
        }
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabDefaultValue` WHERE `defkey` = ? AND `parent` = ?",
            &[Value::from(key), Value::from(parent)],
        )
        .await?;
        karat_perm::cache::bypass(ctx);
    } else if value.is_null() {
        return Ok(());
    }
    if value.is_null() {
        repeat_clear(ctx, parent);
        clear_cache_for(ctx, Some(parent)).await?;
    } else {
        add_default(
            ctx,
            key,
            value,
            parent,
            Some(parenttype.unwrap_or("__default")),
        )
        .await?;
    }
    if !parent.is_empty() {
        clear_defaults_cache(ctx, Some(parent)).await?;
    }
    Ok(())
}

/// Arguments of `clear_default(key=None, value=None, parent=None, name=None, parenttype=None)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClearDefault<'a> {
    pub key: Option<&'a str>,
    pub value: Option<&'a str>,
    pub parent: Option<&'a str>,
    pub name: Option<&'a str>,
    pub parenttype: Option<&'a str>,
}

/// `clear_default(...)`: filter on `name` only, or a combination of the truthy
/// `defkey`/`defvalue`/`parent`/`parenttype`; the defaults cache of `parent` (or `__default` and `__global`) is
/// dropped; no filter -> `Exception("[clear_default] No key specified.")`; `DELETE`; then `_clear_cache(parent)`.
pub async fn clear_default(ctx: &mut Ctx, a: ClearDefault<'_>) -> FrappeResult<()> {
    let truthy = |v: Option<&str>| v.filter(|s| !s.is_empty()).map(str::to_owned);
    let mut filters: Vec<(&str, String)> = Vec::new();
    if let Some(n) = truthy(a.name) {
        filters.push(("name", n));
    } else {
        for (col, v) in [
            ("defkey", a.key),
            ("defvalue", a.value),
            ("parent", a.parent),
            ("parenttype", a.parenttype),
        ] {
            if let Some(v) = truthy(v) {
                filters.push((col, v));
            }
        }
    }
    let parent = truthy(a.parent);
    match parent.as_deref() {
        Some(p) => clear_defaults_cache(ctx, Some(p)).await?,
        None => {
            ctx.site
                .cache
                .delete(&["defaults::__default", "defaults::__global"])
                .await?;
        }
    }
    if filters.is_empty() {
        return Err(FrappeError::new(
            ExcType::Exception,
            "[clear_default] No key specified.",
        ));
    }
    let cond: Vec<String> = filters.iter().map(|(c, _)| format!("`{c}` = ?")).collect();
    let sql = format!("DELETE FROM `tabDefaultValue` WHERE {}", cond.join(" AND "));
    let params: Vec<Value> = filters.into_iter().map(|(_, v)| Value::Str(v)).collect();
    karat_db::execute(&mut ctx.db, &sql, &params).await?;
    karat_perm::cache::bypass(ctx);
    repeat_clear(ctx, parent.as_deref().unwrap_or_default());
    clear_cache_for(ctx, parent.as_deref()).await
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

    /// `create_new.py:get_user_default_value`: the User Permission `default_doc` wins unless
    /// `ignore_user_permissions`; the user's default is used only when it is in `allowed_records`.
    #[test]
    fn user_default_from_user_permission() {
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
        // ignore_user_permissions: the user's default is still checked but without a restriction.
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
        // A user default outside the User Permissions is dropped.
        defaults.insert("simple".into(), json!("seed-2"));
        assert_eq!(
            get_user_default_value(&df, &defaults, &entries, &allowed, None),
            None
        );
        // A Link to User never uses User Permission.
        let user = link("User", &[]);
        assert_eq!(
            get_user_default_value(&user, &defaults, &entries, &allowed, Some("x".into())),
            None
        );
    }

    /// Test Ctx on a private DB (`KARAT_TEST_SITES`, snapshot v3) with session user `user`; `None` when the env is not
    /// set.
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

    /// L1d-04, L1d-21, L1d-22: `frappe.db.get_value(ref_doctype, value, fieldname)` of a `:DocType` default uses the
    /// dispatch of `database.py:get_values`/`query.py:Engine.apply_filters` (reference values from the oracle console,
    /// snapshot v3, rollback): a Single is `cast` (`max_items` 25 int, `phone` NULL -> ""), bool -> `name = 0`
    /// (`ORDER BY creation DESC`: `kt-simple-seed-3` qty 3), float -> ValueError, an operator list -> fieldname
    /// validation, the name of a DocType that is not Single -> None.
    #[tokio::test]
    async fn db_get_value_type_dispatch() {
        use serde_json::json;
        let Some(mut ctx) = db_ctx("Administrator").await else {
            return;
        };
        let v = db_get_value(&mut ctx, "KT Single", &Value::Null, "max_items")
            .await
            .unwrap();
        assert_eq!(v, Some(Value::Int(25)));
        let v = db_get_value(&mut ctx, "KT Single", &Value::from("KT Single"), "rate")
            .await
            .unwrap();
        assert_eq!(v, Some(Value::Float(1234.5)));
        let v = db_get_value(&mut ctx, "Contact Us Settings", &Value::Null, "phone")
            .await
            .unwrap();
        assert_eq!(v, Some(Value::from("")));
        let v = db_get_value(&mut ctx, "KT Simple", &Value::Json(json!(false)), "qty")
            .await
            .unwrap();
        assert_eq!(v, Some(Value::Int(3)));
        let v = db_get_value(&mut ctx, "KT Simple", &Value::from("KT Simple"), "qty")
            .await
            .unwrap();
        assert_eq!(v, None);
        let e = db_get_value(&mut ctx, "KT Simple", &Value::Float(1.5), "qty")
            .await
            .unwrap_err();
        assert_eq!(e.exc, karat_core::ExcType::ValueError);
        assert_eq!(e.message, "Unsupported filters type: float");
        // Review finding L1d-42: date/datetime/timedelta from a parent column is also `ValueError`, not looked up as
        // text.
        let cases = [
            (Value::Time(time::Duration::hours(1)), "timedelta"),
            (Value::Time(time::Duration::ZERO), "timedelta"),
            (Value::Date(time::macros::date!(2026 - 12 - 01)), "date"),
            (
                Value::Datetime(time::macros::datetime!(2026-12-01 10:00)),
                "datetime",
            ),
        ];
        for (v, ty) in cases {
            let e = db_get_value(&mut ctx, "KT Simple", &v, "qty")
                .await
                .unwrap_err();
            assert_eq!(e.exc, karat_core::ExcType::ValueError);
            assert_eq!(e.message, format!("Unsupported filters type: {ty}"));
        }
        let e = db_get_value(
            &mut ctx,
            "KT Simple",
            &Value::Json(json!(["kt-simple-seed-3", "=", "x"])),
            "qty",
        )
        .await
        .unwrap_err();
        assert_eq!(e.exc, karat_core::ExcType::ValidationError);
        assert!(
            e.message
                .starts_with("Invalid characters in fieldname: kt-simple-seed-3"),
            "{}",
            e.message
        );
    }

    fn text(t: &IndexMap<String, Value>, key: &str) -> Option<String> {
        t.get(key).filter(|v| !v.is_null()).map(pyval::cstr)
    }

    /// `Document._set_defaults()` of child rows (`frappe.new_doc(df.options, parent_doc=self, parentfield=...)`): the
    /// `:KT Simple` default of KT Validate Row.qty is read from `parent_doc.kt_simple`, not `frappe.db.get_default`.
    /// Reference values from the oracle console (snapshot v3, user_perm, rollback): parent `kt_simple` =
    /// `kt-simple-seed-1` -> qty 1 and `parent` = the parent's name; `kt-m2-002` -> qty 0 and `simple` = `kt-m2-002`
    /// (User Permission `is_default`); `None`, `""`, or a name that does not exist -> qty None; without `parent_doc` ->
    /// `frappe.db.get_default("kt_simple")` = `kt-simple-seed-2` -> qty 2, `parenttype` None. The KT Validate parent
    /// template uses `kt-m2-002` (user default).
    #[tokio::test]
    async fn child_template_from_parent_doc() {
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

        // Without parent_doc (`reset_values_if_no_permlevel_access` for a new row):
        // `frappe.db.get_default("kt_simple")`.
        let row = new_doc_template(&mut ctx, &row_meta).await.unwrap();
        assert_eq!(row.get("qty"), Some(&Value::Int(2)));
        assert!(row.get("parenttype").is_none_or(Value::is_null));
    }

    /// K-M5-44 (P1 handoff-s16): `create_new.py:make_new_doc` 44-45 checks `doc.meta` on the `frappe._dict` returned by
    /// `get_valid_dict` (always None), so `__unsaved: 1` is set for all DocTypes, Single too. A Single without
    /// `tabSingles` rows (Customize Form in the snapshot) is loaded through `load_from_db` ->
    /// `frappe.new_doc(as_dict=True)`: `__unsaved` comes along, `__islocal` is dropped, name = DocType. A Single that
    /// has rows (KT Single) does not use the template.
    #[tokio::test]
    async fn single_template_with_unsaved() {
        let Some(mut ctx) = db_ctx("Administrator").await else {
            return;
        };
        for dt in ["KT Single", "KT Simple", "Customize Form"] {
            let meta = karat_meta::get_meta(&mut ctx, dt).await.unwrap();
            let t = new_doc_template(&mut ctx, &meta).await.unwrap();
            assert_eq!(t.get("__unsaved"), Some(&Value::Int(1)), "{dt}");
            assert_eq!(t.get("__islocal"), Some(&Value::Int(1)), "{dt}");
        }
        let cf = crate::load::get_doc(&mut ctx, "Customize Form", "Customize Form", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cf.doc.get("__unsaved"), Some(&Value::Int(1)));
        assert!(cf.doc.get("__islocal").is_none());
        assert_eq!(
            text(&cf.doc.fields, "name").as_deref(),
            Some("Customize Form")
        );
        let single = crate::load::get_doc(&mut ctx, "KT Single", "KT Single", false)
            .await
            .unwrap()
            .unwrap();
        assert!(single.doc.get("__unsaved").is_none());
    }

    /// `validate_value_via_user_permissions`: without a User Permission or with empty `allowed_records` always valid; a
    /// list value is never in `allowed_records`.
    #[test]
    fn value_validation_via_user_permission() {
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
