//! Hak permission (FR-PERM-1, docs/m2/perm.md 2.3): `permissions.py:std_rights`, `get_rights`,
//! `allow_everything`, dan `permission_type.py:get_doctype_ptype_map`.

use crate::cache;
use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use std::sync::Arc;

/// `permissions.py:std_rights` (urutan key `get_role_permissions`, `allow_everything`, boot).
pub const STD_RIGHTS: [&str; 14] = [
    "select", "read", "write", "create", "delete", "submit", "cancel", "amend", "print", "email",
    "report", "import", "export", "share",
];

/// `permission_type.py:get_doctype_ptype_map()`: hak kustom per DocType dari `tabPermission Type` (urut
/// `perm_type`), tanpa duplikat. Upstream `@site_cache`; Karat per request, dibaca lewat koneksi lepas
/// ([`crate::sql::config_rows`], M3-D5) supaya tidak membuka read view sebelum `getseries` (temuan S7 untuk insert
/// serentak user non-Administrator, dipasang Gerbang 2).
pub async fn doctype_ptype_map(ctx: &mut Ctx) -> FrappeResult<Arc<IndexMap<String, Vec<String>>>> {
    if let Some(m) = cache::read(ctx, |c| c.ptype_map.clone()) {
        return Ok(m);
    }
    let rows = crate::sql::config_rows(
        ctx,
        "SELECT `perm_type`, `doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC",
        &[],
    )
    .await?;
    let mut map: IndexMap<String, Vec<String>> = IndexMap::new();
    for r in rows {
        let ptype = r
            .get("perm_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let dt = r
            .get("doc_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let entry = map.entry(dt.to_owned()).or_default();
        if !entry.iter().any(|p| p == ptype) {
            entry.push(ptype.to_owned());
        }
    }
    let map = Arc::new(map);
    let value = map.clone();
    cache::write(ctx, |c| c.ptype_map = Some(value));
    Ok(map)
}

/// Hak kustom DocType (`get_doctype_ptype_map().get(doctype, [])`).
pub async fn custom_rights(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    Ok(doctype_ptype_map(ctx)
        .await?
        .get(doctype)
        .cloned()
        .unwrap_or_default())
}

/// `permissions.py:get_rights(doctype)`: `std_rights` lalu hak kustom DocType.
pub async fn get_rights(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    let mut out: Vec<String> = STD_RIGHTS.iter().map(|s| (*s).to_owned()).collect();
    out.extend(custom_rights(ctx, doctype).await?);
    Ok(out)
}
