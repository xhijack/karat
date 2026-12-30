//! User Permission (FR-PERM-3, docs/m2/perm.md 2.6): `user_permission.py:get_user_permissions`,
//! `permissions.py:has_user_permission`, `get_allowed_docs_for_doctype`, `filter_allowed_docs_for_doctype`, and
//! the User Permission defaults `defaults.py:get_user_default`, `get_user_permission_default`,
//! `not_in_user_permission`, `is_a_user_permission_key`.
//!
//! Upstream never reads `apply_to_all_doctypes` (SPEC erratum FR-PERM-3, gaps G8): the scope of an entry is
//! determined only by `applicable_for` (empty = all DocTypes).

use crate::{ADMINISTRATOR, cache, check, sql};
use indexmap::IndexMap;
use karat_core::limits::USER_PERMISSION_ENTRIES;
use karat_core::meta::value_truthy;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use sea_query::{Alias, Expr, ExprTrait, Order, Query};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Value of `is_default`/`hide_descendants`: an int from the DB for an original entry, the bool `False` for a nested
/// set descendant (perm.md pitfall 13; visible in the boot JSON and in `get_current_user_permissions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyNum {
    Int(i64),
    Bool(bool),
}

impl PyNum {
    pub fn truthy(self) -> bool {
        match self {
            PyNum::Int(i) => i != 0,
            PyNum::Bool(b) => b,
        }
    }

    fn to_json(self) -> Json {
        match self {
            PyNum::Int(i) => Json::from(i),
            PyNum::Bool(b) => Json::Bool(b),
        }
    }
}

/// One entry `frappe._dict({"doc", "applicable_for", "is_default", "hide_descendants"})`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpEntry {
    pub doc: Option<String>,
    pub applicable_for: Option<String>,
    pub is_default: PyNum,
    pub hide_descendants: PyNum,
}

impl UpEntry {
    /// `not doc.get("applicable_for")`.
    fn applies_to_all(&self) -> bool {
        self.applicable_for.as_deref().is_none_or(str::is_empty)
    }
}

/// `get_user_permissions(user)`: restricted DocType -> entries (order `creation DESC`, nested set descendants
/// right after the entry they come from).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserPerms(pub IndexMap<String, Vec<UpEntry>>);

impl UserPerms {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `user_permissions.get(doctype, [])`.
    pub fn get(&self, doctype: &str) -> &[UpEntry] {
        self.0.get(doctype).map_or(&[], Vec::as_slice)
    }

    pub fn contains(&self, doctype: &str) -> bool {
        self.0.contains_key(doctype)
    }

    /// Inverse of [`UserPerms::to_json`] (contents of Redis `user_permissions`); any other shape counts as a miss.
    pub fn from_json(j: &Json) -> Option<Self> {
        fn opt_text(v: Option<&Json>) -> Option<Option<String>> {
            match v {
                None | Some(Json::Null) => Some(None),
                Some(Json::String(s)) => Some(Some(s.clone())),
                _ => None,
            }
        }
        fn py_num(v: Option<&Json>) -> Option<PyNum> {
            match v {
                Some(Json::Bool(b)) => Some(PyNum::Bool(*b)),
                Some(Json::Number(n)) => n.as_i64().map(PyNum::Int),
                _ => None,
            }
        }
        let Json::Object(map) = j else {
            return None;
        };
        let mut out = IndexMap::new();
        for (dt, list) in map {
            let Json::Array(items) = list else {
                return None;
            };
            let mut entries = Vec::with_capacity(items.len());
            for item in items {
                let Json::Object(e) = item else {
                    return None;
                };
                entries.push(UpEntry {
                    doc: opt_text(e.get("doc"))?,
                    applicable_for: opt_text(e.get("applicable_for"))?,
                    is_default: py_num(e.get("is_default"))?,
                    hide_descendants: py_num(e.get("hide_descendants"))?,
                });
            }
            out.insert(dt.clone(), entries);
        }
        Some(Self(out))
    }

