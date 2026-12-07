//! Global site di `tabDefaultValue` (`parent = '__global'`), dibaca seperti `frappe.db.get_global`.
//!
//! Seperti [`crate::singles`], cache yang dingin dibaca lewat transaksi request supaya satu request tidak pernah
//! memegang dua koneksi pool (RF2-1).

use crate::{Result, Tx, sql};
use karat_core::{Site, Value};
use std::sync::{Arc, RwLock};

#[derive(Default)]
struct InstalledAppsCache(RwLock<Option<Arc<Vec<String>>>>);

/// `frappe.get_installed_apps()`: `json.loads(db.get_global("installed_apps") or "[]")`. Di-cache per site
/// (upstream: cache Redis, dibersihkan saat install/uninstall app; Karat M1 tidak memasang app). Cache dingin
/// dibaca lewat transaksi request `tx`.
pub async fn installed_apps(site: &Site, tx: &mut Tx) -> Result<Arc<Vec<String>>> {
    // STUB S-HTTP-14: cache seumur proses (upstream: Redis, dibersihkan saat install/uninstall app).
    let cache = site.ext.get_or_default::<InstalledAppsCache>();
    if let Ok(guard) = cache.0.read()
        && let Some(apps) = guard.as_ref()
    {
        return Ok(apps.clone());
    }
    let raw = get_global(tx, "installed_apps").await?;
    let apps: Vec<String> = raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default();
    let apps = Arc::new(apps);
    match cache.0.write() {
        Ok(mut g) => *g = Some(apps.clone()),
        Err(p) => *p.into_inner() = Some(apps.clone()),
    }
    Ok(apps)
}

/// Isi cache `installed_apps` (uji tanpa DB).
pub fn prime_installed_apps(site: &Site, apps: Vec<String>) {
    let cache = site.ext.get_or_default::<InstalledAppsCache>();
    let apps = Arc::new(apps);
    match cache.0.write() {
        Ok(mut g) => *g = Some(apps),
        Err(p) => *p.into_inner() = Some(apps),
    }
}

/// `frappe.db.get_global(key)`: `defvalue` untuk `parent = '__global'`, None bila tidak ada.
pub async fn get_global(tx: &mut Tx, key: &str) -> Result<Option<String>> {
    let rows = sql(
        tx,
        "select `defvalue` from `tabDefaultValue` where `parent` = '__global' and `defkey` = ? limit 1",
        &[Value::from(key)],
    )
    .await?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| match r.get("defvalue") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        }))
}
