//! Permission tingkat field (FR-PERM-2, docs/m2/perm.md 2.9): `Meta.get_permlevel_access`,
//! `Meta.get_permitted_fieldnames`, `model/__init__.py:get_permitted_fields`, `Engine._get_filterable_fields`,
//! `Engine.get_permission_type`, `Meta.get_masked_fields`, `model/utils/mask.py:mask_field_value`, dan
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

/// Meta parent untuk `get_permissions(parenttype)`: hanya bila `meta` child table dan `parenttype` diisi.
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

/// `Meta.get_permlevel_access(permission_type, parenttype, user=user)`: permlevel unik (urutan kemunculan) dari baris
/// permission (parent bila child + `parenttype`) yang role-nya dimiliki `user` dan memberi `ptype`. Baris
/// `if_owner` ikut; NULL dipertahankan.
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

/// `Engine.get_permission_type(doctype, parent_doctype)`: tipe parent bila ada, selain itu `select` bila user hanya
/// punya select (`frappe.only_has_select_perm`).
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
        // `self.get_fieldnames_with_value()`: tanpa field virtual.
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
/// - DocType inti (`core_doctypes_list`) selain User, dan DocType yang kolomnya hanya default fields: semua
///   kolom (`get_valid_columns`).
/// - `select`: default fields + `get_select_fieldnames` (`name` bisa muncul dua kali, perm.md jebakan 11).
/// - `read`: default fields + optional fields yang ada di tabel + (bila ada field diizinkan) `child_table_fields`
///   untuk child + field diizinkan.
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

/// `Engine._get_filterable_fields(doctype, parenttype, permission_type)`: field yang boleh dipakai di filter, ORDER BY,
/// GROUP BY. `select`: semua field permlevel 0 + default + optional (kosong untuk child; semua kolom untuk DocType
/// inti selain User); `read`: field diizinkan. User selalu ditambah `user_type`. Upstream berupa `set`; urutan di
/// sini urutan kemunculan.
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

/// `Meta.get_masked_fields(parenttype)` untuk **session user** (perm.md jebakan 19): field ber-`mask` yang
/// permlevel-nya di luar `get_permlevel_access("mask", parenttype)`. Administrator: kosong. Di-cache per request lalu
/// di Redis `masked_fields::{dt}::{parenttype}::{user}` seperti upstream (M3-D14, `model/meta.py:get_masked_fields`
/// 195-214), berisi daftar fieldname; baris meta dibentuk ulang dari meta saat dibaca. Seperti upstream, kunci ini
/// tidak diinvalidasi saat role berubah; perubahan izin DocType membuangnya lewat `clear_doctype_cache` (`*{dt}*`,
/// diulang sesudah commit, M5-D11 a) dan restore/flush Redis.
///
/// G3-fix-a (D6 review G2, review G3 4.3; pola [`cache::refill_checked`] S17, K-M5-31/K-M5-35): pengisi yang
/// menghitung dari role/meta sebelum commit proses lain lalu menulis kunci sesudah pembuangan sesudah-commit-nya
/// meninggalkan nilai lama tanpa TTL (mis. izin `mask` yang dicabut tetap terbuka). Sesudah SET, nilai dihitung ulang
/// dari meta yang dibaca segar (`karat_meta::get_meta_uncached`) dan role tanpa cache request ([`masked_fresh`]); bila
/// berbeda, kunci dibuang dan hasil hitung ulang dipakai. Commit yang jatuh sesudah hitung ulang membuang kuncinya
/// sendiri sesudah SET ini. Request yang transaksinya sudah menulis tidak mengisi Redis (aturan A9: tidak mengisi
/// cache bersama dari transaksi yang belum commit; meta segar di request itu dibaca lewat transaksinya sendiri).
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

/// Nama field ber-mask (urutan meta).
fn masked_names(masked: &[MetaRow]) -> Vec<String> {
    masked
        .iter()
        .filter_map(|df| df.fieldname().map(str::to_owned))
        .collect()
}

/// Hitung ulang [`masked_fields`] dari sumber segar (G3-fix-a): meta DocType (dan parent bila child) lewat
/// `karat_meta::get_meta_uncached` (read view sesudah SET, G2D-1), role `user` tanpa cache request (hash Redis
/// `roles` yang dijaga [`cache::refill_checked`], atau koneksi lepas).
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

/// `model/utils/mask.py:mask_field_value(field, val)`. Nilai falsy dikembalikan apa adanya.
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

/// Fieldname yang nilainya di-mask di satu dokumen (`doc.flags.masked_fieldnames` dan `row.flags.
/// masked_fieldnames`): serializer tidak boleh meng-cast placeholder `XXXXXXXX` field numerik kembali ke 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaskedNames {
    pub parent: HashSet<String>,
    /// Fieldname Table -> fieldname child yang di-mask.
    pub children: HashMap<String, HashSet<String>>,
}

/// `Document.get_permlevel_access(permission_type)`: role **session user**, permission parent untuk child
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

/// `Document.mask_fields()`: field ber-mask DocType (session user) dan child (`parenttype` = DocType dokumen, hanya
/// field Table non-virtual). `doc.set` menambah key bila belum ada.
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
    // `get_table_fields`: untuk DocType `DocType` = `DOCTYPE_TABLE_FIELDS` (`table_doctypes`).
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

/// `Document.apply_fieldlevel_read_permissions()`: buang nilai field permlevel > 0 yang tidak terbaca session user
/// (key dihapus dari `fields`, termasuk baris child), lalu `mask_fields`. Administrator: tidak ada apa-apa. Bila semua
/// field parent dan child permlevel 0, hanya `mask_fields`.
///
/// Serializer menulis field yang hilang sebagai None, lalu field numerik (Int, Check, Float, Currency, Percent)
/// dikoersi ke `0`/`0.0` seperti upstream (perm.md 2.9: nilai numerik tersembunyi "bocor" sebagai nol).
pub async fn apply_fieldlevel_read_permissions(
    ctx: &mut Ctx,
    doc: &mut Document,
) -> FrappeResult<MaskedNames> {
    if ctx.user == ADMINISTRATOR {
        return Ok(MaskedNames::default());
    }
    let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
    // `get_table_fields`: untuk DocType `DocType` = `DOCTYPE_TABLE_FIELDS` (`table_doctypes`).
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
            // `delattr(self, fieldname)`: field Table juga (list child hilang dari dokumen).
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
        // `val[:3]` memotong per karakter, bukan per byte.
        assert_eq!(
            mask_field_value("Data", Some("Phone"), &s("ééééé")),
            s("éééXXXXXX")
        );
    }
}