    /// JSON form (`frappe.as_json`): boot `user.user_permissions`, `get_current_user_permissions`.
    pub fn to_json(&self) -> Json {
        Json::Object(
            self.0
                .iter()
                .map(|(dt, entries)| {
                    let list = entries
                        .iter()
                        .map(|e| {
                            let mut m = Map::new();
                            m.insert("doc".into(), e.doc.clone().map_or(Json::Null, Json::String));
                            m.insert(
                                "applicable_for".into(),
                                e.applicable_for.clone().map_or(Json::Null, Json::String),
                            );
                            m.insert("is_default".into(), e.is_default.to_json());
                            m.insert("hide_descendants".into(), e.hide_descendants.to_json());
                            Json::Object(m)
                        })
                        .collect();
                    (dt.clone(), Json::Array(list))
                })
                .collect(),
        )
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(other) => Some(sql::py_str(other)),
    }
}

fn num(v: Option<&Value>) -> PyNum {
    PyNum::Int(karat_core::meta::value_cint(v))
}

/// `user_permission.py:get_user_permissions(user)`. Empty, Administrator, and Guest: `{}` without a query. A nested set
/// DocType (`lft`/`rgt`) adds the descendants of `for_value` (order `lft DESC`) unless `hide_descendants`. Cache: per
/// request and then the Redis hash `user_permissions`, field `user`, as upstream (M3-D14); a miss is read through a
/// detached connection (M3-D5), including the nested set descendants.
pub async fn get_user_permissions(ctx: &mut Ctx, user: &str) -> FrappeResult<Arc<UserPerms>> {
    if user.is_empty() || user == ADMINISTRATOR || user == "Guest" {
        return Ok(Arc::new(UserPerms::default()));
    }
    if let Some(up) = cache::read(ctx, |c| c.user_perms.get(user).cloned()) {
        return Ok(up);
    }
    if let Some(up) = cache::shared_hget(ctx, "user_permissions", user)
        .await
        .and_then(|j| UserPerms::from_json(&j))
    {
        let up = Arc::new(up);
        let (key, value) = (user.to_owned(), up.clone());
        cache::write(ctx, |c| {
            c.user_perms.insert(key, value);
        });
        return Ok(up);
    }
    let rows = load_rows(ctx, user).await?;
    let mut up = build(ctx, &rows).await?;
    cache::shared_hset(ctx, "user_permissions", user, &up.to_json()).await;
    // K-M5-31/K-M5-35 (user/role cache race, G2D-1 pattern; [`cache::needs_recheck`]): the User Permission rows are
    // read again after the HSET; when they changed, the field is dropped and this request uses the result of the second
    // read.
    if cache::needs_recheck(ctx)
        && let Some(again) = recheck_rows(ctx, user, &rows).await?
    {
        up = build(ctx, &again).await?;
    }
    let up = Arc::new(up);
    let key = user.to_owned();
    let value = up.clone();
    cache::write(ctx, |c| {
        c.user_perms.insert(key, value);
    });
    Ok(up)
}

