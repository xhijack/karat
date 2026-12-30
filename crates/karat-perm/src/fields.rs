//! Field-level permissions (FR-PERM-2, docs/m2/perm.md 2.9): `Meta.get_permlevel_access`,
//! `Meta.get_permitted_fieldnames`, `model/__init__.py:get_permitted_fields`, `Engine._get_filterable_fields`,
//! `Engine.get_permission_type`, `Meta.get_masked_fields`, `model/utils/mask.py:mask_field_value`, and
//! `Document.apply_fieldlevel_read_permissions`/`mask_fields`.

use crate::{ADMINISTRATOR, cache, role, roles, share};
use karat_core::meta::permlevel_of;
use karat_core::model::{
    CHILD_TABLE_FIELDS, DEFAULT_FIELDS, META_DEFAULT_FIELDS, OPTIONAL_FIELDS, is_core_doctype,
};
use karat_core::{Ctx, DocMeta, Document, FrappeResult, MetaRow, Value};
use karat_db::query::plan::PlanType;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Parent meta for `get_permissions(parenttype)`: only when `meta` is a child table and `parenttype` is given.
async fn parent_meta(
    ctx: &mut Ctx,
    meta: &DocMeta,
    parenttype: Option<&str>,
) -> FrappeResult<Option<Arc<DocMeta>>> {
    match parenttype.filter(|p| !p.is_empty()) {
        Some(p) if meta.istable() => Ok(Some(karat_meta::get_meta(ctx, p).await?)),
        _ => Ok(None),
    }
}

/// `Meta.get_permlevel_access(permission_type, parenttype, user=user)`: unique permlevels (order of occurrence) from
/// the permission rows (of the parent for a child + `parenttype`) whose role `user` has and that grant `ptype`.
/// `if_owner` rows are included; NULL is kept.
pub async fn permlevel_access(
    ctx: &mut Ctx,
    meta: &DocMeta,
    ptype: &str,
    parenttype: Option<&str>,
    user: &str,
) -> FrappeResult<Vec<Option<i64>>> {
    let roles = roles::get_roles(ctx, user).await?;
    let parent = parent_meta(ctx, meta, parenttype).await?;
    Ok(meta.permlevel_access(ptype, &roles, parent.as_deref()))
}

/// `Engine.get_permission_type(doctype, parent_doctype)`: the parent's type when there is one, otherwise `select` when
/// the user only has select (`frappe.only_has_select_perm`).
pub async fn get_permission_type(
    ctx: &mut Ctx,
    doctype: &str,
    parent_doctype: Option<&str>,
    user: &str,
) -> FrappeResult<PlanType> {
    let dt = parent_doctype.filter(|p| !p.is_empty()).unwrap_or(doctype);
    Ok(if role::only_has_select_perm(ctx, dt, user).await? {
        PlanType::Select
    } else {
        PlanType::Read
    })
}

/// `Meta.get_permitted_fieldnames(parenttype, user=user, permission_type, with_virtual_fields)`.
pub async fn permitted_fieldnames(
    ctx: &mut Ctx,
    meta: &DocMeta,
    parenttype: Option<&str>,
    user: &str,
    permission_type: Option<PlanType>,
    with_virtual: bool,
) -> FrappeResult<Vec<String>> {
    let parenttype = parenttype.filter(|p| !p.is_empty());
    if meta.istable() && parenttype.is_none() {
        return Ok(Vec::new());
    }
    let ptype = match permission_type {
        Some(p) => p,
        None => {
            if role::only_has_select_perm(ctx, &meta.name, user).await? {
                PlanType::Select
            } else {
                PlanType::Read
            }
        }
    };
    if ptype == PlanType::Select {
        return Ok(meta.select_fieldnames(with_virtual));
    }
    let parent = parent_meta(ctx, meta, parenttype).await?;
    if meta.permissions_for(parent.as_deref()).is_empty() {
        // `self.get_fieldnames_with_value()`: without virtual fields.
        return Ok(meta
            .fieldnames_with_value(false)
            .into_iter()
            .filter_map(|df| df.fieldname().map(str::to_owned))
            .collect());
    }
    let mut access = permlevel_access(ctx, meta, ptype.as_str(), parenttype, user).await?;
    if !access.contains(&Some(0)) {
        let check_doctype = match parenttype {
            Some(p) if meta.istable() => p.to_owned(),
            _ => meta.name.clone(),
        };
        if !share::get_shared(ctx, &check_doctype, user, &["read"], None, Some(1))
            .await?
            .is_empty()
        {
            access.push(Some(0));
        }
    }
    Ok(meta
        .fieldnames_with_value(with_virtual)
        .into_iter()
        .filter(|df| access.contains(&permlevel_of(df)))
        .filter_map(|df| df.fieldname().map(str::to_owned))
        .collect())
}

