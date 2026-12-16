//! User Permission (FR-PERM-3, docs/m2/perm.md 2.6): `user_permission.py:get_user_permissions`,
//! `permissions.py:has_user_permission`, `get_allowed_docs_for_doctype`, `filter_allowed_docs_for_doctype`, dan
//! default User Permission `defaults.py:get_user_default`, `get_user_permission_default`,
//! `not_in_user_permission`, `is_a_user_permission_key`.
//!
//! `apply_to_all_doctypes` tidak pernah dibaca upstream (errata SPEC FR-PERM-3, gaps G8): cakupan entri hanya
//! ditentukan `applicable_for` (kosong = semua DocType).

use crate::{ADMINISTRATOR, cache, check, sql};
use indexmap::IndexMap;
use karat_core::meta::value_truthy;
use karat_core::{Ctx, DocMeta, Document, FrappeResult, Value};
use sea_query::{Alias, Expr, ExprTrait, Order, Query};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Nilai `is_default`/`hide_descendants`: int dari DB untuk entri asli, bool `False` untuk turunan nested set
/// (perm.md jebakan 13; terlihat di JSON boot dan `get_current_user_permissions`).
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

/// Satu entri `frappe._dict({"doc", "applicable_for", "is_default", "hide_descendants"})`.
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

/// `get_user_permissions(user)`: DocType yang dibatasi -> entri (urutan `creation DESC`, turunan nested set
/// langsung sesudah entri asalnya).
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

    /// Kebalikan [`UserPerms::to_json`] (isi Redis `user_permissions`); bentuk lain dianggap miss.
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

    /// Bentuk JSON (`frappe.as_json`): boot `user.user_permissions`, `get_current_user_permissions`.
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

/// `user_permission.py:get_user_permissions(user)`. Kosong, Administrator, dan Guest: `{}` tanpa query. DocType
/// nested set (`lft`/`rgt`) menambahkan turunan `for_value` (urutan `lft DESC`) kecuali `hide_descendants`.
/// Cache: per request lalu Redis hash `user_permissions` field `user` seperti upstream (M3-D14); miss dibaca lewat
/// koneksi lepas (M3-D5), termasuk turunan nested set.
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
    // K-M5-31/K-M5-35 (race cache user/role, pola G2D-1; [`cache::needs_recheck`]): baris User Permission dibaca ulang
    // sesudah HSET; bila berubah, field dibuang dan request ini memakai hasil dari bacaan ulang.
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

/// Baris `User Permission` user (`frappe.get_all("User Permission", fields=[...], filters=dict(user=user))`, urutan
/// bawaan), lewat koneksi lepas kecuali [`cache::bypass`].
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

/// Pemeriksaan ulang sesudah HSET ([`cache::needs_recheck`]): baca ulang baris; bila berbeda dari `rows`, field
/// `user_permissions` user dibuang dan baris baru dikembalikan.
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

