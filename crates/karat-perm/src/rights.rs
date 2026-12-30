//! Permission rights (FR-PERM-1, docs/m2/perm.md 2.3): `permissions.py:std_rights`, `get_rights`,
//! `allow_everything`, and `permission_type.py:get_doctype_ptype_map`.

use crate::cache;
use indexmap::IndexMap;
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{Ctx, FrappeResult, Value};
use std::sync::Arc;

/// Map of custom rights per DocType (`get_doctype_ptype_map()`).
type PtypeMap = IndexMap<String, Vec<String>>;

/// L1 per process per site (`site.ext`), equivalent to upstream `@site_cache` (B8, M4-D15): counts as empty as soon as
/// the [`CacheKind::Meta`] or `All` epoch goes up (`clear_cache` of a DocType/Custom Field/Property Setter,
/// `frappe.clear_cache()`, the invalidation bus across processes). Upstream drops this cache in
/// `PermissionType.on_update`/`on_trash` (`get_doctype_ptype_map.clear_cache()`, only in the process that saves); in
/// Karat the Permission Type controller is not ported yet, so saving/deleting a Permission Type is answered with D-4
/// (S-DOC-12) and the table contents only change through migration or a DB restore (process restarted).
#[derive(Debug)]
struct PtypeCache(EpochMap<Arc<PtypeMap>>);

impl Default for PtypeCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// The single key of [`PtypeCache`].
const PTYPE_KEY: &str = "doctype_ptype_map";

/// `permissions.py:std_rights` (key order of `get_role_permissions`, `allow_everything`, boot).
pub const STD_RIGHTS: [&str; 14] = [
    "select", "read", "write", "create", "delete", "submit", "cancel", "amend", "print", "email",
    "report", "import", "export", "share",
];

/// `permission_type.py:get_doctype_ptype_map()`: custom rights per DocType from `tabPermission Type` (ordered by
/// `perm_type`), without duplicates. Upstream `@site_cache`; Karat keeps it in the L1 per process ([`PtypeCache`], B8)
/// and then in the request cache. A miss is read through a detached connection ([`crate::sql::config_rows`], M3-D5) so
/// that it does not open a read view before `getseries` (S7 finding for concurrent inserts by a non-Administrator user,
/// put in place at Gate 2). A request that has called [`cache::bypass`] reads in its transaction and does not read or
/// fill the L1.
pub async fn doctype_ptype_map(ctx: &mut Ctx) -> FrappeResult<Arc<IndexMap<String, Vec<String>>>> {
    if let Some(m) = cache::read(ctx, |c| c.ptype_map.clone()) {
        return Ok(m);
    }
    let shared = !cache::bypassed(ctx);
    let l1 = ctx.site.ext.get_or_default::<PtypeCache>();
    if shared && let Some(m) = l1.0.get(&ctx.site.epochs, PTYPE_KEY) {
        cache::write(ctx, |c| c.ptype_map = Some(m.clone()));
        return Ok(m);
    }
    // The marker is taken before loading: an invalidation that arrives while loading keeps this value from being
    // stored.
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let rows = crate::sql::config_rows(
        ctx,
        "SELECT `perm_type`, `doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC",
        &[],
    )
    .await?;
    let mut map = PtypeMap::new();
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
    if shared {
        l1.0.insert(&ctx.site.epochs, stamp, PTYPE_KEY.to_owned(), map.clone());
    }
    let value = map.clone();
    cache::write(ctx, |c| c.ptype_map = Some(value));
    Ok(map)
}

/// Custom rights of a DocType (`get_doctype_ptype_map().get(doctype, [])`).
pub async fn custom_rights(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    Ok(doctype_ptype_map(ctx)
        .await?
        .get(doctype)
        .cloned()
        .unwrap_or_default())
}