/// `model/__init__.py:get_permitted_fields(doctype, parenttype, user, permission_type, ignore_virtual)`.
///
/// - Core DocTypes (`core_doctypes_list`) other than User, and DocTypes whose columns are only the default fields: all
///   columns (`get_valid_columns`).
/// - `select`: default fields + `get_select_fieldnames` (`name` can appear twice, perm.md pitfall 11).
/// - `read`: default fields + optional fields that are in the table + (when any field is permitted)
///   `child_table_fields` for a child + permitted fields.
pub async fn permitted_fields(
    ctx: &mut Ctx,
    doctype: &str,
    parenttype: Option<&str>,
    user: &str,
    permission_type: Option<PlanType>,
    ignore_virtual: bool,
) -> FrappeResult<Vec<String>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let valid_columns = meta.valid_columns();
    if is_core_doctype(doctype) && doctype != "User" {
        return Ok(valid_columns);
    }
    if valid_columns
        .iter()
        .all(|c| DEFAULT_FIELDS.contains(&c.as_str()))
    {
        return Ok(valid_columns);
    }
    let ptype = match permission_type {
        Some(p) => p,
        None => {
            if role::only_has_select_perm(ctx, doctype, user).await? {
                PlanType::Select
            } else {
                PlanType::Read
            }
        }
    };
    let permitted =
        permitted_fieldnames(ctx, &meta, parenttype, user, Some(ptype), !ignore_virtual).await?;
    let mut result: Vec<String> = META_DEFAULT_FIELDS
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    if ptype == PlanType::Select {
        result.extend(permitted);
        return Ok(result);
    }
    result.extend(
        OPTIONAL_FIELDS
            .iter()
            .filter(|f| valid_columns.iter().any(|c| c == *f))
            .map(|s| (*s).to_owned()),
    );
    if permitted.is_empty() {
        return Ok(result);
    }
    if meta.istable() {
        result.extend(CHILD_TABLE_FIELDS.iter().map(|s| (*s).to_owned()));
    }
    result.extend(permitted);
    Ok(result)
}

/// `Engine._get_filterable_fields(doctype, parenttype, permission_type)`: fields that may be used in filters, ORDER BY,
/// GROUP BY. `select`: all permlevel 0 fields + default + optional (empty for a child; all columns for core DocTypes
/// other than User); `read`: permitted fields. User always gets `user_type` too. Upstream returns a `set`; the order
/// here is the order of occurrence.
pub async fn filterable_fields(
    ctx: &mut Ctx,
    doctype: &str,
    parenttype: Option<&str>,
    ptype: Option<PlanType>,
    user: &str,
) -> FrappeResult<Vec<String>> {
    let ptype = match ptype {
        Some(p) => p,
        None => get_permission_type(ctx, doctype, parenttype, user).await?,
    };
    let mut out: Vec<String> = if ptype == PlanType::Select {
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        if meta.istable() {
            return Ok(Vec::new());
        }
        if is_core_doctype(doctype) && doctype != "User" {
            return Ok(meta.valid_columns());
        }
        let mut v: Vec<String> = META_DEFAULT_FIELDS
            .iter()
            .chain(OPTIONAL_FIELDS.iter())
            .map(|s| (*s).to_owned())
            .collect();
        v.extend(
            meta.fieldnames_with_value(false)
                .into_iter()
                .filter(|df| permlevel_of(df) == Some(0))
                .filter_map(|df| df.fieldname().map(str::to_owned)),
        );
        v
    } else {
        permitted_fields(ctx, doctype, parenttype, user, Some(ptype), true).await?
    };
    if doctype == "User" {
        out.push("user_type".to_owned());
    }
    let mut seen = HashSet::new();
    out.retain(|f| seen.insert(f.clone()));
    Ok(out)
}