/// Badan loop `get_user_permissions` atas baris [`load_rows`]: entri per `allow`, ditambah turunan nested set.
async fn build(ctx: &mut Ctx, rows: &[karat_db::Row]) -> FrappeResult<UserPerms> {
    let mut out: IndexMap<String, Vec<UpEntry>> = IndexMap::new();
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
                Some(v) => get_descendants(ctx, &allow, v).await?,
                None => Vec::new(),
            };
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
/// ignore_permissions=True)`. Dokumen tidak ada atau `lft`/`rgt` kosong: `[]` (exception ditelan upstream).
async fn get_descendants(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Vec<String>> {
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

/// `permissions.py:filter_allowed_docs_for_doctype(user_permissions, doctype, with_default_doc=True)`: `doc` dari
/// entri yang `applicable_for` kosong atau sama dengan `doctype`; default = entri lolos terakhir yang
/// `is_default`, atau entri itu bila daftar asal hanya satu.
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

/// `permissions.py:has_user_permission(doc, user, ptype)`. `children` = baris child dokumen
/// (`doc.get_all_children(include_computed=True)`), dimuat pemanggil; langkah 2 hanya berjalan bila user punya
/// User Permission. Log penolakan lewat `push_perm_check_log`.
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

    // Langkah 1: dokumen itu sendiri.
    if up.contains(doctype) {
        let entries = up.get(doctype);
        let allowed = get_allowed_docs_for_doctype(entries, doctype);
        if !allowed.is_empty() {
            let not_permitted = if meta.truthy("is_tree") && ptype == Some("create") {
                // `doc.nsm_parent_field` hanya ada di controller `NestedSet` dengan `meta.nsm_parent_field`.
                // Karat belum punya controller NestedSet, jadi atributnya tidak ada (oracle: AttributeError untuk
                // controller biasa seperti KT Tree, `Lazy` untuk dokumen yang dimuat `get_lazy_doc`).
                let class = format!(
                    "{}{}",
                    if lazy { "Lazy" } else { "" },
                    doctype.replace([' ', '-'], "")
                );
                return Err(karat_core::FrappeError::new(
                    karat_core::ExcType::AttributeError,
                    format!("'{class}' object has no attribute 'nsm_parent_field'"),
                ));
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

    // Langkah 2: semua field Link dokumen dan baris child.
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

/// `check_user_permission_on_link_fields(d)` di dalam `has_user_permission`. `doctype` = DocType dokumen utama
/// (dipakai `applicable_for`, juga untuk baris child; perm.md jebakan 22).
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

/// `defaults.py:is_a_user_permission_key(key)`: tanpa `:` dan berbeda dari `frappe.scrub(key)`.
pub fn is_a_user_permission_key(key: &str) -> bool {
    !key.contains(':') && key != scrub(key)
}

/// `frappe.scrub(txt)`.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `frappe.unscrub(txt)`: `_`/`-` menjadi spasi lalu `str.title()` (perm.md jebakan 12: `KT Simple` menjadi
/// `Kt Simple`).
pub fn unscrub(txt: &str) -> String {
    py_title(&txt.replace(['_', '-'], " "))
}

/// `str.title()` Python: huruf pertama setiap kata (batas kata = karakter bukan huruf) kapital, sisanya kecil.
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

/// `defaults.py:not_in_user_permission(key, value, user)`: True bila ada User Permission untuk
/// `frappe.unscrub(key)` dan `value` tidak termasuk.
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

/// `defaults.py:get_user_permission_default(key, defaults)`: memakai User Permission **session user** (bukan argumen
/// `user` pemanggil `get_user_default`).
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
/// user, disediakan pemanggil). `Ok(None)` = `None` Python.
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

/// Muat ulang baris child dokumen untuk langkah 2 (`get_all_children(include_computed=True)`), dipakai
/// [`check`] untuk dokumen yang dimuat lazy.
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
    fn filter_allowed_dan_default() {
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
        // Entri tunggal menjadi default walau bukan `is_default`.
        let single = vec![e("a", Some("X"), 0)];
        assert_eq!(
            filter_allowed_docs_for_doctype(&single, "X").1.as_deref(),
            Some("a")
        );
        // Dihitung dari jumlah entri asal, bukan entri yang lolos saring.
        assert_eq!(
            filter_allowed_docs_for_doctype(&single, "Y"),
            (vec![], None)
        );
    }

    #[test]
    fn json_redis_bolak_balik() {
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
        // Isi Redis rusak atau bentuk lain: miss (dihitung ulang lalu ditimpa).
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
    fn json_turunan_bool() {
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

    /// K-M5-31/K-M5-35 atas DB pribadi (`KARAT_TEST_SITES`): pengisi B memuat User Permission sebelum commit A (baris
    /// baru), lalu HSET sesudah pembuangan sesudah-commit A; [`recheck_rows`] membuang field dan memberi baris baru.
    /// Kontrol: tanpa perubahan field tetap. User uji acak; field-nya dibuang di akhir (aturan A9, K-M5-9).
    #[tokio::test]
    async fn isi_redis_user_permissions_diperiksa_ulang_db() {
        use karat_core::{RequestHead, SystemClock};
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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

        // B: muat sebelum commit A (tanpa baris).
        cache::clear(&mut ctx);
        let first = load_rows(&mut ctx, &user).await.unwrap();
        assert!(first.is_empty());
        let up = build(&mut ctx, &first).await.unwrap();
        // A: User Permission baru, commit, pembuangan sesudah commit.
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
        // B: HSET nilai lama (tanpa batasan) lalu pemeriksaan ulang.
        cache::shared_hset(&ctx, "user_permissions", &user, &up.to_json()).await;
        assert_eq!(cached(&ctx, user.clone()).await, Some(up.to_json()));
        let again = recheck_rows(&mut ctx, &user, &first)
            .await
            .unwrap()
            .expect("baris berubah tidak terdeteksi");
        assert_eq!(again.len(), 1);
        assert_eq!(
            cached(&ctx, user.clone()).await,
            None,
            "nilai basi tertinggal di Redis"
        );
        let fresh = build(&mut ctx, &again).await.unwrap();
        assert_eq!(fresh.0.keys().collect::<Vec<_>>(), ["KT Simple"]);

        // Kontrol dan jalur utuh: miss -> isi -> field sama dengan hasil.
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
}