/// `User Permission` rows of the user (`frappe.get_all("User Permission", fields=[...], filters=dict(user=user))`,
/// default order), through a detached connection except with [`cache::bypass`].
async fn load_rows(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<karat_db::Row>> {
    let order = sql::default_order(ctx, "User Permission").await?;
    let mut stmt = Query::select()
        .columns([
            "allow",
            "for_value",
            "applicable_for",
            "is_default",
            "hide_descendants",
        ])
        .from(Alias::new("tabUser Permission"))
        .and_where(Expr::col("user").eq(user))
        .to_owned();
    sql::order_by(&mut stmt, order);
    sql::config_select(ctx, &stmt).await
}

/// Recheck after the HSET ([`cache::needs_recheck`]): read the rows again; when they differ from `rows`, the user's
/// `user_permissions` field is dropped and the new rows are returned.
async fn recheck_rows(
    ctx: &mut Ctx,
    user: &str,
    rows: &[karat_db::Row],
) -> FrappeResult<Option<Vec<karat_db::Row>>> {
    let again = load_rows(ctx, user).await?;
    if again.as_slice() == rows {
        return Ok(None);
    }
    cache::shared_hdel(ctx, "user_permissions", user).await;
    Ok(Some(again))
}

/// Loop body of `get_user_permissions` over the [`load_rows`] rows: entries per `allow`, plus nested set descendants.
/// At most [`USER_PERMISSION_ENTRIES`] descendant entries.
async fn build(ctx: &mut Ctx, rows: &[karat_db::Row]) -> FrappeResult<UserPerms> {
    let mut out: IndexMap<String, Vec<UpEntry>> = IndexMap::new();
    let mut left = USER_PERMISSION_ENTRIES;
    for r in rows {
        let Some(allow) = text(r.get("allow")) else {
            continue;
        };
        let applicable_for = text(r.get("applicable_for"));
        let for_value = text(r.get("for_value"));
        let hide = num(r.get("hide_descendants"));
        out.entry(allow.clone()).or_default().push(UpEntry {
            doc: for_value.clone(),
            applicable_for: applicable_for.clone(),
            is_default: num(r.get("is_default")),
            hide_descendants: hide,
        });
        // `frappe.db.exists("DocType", perm.allow, cache=True)`
        if !sql::config_exists(ctx, "DocType", &allow).await? {
            continue;
        }
        let meta = karat_meta::get_meta(ctx, &allow).await?;
        if meta.is_nested_set() && !hide.truthy() {
            let descendants = match &for_value {
                Some(v) => get_descendants(ctx, &allow, v, left).await?,
                None => Vec::new(),
            };
            left = left.checked_sub(descendants.len()).ok_or_else(|| {
                FrappeError::throw(
                    ExcType::ValidationError,
                    format!(
                        "User Permissions expand to more than {USER_PERMISSION_ENTRIES} documents. \
                         Please enable Hide Descendants or remove overlapping User Permissions."
                    ),
                )
            })?;
            for d in descendants {
                out.entry(allow.clone()).or_default().push(UpEntry {
                    doc: Some(d),
                    applicable_for: applicable_for.clone(),
                    is_default: PyNum::Bool(false),
                    hide_descendants: PyNum::Bool(false),
                });
            }
        }
    }
    Ok(UserPerms(out))
}

/// `database.py:get_descendants` -> `nestedset.py:get_descendants_of(doctype, name, order_by="lft desc",
/// ignore_permissions=True)`. No such document or empty `lft`/`rgt`: `[]` (upstream swallows the exception). Reads
/// at most `max + 1` names, enough to recognise an excess.
async fn get_descendants(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    max: usize,
) -> FrappeResult<Vec<String>> {
    let stmt = Query::select()
        .columns(["lft", "rgt"])
        .from(sql::table(doctype))
        .and_where(Expr::col("name").eq(name))
        .order_by("creation", Order::Desc)
        .limit(1)
        .to_owned();
    let rows = sql::config_select(ctx, &stmt).await?;
    let Some(row) = rows.first() else {
        return Ok(Vec::new());
    };
    let (Some(lft), Some(rgt)) = (as_int(row.get("lft")), as_int(row.get("rgt"))) else {
        return Ok(Vec::new());
    };
    if rgt - lft <= 1 {
        return Ok(Vec::new());
    }
    let stmt = Query::select()
        .column("name")
        .from(sql::table(doctype))
        .and_where(Expr::col("lft").gt(lft))
        .and_where(Expr::col("rgt").lt(rgt))
        .order_by("lft", Order::Desc)
        .limit(max as u64 + 1)
        .to_owned();
    sql::config_pluck_stmt(ctx, &stmt).await
}

fn as_int(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Int(i)) => Some(*i),
        Some(Value::Float(f)) if f.is_finite() => Some(*f as i64),
        _ => None,
    }
}

/// `permissions.py:filter_allowed_docs_for_doctype(user_permissions, doctype, with_default_doc=True)`: `doc` of the
/// entries whose `applicable_for` is empty or equals `doctype`; default = the last entry that passes and has
/// `is_default`, or the entry itself when the original list has only one.
pub fn filter_allowed_docs_for_doctype(
    entries: &[UpEntry],
    doctype: &str,
) -> (Vec<Option<String>>, Option<String>) {
    let mut allowed = Vec::new();
    let mut default_doc = None;
    for e in entries {
        if e.applies_to_all() || e.applicable_for.as_deref() == Some(doctype) {
            allowed.push(e.doc.clone());
            if e.is_default.truthy() || entries.len() == 1 {
                default_doc = e.doc.clone();
            }
        }
    }
    (allowed, default_doc)
}