/// `Meta.get_masked_fields(parenttype)` for the **session user** (perm.md pitfall 19): fields with `mask` whose
/// permlevel is outside `get_permlevel_access("mask", parenttype)`. Administrator: empty. Cached per request and then
/// in Redis `masked_fields::{dt}::{parenttype}::{user}` as upstream (M3-D14, `model/meta.py:get_masked_fields`
/// 195-214), holding a list of fieldnames; the meta rows are rebuilt from the meta on read. As upstream, this key
/// is not invalidated when roles change; a DocType permission change drops it through `clear_doctype_cache` (`*{dt}*`,
/// repeated after commit, M5-D11 a) and so does a restore or a Redis flush.
///
/// G3-fix-a (D6 review G2, review G3 4.3; the [`cache::refill_checked`] pattern of S17, K-M5-31/K-M5-35): a filler that
/// computes from roles/meta before another process commits and then writes the key after its after-commit clearing
/// leaves an old value without a TTL (e.g. a revoked `mask` permission stays open). After the SET, the value is
/// computed again from freshly read meta (`karat_meta::get_meta_uncached`) and roles without the request cache
/// ([`masked_fresh`]); when it differs, the key is dropped and the recomputed value is used. A commit that lands after
/// the recomputation drops the key itself after this SET. A request whose transaction has already written does not fill
/// Redis (rule A9: do not fill a shared cache from an uncommitted transaction; fresh meta in that request is read
/// through its own transaction only when what it wrote is a meta source, K-M6-77).
pub async fn masked_fields(
    ctx: &mut Ctx,
    meta: &DocMeta,
    parenttype: Option<&str>,
) -> FrappeResult<Arc<Vec<MetaRow>>> {
    let user = ctx.user.clone();
    if user == ADMINISTRATOR {
        return Ok(Arc::new(Vec::new()));
    }
    let key = (
        meta.name.clone(),
        parenttype.filter(|p| !p.is_empty()).map(str::to_owned),
        user.clone(),
    );
    if let Some(m) = cache::read(ctx, |c| c.masked.get(&key).cloned()) {
        return Ok(m);
    }
    let redis_key = format!(
        "masked_fields::{}::{}::{user}",
        meta.name,
        key.1.as_deref().unwrap_or_default()
    );
    let cached: Option<Vec<String>> =
        cache::shared_get(ctx, &redis_key)
            .await
            .and_then(|j| match j {
                serde_json::Value::Array(items) => items
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                _ => None,
            });
    let masked = match cached {
        Some(names) => Arc::new(
            meta.fields
                .iter()
                .filter(|df| df.fieldname().is_some_and(|f| names.iter().any(|n| n == f)))
                .cloned()
                .collect::<Vec<_>>(),
        ),
        None => {
            let access = permlevel_access(ctx, meta, "mask", parenttype, &user).await?;
            let mut masked = meta
                .masked_fields(&access)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>();
            if !ctx.db.has_writes() {
                let names = masked_names(&masked);
                let value = serde_json::Value::Array(
                    names
                        .iter()
                        .cloned()
                        .map(serde_json::Value::String)
                        .collect(),
                );
                cache::shared_set(ctx, &redis_key, &value).await;
                if cache::needs_recheck(ctx) {
                    let again = masked_fresh(ctx, &meta.name, key.1.as_deref(), &user).await?;
                    if masked_names(&again) != names {
                        let _ = ctx.site.cache.delete(&[redis_key.as_str()]).await;
                        masked = again;
                    }
                }
            }
            Arc::new(masked)
        }
    };
    let value = masked.clone();
    cache::write(ctx, |c| {
        c.masked.insert(key, value);
    });
    Ok(masked)
}

/// Names of masked fields (meta order).
fn masked_names(masked: &[MetaRow]) -> Vec<String> {
    masked
        .iter()
        .filter_map(|df| df.fieldname().map(str::to_owned))
        .collect()
}

/// Recompute [`masked_fields`] from fresh sources (G3-fix-a): the DocType meta (and the parent for a child) through
/// `karat_meta::get_meta_uncached` (a read view after the SET, G2D-1), the roles of `user` without the request cache
/// (the Redis hash `roles` guarded by [`cache::refill_checked`], or a detached connection).
async fn masked_fresh(
    ctx: &mut Ctx,
    doctype: &str,
    parenttype: Option<&str>,
    user: &str,
) -> FrappeResult<Vec<MetaRow>> {
    let fresh = karat_meta::get_meta_uncached(ctx, doctype).await?;
    let parent = match parenttype {
        Some(p) if fresh.istable() => Some(karat_meta::get_meta_uncached(ctx, p).await?),
        _ => None,
    };
    cache::write(ctx, |c| {
        c.roles.remove(user);
    });
    let roles = roles::get_roles(ctx, user).await?;
    let access = fresh.permlevel_access("mask", &roles, parent.as_deref());
    Ok(fresh.masked_fields(&access).into_iter().cloned().collect())
}