/// `permissions.py:get_rights(doctype)`: `std_rights` and then the custom rights of the DocType.
pub async fn get_rights(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    let mut out: Vec<String> = STD_RIGHTS.iter().map(|s| (*s).to_owned()).collect();
    out.extend(custom_rights(ctx, doctype).await?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::{RequestHead, Site, SystemClock};
    use std::path::PathBuf;

    /// Ctx of a new request on the private DB `KARAT_TEST_SITES` (None: the test is skipped).
    async fn site() -> Option<Arc<Site>> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(PathBuf::from(sites));
        Some(sites.get("karat.localhost").await.unwrap())
    }

    async fn ctx(site: &Arc<Site>) -> Ctx {
        let ss = karat_db::singles::get_detached(site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site.clone(),
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        ctx
    }

    /// Number of queries that `doctype_ptype_map` runs in a new request.
    async fn queries(site: &Arc<Site>, bypass: bool) -> (u64, Arc<PtypeMap>) {
        let mut c = ctx(site).await;
        if bypass {
            cache::bypass(&mut c);
        }
        let counter = karat_db::QueryCounter::new();
        let map = counter
            .clone()
            .scope(doctype_ptype_map(&mut c))
            .await
            .unwrap();
        c.db.rollback_and_chain().await.unwrap();
        (counter.get(), map)
    }

    /// B8: the second request uses the L1 per process without a query; a raised Meta (or All) epoch makes the L1 stale;
    /// a request with `bypass` reads in its transaction without filling or using the L1.
    #[tokio::test]
    async fn ptype_map_l1_per_process() {
        let Some(site) = site().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        site.epochs.bump(CacheKind::Meta);
        let (q1, m1) = queries(&site, false).await;
        assert_eq!(q1, 1, "a miss reads tabPermission Type once");
        let (q2, m2) = queries(&site, false).await;
        assert_eq!(q2, 0, "an L1 hit runs no query");
        assert_eq!(m1, m2);
        let (q3, m3) = queries(&site, true).await;
        assert_eq!(q3, 1, "a bypass reads in the request transaction");
        assert_eq!(m1, m3);
        site.epochs.bump(CacheKind::Meta);
        assert_eq!(
            queries(&site, false).await.0,
            1,
            "Meta epoch goes up: L1 is stale"
        );
        assert_eq!(queries(&site, false).await.0, 0);
        site.epochs.bump(CacheKind::All);
        assert_eq!(
            queries(&site, false).await.0,
            1,
            "All epoch goes up: L1 is stale"
        );
        // Within one request, the request cache answers without a query even when the L1 is stale.
        let mut c = ctx(&site).await;
        doctype_ptype_map(&mut c).await.unwrap();
        site.epochs.bump(CacheKind::Meta);
        let counter = karat_db::QueryCounter::new();
        counter
            .clone()
            .scope(doctype_ptype_map(&mut c))
            .await
            .unwrap();
        assert_eq!(counter.get(), 0);
        c.db.rollback_and_chain().await.unwrap();
    }

    /// B9 (`hooks::server_script_map`, L1): the second request does not read
    /// `tabServer Script` again; a raised Meta epoch makes the L1 stale. Tested through `permission_query_conditions`
    /// of a DocType without hooks (the only query: the Server Script map).
    #[tokio::test]
    async fn server_script_map_l1_per_process() {
        let Some(site) = site().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        async fn run(site: &Arc<Site>) -> u64 {
            let mut c = ctx(site).await;
            // The Server Script meta (ordering) is loaded first so that only reads of the map are counted.
            karat_meta::get_meta(&mut c, "Server Script").await.unwrap();
            let counter = karat_db::QueryCounter::new();
            let conds = counter
                .clone()
                .scope(crate::hooks::permission_query_conditions(
                    &mut c,
                    "KT Simple",
                    "tabKT Simple",
                    false,
                    "Administrator",
                ))
                .await
                .unwrap();
            assert!(conds.is_empty());
            c.db.rollback_and_chain().await.unwrap();
            counter.get()
        }
        // The first request also fills other caches (hook manifest); after that only the Server Script map is counted.
        assert!(run(&site).await >= 1);
        assert_eq!(run(&site).await, 0, "an L1 hit runs no query");
        site.epochs.bump(CacheKind::Meta);
        assert_eq!(
            run(&site).await,
            1,
            "Meta epoch goes up: tabServer Script is read again once"
        );
        assert_eq!(run(&site).await, 0);
    }

    /// A value loaded after the marker was taken is not stored when the epoch went up while loading.
    #[test]
    fn stale_value_is_not_stored() {
        let epochs = karat_core::cache::CacheEpochs::default();
        let l1 = PtypeCache::default();
        let stamp = epochs.stamp(CacheKind::Meta);
        epochs.bump(CacheKind::Meta);
        assert!(
            !l1.0
                .insert(&epochs, stamp, PTYPE_KEY.into(), Arc::new(PtypeMap::new()))
        );
        assert!(l1.0.get(&epochs, PTYPE_KEY).is_none());
        let stamp = epochs.stamp(CacheKind::Meta);
        assert!(l1.0.insert(&epochs, stamp, PTYPE_KEY.into(), Arc::new(PtypeMap::new())));
        assert!(l1.0.get(&epochs, PTYPE_KEY).is_some());
    }
}
