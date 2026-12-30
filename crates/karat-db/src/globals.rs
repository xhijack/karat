//! Site globals in `tabDefaultValue` (`parent = '__global'`), read like `frappe.db.get_global`.
//!
//! `installed_apps` is cached in L1 per process ([`EpochMap`] of kind [`CacheKind::InstalledApps`]); upstream
//! keeps it in the Redis cache (`global_cache_keys`), which is cleared when an app is installed or removed. The app
//! installer (M5) calls [`clear_installed_apps`] after the commit; cross-process invalidation messages and a reconnect
//! of the pub/sub bus clear it too (M2-D4).
//!
//! Like [`crate::singles`], a cold cache is read through the request transaction so that one request never holds two
//! pool connections (RF2-1), and a value from a transaction older than the last invalidation is not stored (K-M6-111).
//!
//! Removing an app needs the list without that app before the list is committed ([`with_installed_apps`]).

use crate::{DbError, Result, Tx, sql};
use karat_core::cache::{CacheKind, CacheResult, EpochMap, Invalidation};
use karat_core::{Site, Value};
use std::sync::Arc;

/// The single key `installed_apps` in [`EpochMap`].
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

tokio::task_local! {
    static REPLACED: Arc<Vec<String>>;
}

/// Run `work` with `apps` as `frappe.get_installed_apps()` in this task. The L1 cache is not filled, so nobody outside
/// `work` can read the list that is not committed yet.
pub async fn with_installed_apps<F: Future>(apps: Vec<String>, work: F) -> F::Output {
    REPLACED.scope(Arc::new(apps), work).await
}

/// The list of the [`with_installed_apps`] that is running.
pub fn replaced_installed_apps() -> Option<Arc<Vec<String>>> {
    REPLACED.try_with(Arc::clone).ok()
}

/// `json.loads(raw or "[]")`. Content that is not a list of app names is an error, like upstream's `json.loads`.
pub fn parse_installed_apps(raw: Option<&str>) -> Result<Vec<String>> {
    match raw {
        None | Some("") => Ok(Vec::new()),
        Some(raw) => serde_json::from_str(raw).map_err(|e| DbError::Decode {
            column: "defvalue (installed_apps)".to_owned(),
            ty: "JSON".to_owned(),
            source: sqlx::Error::Decode(e.into()),
        }),
    }
}

/// `frappe.get_installed_apps()`: `json.loads(db.get_global("installed_apps") or "[]")`. A cold cache is read
/// through the request transaction `tx`.
pub async fn installed_apps(site: &Site, tx: &mut Tx) -> Result<Arc<Vec<String>>> {
    if let Some(apps) = replaced_installed_apps() {
        return Ok(apps);
    }
    let c = cache(site);
    if let Some(apps) = c.0.get(&site.epochs, INSTALLED_APPS) {
        return Ok(apps);
    }
    let stamp = site.epochs.stamp_for(CacheKind::InstalledApps, tx);
    let raw = get_global(tx, "installed_apps").await?;
    let apps = Arc::new(parse_installed_apps(raw.as_deref())?);
    if let Some(stamp) = stamp {
        c.0.insert(&site.epochs, stamp, INSTALLED_APPS.to_owned(), apps.clone());
    }
    Ok(apps)
}

/// Cache content of `installed_apps` (tests without a DB). Also dropped when the epoch rises.
pub fn prime_installed_apps(site: &Site, apps: Vec<String>) {
    let stamp = site.epochs.stamp(CacheKind::InstalledApps);
    cache(site).0.insert(
        &site.epochs,
        stamp,
        INSTALLED_APPS.to_owned(),
        Arc::new(apps),
    );
}

/// Drop `installed_apps` in this process, then publish `{"kind": "installed_apps"}` to every Karat process of this DB
/// (`frappe.cache.delete_value("installed_apps")` + the effect of `CLIENT TRACKING`). Called after the commit.
pub async fn clear_installed_apps(site: &Site) -> CacheResult<()> {
    cache(site).0.remove(INSTALLED_APPS);
    site.cache
        .publish_invalidate(&Invalidation::new(CacheKind::InstalledApps))
        .await
}

/// `frappe.db.get_global(key)`: `defvalue` for `parent = '__global'`, None if there is none.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn broken_app_list_is_an_error() {
        for empty in [None, Some(""), Some("[]")] {
            assert_eq!(parse_installed_apps(empty).unwrap(), Vec::<String>::new());
        }
        assert_eq!(
            parse_installed_apps(Some(r#"["frappe", "x"]"#)).unwrap(),
            ["frappe", "x"]
        );
        for broken in ["[\"frappe\"", "null", "{}", "[1]", "frappe"] {
            let error = parse_installed_apps(Some(broken)).unwrap_err().to_string();
            assert!(error.contains("installed_apps"), "{broken}: {error}");
        }
    }

    /// The replacement only lives during `work`, also when `work` fails.
    #[tokio::test]
    async fn replacement_list_dropped_after_completion() {
        assert!(replaced_installed_apps().is_none());
        let seen: std::result::Result<(), Vec<String>> =
            with_installed_apps(vec!["frappe".to_owned()], async {
                let inner = with_installed_apps(Vec::new(), async { replaced_installed_apps() });
                assert_eq!(inner.await.unwrap().len(), 0);
                Err(replaced_installed_apps().unwrap().as_ref().clone())
            })
            .await;
        assert_eq!(seen.unwrap_err(), ["frappe"]);
        assert!(replaced_installed_apps().is_none());
    }
}