/// `permissions.py:get_allowed_docs_for_doctype(user_permissions, doctype)`.
pub fn get_allowed_docs_for_doctype(entries: &[UpEntry], doctype: &str) -> Vec<Option<String>> {
    entries
        .iter()
        .filter(|e| e.applies_to_all() || e.applicable_for.as_deref() == Some(doctype))
        .map(|e| e.doc.clone())
        .collect()
}

/// `str(value) in allowed_docs`.
fn allowed_contains(allowed: &[Option<String>], value: &str) -> bool {
    allowed.iter().any(|d| d.as_deref() == Some(value))
}

/// `permissions.py:has_user_permission(doc, user, ptype)`. `children` = child rows of the document
/// (`doc.get_all_children(include_computed=True)`), loaded by the caller; step 2 only runs when the user has
/// User Permissions. The rejection log goes through `push_perm_check_log`.
pub(crate) async fn has_user_permission(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    children: &[Document],
    user: &str,
    ptype: Option<&str>,
    lazy: bool,
) -> FrappeResult<bool> {
    let up = get_user_permissions(ctx, user).await?;
    if up.is_empty() {
        return Ok(true);
    }
    let doctype = doc.doctype.as_str();
    let docname = doc.get("name").filter(|v| !v.is_null()).map(sql::py_str);
    let mut strict =
        !meta.issingle() && ctx.system_settings.truthy("apply_strict_user_permissions");
    if strict
        && value_truthy(doc.get("__islocal"))
        && matches!(ptype, Some("read" | "write"))
        && match &docname {
            None => true,
            Some(n) => n.is_empty() || !sql::exists(ctx, doctype, n).await?,
        }
    {
        strict = false;
    }

    // Step 1: the document itself.
    if up.contains(doctype) {
        let entries = up.get(doctype);
        let allowed = get_allowed_docs_for_doctype(entries, doctype);
        if !allowed.is_empty() {
            let not_permitted = if meta.truthy("is_tree") && ptype == Some("create") {
                // `doc.nsm_parent_field` only exists on the class `NestedSet`, that is for custom DocTypes. Other tree
                // DocTypes in Karat use an ordinary class (oracle: AttributeError for KT Tree, `Lazy` for the result of
                // `get_lazy_doc`).
                let parent_field = meta.get_str("nsm_parent_field").unwrap_or_default();
                if !meta.custom() || parent_field.is_empty() {
                    let class = format!(
                        "{}{}",
                        if lazy { "Lazy" } else { "" },
                        doctype.replace([' ', '-'], "")
                    );
                    return Err(karat_core::FrappeError::new(
                        karat_core::ExcType::AttributeError,
                        format!("'{class}' object has no attribute 'nsm_parent_field'"),
                    ));
                }
                match doc.get(parent_field).filter(|v| value_truthy(Some(v))) {
                    Some(parent) => {
                        let parent = sql::py_str(parent);
                        !under_allowed(ctx, doctype, &parent, entries, &allowed).await?
                    }
                    None => true,
                }
            } else {
                match &docname {
                    None => true,
                    Some(n) => n.is_empty() || !allowed_contains(&allowed, n),
                }
            };
            if not_permitted {
                cache::push_log(
                    ctx,
                    format!(
                        "Not allowed for {doctype}: {}",
                        docname.as_deref().unwrap_or("None")
                    ),
                );
                return Ok(false);
            }
        }
    }

    // Step 2: all Link fields of the document and its child rows.
    if !check_link_fields(ctx, &up, doc, doctype, strict).await? {
        return Ok(false);
    }
    for child in children {
        if !check_link_fields(ctx, &up, child, doctype, strict).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A new node below `parent` is permitted when `parent` or one of its ancestors is permitted without `hide_descendants`
/// (`permissions.py` 394-400, `_get_parent_and_ancestors`).
async fn under_allowed(
    ctx: &mut Ctx,
    doctype: &str,
    parent: &str,
    entries: &[UpEntry],
    allowed: &[Option<String>],
) -> FrappeResult<bool> {
    // `{d.doc: d.hide_descendants for d in doctype_up}`: the last entry wins.
    let shows = |name: &str| {
        let last = entries.iter().rfind(|e| e.doc.as_deref() == Some(name));
        allowed_contains(allowed, name) && last.is_some_and(|e| !e.hide_descendants.truthy())
    };
    if shows(parent) {
        return Ok(true);
    }
    // `nestedset.py:get_ancestors_of`: `lft` and `rgt` of the parent first; a parent that does not exist fails here,
    // before the Link check.
    let stmt = Query::select()
        .columns(["lft", "rgt"])
        .from(sql::table(doctype))
        .and_where(Expr::col("name").eq(parent))
        .limit(1)
        .to_owned();
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    let Some(row) = rows.first() else {
        let msg = "cannot unpack non-iterable NoneType object";
        return Err(FrappeError::new(ExcType::TypeError, msg));
    };
    let (Some(lft), Some(rgt)) = (as_int(row.get("lft")), as_int(row.get("rgt"))) else {
        return Ok(false);
    };
    let stmt = Query::select()
        .column("name")
        .from(sql::table(doctype))
        .and_where(Expr::col("lft").lt(lft))
        .and_where(Expr::col("rgt").gt(rgt))
        .to_owned();
    let ancestors = sql::pluck_stmt(ctx, &stmt).await?;
    Ok(ancestors.iter().any(|name| shows(name)))
}

/// `check_user_permission_on_link_fields(d)` inside `has_user_permission`. `doctype` = DocType of the main document
/// (used for `applicable_for`, also for child rows; perm.md pitfall 22).
async fn check_link_fields(
    ctx: &mut Ctx,
    up: &UserPerms,
    d: &Document,
    doctype: &str,
    strict: bool,
) -> FrappeResult<bool> {
    let meta = karat_meta::get_meta(ctx, &d.doctype).await?;
    for field in meta.link_fields() {
        if field.truthy("ignore_user_permissions") {
            continue;
        }
        let fieldname = field.fieldname().unwrap_or_default();
        let value = d.get(fieldname);
        if !value_truthy(value) && !strict {
            continue;
        }
        let options = field.options().unwrap_or_default();
        if !up.contains(options) {
            continue;
        }
        let allowed = get_allowed_docs_for_doctype(up.get(options), doctype);
        let shown = value.map_or_else(|| "None".to_owned(), sql::py_str);
        if !allowed.is_empty() && !allowed_contains(&allowed, &shown) {
            let label = field
                .get_str("label")
                .filter(|l| !l.is_empty())
                .unwrap_or(fieldname)
                .to_owned();
            let value_text = if value_truthy(value) {
                shown.clone()
            } else {
                "empty".to_owned()
            };
            let msg = if value_truthy(d.get("parentfield")) {
                let idx = d.get("idx").map_or_else(|| "None".to_owned(), sql::py_str);
                format!(
                    "You are not allowed to access this {} record because it is linked to {options} '{value_text}' \
                     in row {idx}, field {label}",
                    meta.name
                )
            } else {
                format!(
                    "You are not allowed to access this {} record because it is linked to {options} '{value_text}' \
                     in field {label}",
                    meta.name
                )
            };
            cache::push_log(ctx, msg);
            return Ok(false);
        }
    }
    Ok(true)
}

/// `defaults.py:is_a_user_permission_key(key)`: without `:` and different from `frappe.scrub(key)`.
pub fn is_a_user_permission_key(key: &str) -> bool {
    !key.contains(':') && key != scrub(key)
}

/// `frappe.scrub(txt)`.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `frappe.unscrub(txt)`: `_`/`-` become spaces and then `str.title()` (perm.md pitfall 12: `KT Simple` becomes
/// `Kt Simple`).
pub fn unscrub(txt: &str) -> String {
    py_title(&txt.replace(['_', '-'], " "))
}

/// Python `str.title()`: the first letter of every word (word boundary = a non-letter character) is upper case, the
/// rest lower.
fn py_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_cased = false;
    for c in s.chars() {
        if c.is_alphabetic() {
            if prev_cased {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            prev_cased = true;
        } else {
            out.push(c);
            prev_cased = false;
        }
    }
    out
}

/// `defaults.py:not_in_user_permission(key, value, user)`: True when there is a User Permission for
/// `frappe.unscrub(key)` and `value` is not in it.
pub async fn not_in_user_permission(
    ctx: &mut Ctx,
    key: &str,
    value: &Json,
    user: &str,
) -> FrappeResult<bool> {
    let up = get_user_permissions(ctx, user).await?;
    let entries = up.get(&unscrub(key));
    for e in entries {
        let doc = e.doc.clone().map_or(Json::Null, Json::String);
        if &doc == value {
            return Ok(false);
        }
    }
    Ok(!entries.is_empty())
}

/// `defaults.py:get_user_permission_default(key, defaults)`: uses the User Permissions of the **session user** (not the
/// `user` argument of the `get_user_default` caller).
async fn get_user_permission_default(
    ctx: &mut Ctx,
    key: &str,
    defaults: &Map<String, Json>,
) -> FrappeResult<String> {
    let session = ctx.user.clone();
    let up = get_user_permissions(ctx, &session).await?;
    let mut user_default = String::new();
    let entries = up.get(key);
    if !entries.is_empty() {
        for e in entries {
            if let Some(doc) = &e.doc
                && defaults.get(key) == Some(&Json::String(doc.clone()))
            {
                user_default = doc.clone();
            }
        }
        for e in entries {
            if e.is_default.truthy() {
                user_default = e.doc.clone().unwrap_or_default();
                break;
            }
        }
    }
    Ok(user_default)
}

fn json_truthy(v: Option<&Json>) -> bool {
    v.is_some_and(karat_core::pystr::truthy)
}

/// `defaults.py:get_user_default(key, user)`. `user_defaults` = `frappe.defaults.get_defaults(user)` (global +
/// user, provided by the caller). `Ok(None)` = Python `None`.
pub async fn get_user_default(
    ctx: &mut Ctx,
    key: &str,
    user: &str,
    user_defaults: &Map<String, Json>,
) -> FrappeResult<Option<Json>> {
    let mut d = user_defaults.get(key).cloned();
    if is_a_user_permission_key(key) {
        match &d {
            Some(Json::Array(items)) if items.len() == 1 => d = Some(items[0].clone()),
            _ => {
                d = user_defaults.get(&scrub(key)).cloned();
                let up_default = get_user_permission_default(ctx, key, user_defaults).await?;
                if !json_truthy(d.as_ref()) {
                    d = Some(Json::String(up_default));
                }
            }
        }
    }
    // `(isinstance(d, list | tuple) and d[0]) or d`
    let value = match &d {
        Some(Json::Array(items)) => match items.first() {
            Some(first) if karat_core::pystr::truthy(first) => Some(first.clone()),
            _ => d.clone(),
        },
        _ => d.clone(),
    };
    let probe = value.clone().unwrap_or(Json::Null);
    if not_in_user_permission(ctx, key, &probe, user).await? {
        return Ok(None);
    }
    Ok(value)
}

/// Reload the child rows of the document for step 2 (`get_all_children(include_computed=True)`), used by
/// [`check`] for a lazily loaded document.
pub(crate) async fn children_for(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    lazy: bool,
) -> FrappeResult<Vec<Document>> {
    if !lazy {
        return Ok(doc.children.values().flatten().cloned().collect());
    }
    check::load_children(ctx, doc, meta).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(doc: &str, applicable_for: Option<&str>, is_default: i64) -> UpEntry {
        UpEntry {
            doc: Some(doc.to_owned()),
            applicable_for: applicable_for.map(str::to_owned),
            is_default: PyNum::Int(is_default),
            hide_descendants: PyNum::Int(0),
        }
    }

    #[test]
    fn filter_allowed_and_default() {
        let entries = vec![
            e("kt-simple-seed-1", None, 0),
            e("kt-m2-002", None, 1),
            e("kt-simple-seed-3", Some("KT Parent"), 0),
        ];
        let (allowed, default) = filter_allowed_docs_for_doctype(&entries, "KT Simple");
        assert_eq!(
            allowed,
            vec![Some("kt-simple-seed-1".into()), Some("kt-m2-002".into())]
        );
        assert_eq!(default.as_deref(), Some("kt-m2-002"));
        let (allowed, _) = filter_allowed_docs_for_doctype(&entries, "KT Parent");
        assert_eq!(allowed.len(), 3);
        // A single entry becomes the default even when it is not `is_default`.
        let single = vec![e("a", Some("X"), 0)];
        assert_eq!(
            filter_allowed_docs_for_doctype(&single, "X").1.as_deref(),
            Some("a")
        );
        // Computed from the number of original entries, not from the entries that pass the filter.
        assert_eq!(
            filter_allowed_docs_for_doctype(&single, "Y"),
            (vec![], None)
        );
    }

    #[test]
    fn redis_json_round_trip() {
        let up = UserPerms(
            [
                (
                    "KT Simple".to_owned(),
                    vec![
                        e("kt-simple-seed-1", None, 0),
                        e("kt-simple-seed-3", Some("KT Parent"), 1),
                    ],
                ),
                (
                    "KT Tree".to_owned(),
                    vec![UpEntry {
                        doc: Some("tree-a-1".into()),
                        applicable_for: None,
                        is_default: PyNum::Bool(false),
                        hide_descendants: PyNum::Bool(true),
                    }],
                ),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(UserPerms::from_json(&up.to_json()), Some(up));
        assert_eq!(
            UserPerms::from_json(&Json::Object(Map::new())),
            Some(UserPerms::default())
        );
        // Broken Redis contents or another shape: a miss (computed again and overwritten).
        for bad in [
            serde_json::json!([]),
            serde_json::json!({"KT Simple": {}}),
            serde_json::json!({"KT Simple": [1]}),
            serde_json::json!({"KT Simple": [{"doc": 1, "is_default": 0, "hide_descendants": 0}]}),
            serde_json::json!({"KT Simple": [{"doc": "a", "is_default": "0", "hide_descendants": 0}]}),
        ] {
            assert_eq!(UserPerms::from_json(&bad), None, "{bad}");
        }
    }

    #[test]
    fn descendants_json_bool() {
        let up = UserPerms(
            [(
                "KT Tree".to_owned(),
                vec![
                    e("tree-a", None, 0),
                    UpEntry {
                        doc: Some("tree-a-1".into()),
                        applicable_for: None,
                        is_default: PyNum::Bool(false),
                        hide_descendants: PyNum::Bool(false),
                    },
                ],
            )]
            .into_iter()
            .collect(),
        );
        assert_eq!(
            up.to_json().to_string(),
            r#"{"KT Tree":[{"doc":"tree-a","applicable_for":null,"is_default":0,"hide_descendants":0},{"doc":"tree-a-1","applicable_for":null,"is_default":false,"hide_descendants":false}]}"#
        );
    }

    #[test]
    fn scrub_unscrub_python() {
        assert_eq!(scrub("KT Simple"), "kt_simple");
        assert_eq!(scrub("Sales-Order"), "sales_order");
        assert_eq!(unscrub("kt_simple"), "Kt Simple");
        assert_eq!(unscrub("KT Simple"), "Kt Simple");
        assert_eq!(unscrub("company"), "Company");
        assert_eq!(unscrub("a1b c"), "A1B C");
        assert!(is_a_user_permission_key("KT Simple"));
        assert!(is_a_user_permission_key("Company"));
        assert!(!is_a_user_permission_key("company"));
        assert!(!is_a_user_permission_key("x:KT Simple"));
    }

    /// K-M5-31/K-M5-35 on a private DB (`KARAT_TEST_SITES`): filler B loads User Permissions before A commits (a new
    /// row), then does the HSET after A's after-commit clearing; [`recheck_rows`] drops the field and gives the new
    /// rows. Control: without a change the field stays. The test user is random; its field is dropped at the end (rule
    /// A9, K-M5-9).
    #[tokio::test]
    async fn redis_user_permissions_content_rechecked_db() {
        use karat_core::{RequestHead, SystemClock};
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user(ADMINISTRATOR, Some("System User".into()));
        let tag = karat_core::random::generate_hash(8).unwrap();
        let user = format!("s17up{tag}@example.com");
        let p = [Value::from(user.as_str())];
        let cached = |ctx: &Ctx, user: String| {
            let cache = ctx.site.cache.clone();
            async move { cache.hget::<Json>("user_permissions", &user).await.unwrap() }
        };

        // B: load before A commits (no rows).
        cache::clear(&mut ctx);
        let first = load_rows(&mut ctx, &user).await.unwrap();
        assert!(first.is_empty());
        let up = build(&mut ctx, &first).await.unwrap();
        // A: new User Permission, commit, after-commit clearing.
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabUser Permission` (`name`, `user`, `allow`, `for_value`, `apply_to_all_doctypes`, \
             `creation`, `modified`) VALUES (?, ?, 'KT Simple', 'kt-simple-seed-1', 1, NOW(6), NOW(6))",
            &[Value::from(format!("s17up{tag}")), p[0].clone()],
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        ctx.site
            .cache
            .hdel("user_permissions", &[user.as_str()])
            .await
            .unwrap();
        // B: HSET of the old value (no restriction), then the recheck.
        cache::shared_hset(&ctx, "user_permissions", &user, &up.to_json()).await;
        assert_eq!(cached(&ctx, user.clone()).await, Some(up.to_json()));
        let again = recheck_rows(&mut ctx, &user, &first)
            .await
            .unwrap()
            .expect("changed row not detected");
        assert_eq!(again.len(), 1);
        assert_eq!(
            cached(&ctx, user.clone()).await,
            None,
            "stale value left behind in Redis"
        );
        let fresh = build(&mut ctx, &again).await.unwrap();
        assert_eq!(fresh.0.keys().collect::<Vec<_>>(), ["KT Simple"]);

        // Control and the whole path: miss -> fill -> field equals the result.
        assert!(
            recheck_rows(&mut ctx, &user, &again)
                .await
                .unwrap()
                .is_none()
        );
        cache::clear(&mut ctx);
        let up = get_user_permissions(&mut ctx, &user).await.unwrap();
        assert_eq!(cached(&ctx, user.clone()).await, Some(up.to_json()));

        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabUser Permission` WHERE `user` = ?",
            &p,
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        ctx.site
            .cache
            .hdel("user_permissions", &[user.as_str()])
            .await
            .unwrap();
    }

    /// Descendants collected repeatedly from rows on nested nodes all count: 447 rows on one chain
    /// (99,681 descendants) are served, 448 rows (100,128) are rejected.
    #[tokio::test]
    async fn nested_descendants_limited_db() {
        use karat_core::{RequestHead, SystemClock};
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user(ADMINISTRATOR, Some("System User".into()));
        // The test tree only exists in this transaction.
        cache::bypass(&mut ctx);
        let n = 448;
        let mut rows = Vec::new();
        for i in 0..n {
            let name = format!("k2-rantai-{i:03}");
            karat_db::execute(
                &mut ctx.db,
                "INSERT INTO `tabKT Tree` (`name`, `creation`, `modified`, `lft`, `rgt`) \
                 VALUES (?, NOW(6), NOW(6), ?, ?)",
                &[
                    Value::from(name.as_str()),
                    Value::Int(100_000 + i),
                    Value::Int(200_000 - i),
                ],
            )
            .await
            .unwrap();
            let row: karat_db::Row = [
                ("allow", Value::from("KT Tree")),
                ("for_value", Value::from(name)),
                ("applicable_for", Value::Null),
                ("is_default", Value::Int(0)),
                ("hide_descendants", Value::Int(0)),
            ]
            .map(|(k, v)| (k.to_owned(), v))
            .into_iter()
            .collect();
            rows.push(row);
        }
        let fits = build(&mut ctx, &rows[1..]).await.unwrap();
        assert_eq!(fits.0["KT Tree"].len(), 447 + 447 * 446 / 2);
        let err = build(&mut ctx, &rows).await.unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        assert!(err.message.contains("more than 100000 documents"));
        // `hide_descendants`: no descendants, no limit.
        for r in &mut rows {
            r.insert("hide_descendants".to_owned(), Value::Int(1));
        }
        assert_eq!(
            build(&mut ctx, &rows).await.unwrap().0["KT Tree"].len(),
            448
        );
    }
}
