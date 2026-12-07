//! Global site di `tabDefaultValue` (`parent = '__global'`), dibaca seperti `frappe.db.get_global`.
//!
//! `installed_apps` di-cache di L1 per proses ([`EpochMap`] jenis [`CacheKind::InstalledApps`]); upstream
//! menyimpannya di cache Redis (`global_cache_keys`) yang dibersihkan saat app dipasang atau dilepas. Pemasang app
//! (M5) memanggil [`clear_installed_apps`] setelah commit; pesan invalidasi lintas proses dan sambung ulang bus
//! pub/sub ikut mengosongkannya (M2-D4).
//!
//! Seperti [`crate::singles`], cache yang dingin dibaca lewat transaksi request supaya satu request tidak pernah
//! memegang dua koneksi pool (RF2-1).

use crate::{Result, Tx, sql};
use karat_core::cache::{CacheKind, CacheResult, EpochMap, Invalidation};
use karat_core::{Site, Value};
use std::sync::Arc;

/// Key tunggal `installed_apps` di [`EpochMap`].
const INSTALLED_APPS: &str = "installed_apps";

struct InstalledAppsCache(EpochMap<Arc<Vec<String>>>);

impl Default for InstalledAppsCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::InstalledApps))
    }
}

fn cache(site: &Site) -> Arc<InstalledAppsCache> {
    site.ext.get_or_default::<InstalledAppsCache>()
}

/// `frappe.get_installed_apps()`: `json.loads(db.get_global("installed_apps") or "[]")`. Cache dingin dibaca
/// lewat transaksi request `tx`.
pub async fn installed_apps(site: &Site, tx: &mut Tx) -> Result<Arc<Vec<String>>> {
    let c = cache(site);
    if let Some(apps) = c.0.get(&site.epochs, INSTALLED_APPS) {
        return Ok(apps);
    }
    let stamp = site.epochs.stamp(CacheKind::InstalledApps);
    let raw = get_global(tx, "installed_apps").await?;
    let apps: Vec<String> = raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default();
    let apps = Arc::new(apps);
    c.0.insert(&site.epochs, stamp, INSTALLED_APPS.to_owned(), apps.clone());
    Ok(apps)
}

/// Isi cache `installed_apps` (uji tanpa DB). Ikut terbuang saat epoch naik.
pub fn prime_installed_apps(site: &Site, apps: Vec<String>) {
    let stamp = site.epochs.stamp(CacheKind::InstalledApps);
    cache(site).0.insert(
        &site.epochs,
        stamp,
        INSTALLED_APPS.to_owned(),
        Arc::new(apps),
    );
}

/// Buang `installed_apps` di proses ini lalu publish `{"kind": "installed_apps"}` ke semua proses Karat DB ini
/// (`frappe.cache.delete_value("installed_apps")` + efek `CLIENT TRACKING`). Dipanggil setelah commit.
pub async fn clear_installed_apps(site: &Site) -> CacheResult<()> {
    cache(site).0.remove(INSTALLED_APPS);
    site.cache
        .publish_invalidate(&Invalidation::new(CacheKind::InstalledApps))
        .await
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