/// `model/utils/mask.py:mask_field_value(field, val)`. Falsy values are returned as they are.
pub fn mask_field_value(fieldtype: &str, options: Option<&str>, val: &Value) -> Value {
    if !karat_core::meta::value_truthy(Some(val)) {
        return val.clone();
    }
    let text = |v: &Value| -> String {
        match v {
            Value::Str(s) => s.clone(),
            Value::Json(serde_json::Value::String(s)) => s.clone(),
            other => crate::sql::py_str(other),
        }
    };
    let masked = if fieldtype == "Data" && options == Some("Phone") {
        let s = text(val);
        let n = s.chars().count();
        if n > 3 {
            format!("{}XXXXXX", s.chars().take(3).collect::<String>())
        } else {
            "X".repeat(n)
        }
    } else if fieldtype == "Data" && options == Some("Email") {
        let s = text(val);
        let parts: Vec<&str> = s.split('@').collect();
        if parts.len() > 1 {
            format!("XXXXXX@{}", parts[1])
        } else {
            "XXXXXX".to_owned()
        }
    } else {
        match fieldtype {
            "Date" => "XX-XX-XXXX".to_owned(),
            "Time" => "XX:XX".to_owned(),
            "Datetime" => "XX-XX-XXXX XX:XX".to_owned(),
            _ => "XXXXXXXX".to_owned(),
        }
    };
    Value::Str(masked)
}

/// Fieldnames whose values are masked in one document (`doc.flags.masked_fieldnames` and `row.flags.
/// masked_fieldnames`): the serialiser must not cast the placeholder `XXXXXXXX` of a numeric field back to 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaskedNames {
    pub parent: HashSet<String>,
    /// Table fieldname -> masked child fieldnames.
    pub children: HashMap<String, HashSet<String>>,
}

karat_core::wire_struct!(MaskedNames { parent, children });

/// `Document.get_permlevel_access(permission_type)`: roles of the **session user**, parent permissions for a child
/// (`doc.parenttype`).
pub async fn doc_permlevel_access(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    ptype: &str,
) -> FrappeResult<Vec<Option<i64>>> {
    let user = ctx.user.clone();
    let parenttype = if meta.istable() {
        doc.get("parenttype")
            .and_then(Value::as_str)
            .map(str::to_owned)
    } else {
        None
    };
    let roles = roles::get_roles(ctx, &user).await?;
    let parent = match parenttype {
        Some(p) if meta.istable() => Some(karat_meta::get_meta(ctx, &p).await?),
        _ => None,
    };
    Ok(meta.permlevel_access(ptype, &roles, parent.as_deref()))
}

/// `Document.mask_fields()`: masked fields of the DocType (session user) and of children (`parenttype` = the DocType of
/// the document, only non-virtual Table fields). `doc.set` adds the key when it does not exist yet.
pub async fn mask_fields(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<MaskedNames> {
    let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
    let mut out = MaskedNames::default();
    let masked = masked_fields(ctx, &meta, None).await?;
    for field in masked.iter() {
        let Some(fieldname) = field.fieldname() else {
            continue;
        };
        out.parent.insert(fieldname.to_owned());
        let val = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        doc.fields.insert(
            fieldname.to_owned(),
            mask_field_value(field.fieldtype(), field.options(), &val),
        );
    }
    // `get_table_fields`: for the DocType `DocType` = `DOCTYPE_TABLE_FIELDS` (`table_doctypes`).
    let tables: Vec<(String, String)> = meta.table_doctypes(false).into_iter().collect();
    for (table_field, child_doctype) in tables {
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        let child_masked = masked_fields(ctx, &child_meta, Some(&doc.doctype)).await?;
        if child_masked.is_empty() {
            continue;
        }
        let names: HashSet<String> = child_masked
            .iter()
            .filter_map(|f| f.fieldname().map(str::to_owned))
            .collect();
        if let Some(rows) = doc.children.get_mut(&table_field) {
            for row in rows.iter_mut() {
                for field in child_masked.iter() {
                    let Some(fieldname) = field.fieldname() else {
                        continue;
                    };
                    let val = row.get(fieldname).cloned().unwrap_or(Value::Null);
                    row.fields.insert(
                        fieldname.to_owned(),
                        mask_field_value(field.fieldtype(), field.options(), &val),
                    );
                }
            }
        }
        out.children.insert(table_field, names);
    }
    Ok(out)
}

/// `Document.apply_fieldlevel_read_permissions()`: drop the values of permlevel > 0 fields that the session user cannot
/// read (the key is removed from `fields`, including in child rows), then `mask_fields`. Administrator: nothing
/// happens. When all fields of parent and children have permlevel 0, only `mask_fields`.
///
/// The serialiser writes a removed field as None, then numeric fields (Int, Check, Float, Currency, Percent) are
/// coerced to `0`/`0.0` as upstream (perm.md 2.9: a hidden numeric value "leaks" as zero).
pub async fn apply_fieldlevel_read_permissions(
    ctx: &mut Ctx,
    doc: &mut Document,
) -> FrappeResult<MaskedNames> {
    if ctx.user == ADMINISTRATOR {
        return Ok(MaskedNames::default());
    }
    let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
    // `get_table_fields`: for the DocType `DocType` = `DOCTYPE_TABLE_FIELDS` (`table_doctypes`).
    let tables: Vec<(String, String)> = meta.table_doctypes(true).into_iter().collect();
    let mut child_metas = Vec::with_capacity(tables.len());
    for (fieldname, child) in &tables {
        child_metas.push((fieldname.clone(), karat_meta::get_meta(ctx, child).await?));
    }
    let all_zero = meta
        .fields
        .iter()
        .chain(child_metas.iter().flat_map(|(_, m)| m.fields.iter()))
        .all(|df| permlevel_of(df) == Some(0));
    if all_zero {
        return mask_fields(ctx, doc).await;
    }
    let access = doc_permlevel_access(ctx, doc, &meta, "read").await?;
    let hidden = |df: &MetaRow| df.get_int("permlevel") != 0 && !access.contains(&permlevel_of(df));
    for df in &meta.fields {
        if hidden(df)
            && let Some(f) = df.fieldname()
        {
            // `delattr(self, fieldname)`: Table fields too (the child list disappears from the document).
            doc.fields.shift_remove(f);
            doc.children.shift_remove(f);
        }
    }
    for (table_field, child_meta) in &child_metas {
        for df in &child_meta.fields {
            if !hidden(df) {
                continue;
            }
            let Some(f) = df.fieldname() else {
                continue;
            };
            if let Some(rows) = doc.children.get_mut(table_field) {
                for row in rows.iter_mut() {
                    row.fields.shift_remove(f);
                }
            }
        }
    }
    mask_fields(ctx, doc).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_per_fieldtype() {
        let s = |v: &str| Value::from(v);
        assert_eq!(
            mask_field_value("Data", Some("Phone"), &s("+628123")),
            s("+62XXXXXX")
        );
        assert_eq!(mask_field_value("Data", Some("Phone"), &s("123")), s("XXX"));
        assert_eq!(
            mask_field_value("Data", Some("Email"), &s("a@b.com")),
            s("XXXXXX@b.com")
        );
        assert_eq!(
            mask_field_value("Data", Some("Email"), &s("tanpa-at")),
            s("XXXXXX")
        );
        assert_eq!(
            mask_field_value("Date", None, &s("2026-01-01")),
            s("XX-XX-XXXX")
        );
        assert_eq!(mask_field_value("Time", None, &s("10:00")), s("XX:XX"));
        assert_eq!(
            mask_field_value("Datetime", None, &s("2026-01-01 10:00")),
            s("XX-XX-XXXX XX:XX")
        );
        assert_eq!(
            mask_field_value("Currency", None, &Value::Float(1.5)),
            s("XXXXXXXX")
        );
        assert_eq!(mask_field_value("Data", None, &s("")), s(""));
        assert_eq!(mask_field_value("Int", None, &Value::Int(0)), Value::Int(0));
        assert_eq!(mask_field_value("Data", None, &Value::Null), Value::Null);
        // `val[:3]` cuts per character, not per byte.
        assert_eq!(
            mask_field_value("Data", Some("Phone"), &s("ééééé")),
            s("éééXXXXXX")
        );
    }
}
