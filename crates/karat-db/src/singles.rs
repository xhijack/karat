//! Single DocType cache per site: a per-process L1 that is invalidated across processes (M2-D4).
//!
//! Upstream reads System Settings and OAuth Settings through the Redis cache (`frappe.get_system_settings` =
//! `client_cache.get_doc`, `frappe.get_cached_value`: `document_cache::<dt>::<dt>`), which is cleared when the document
//! is saved (`model/document.py:clear_document_cache`). Karat keeps `tabSingles` in a per-process L1 ([`EpochMap`] of
//! kind [`CacheKind::Singles`]) that counts as empty as soon as the `Singles` or `All` epoch of this DB rises: when
//! [`clear_cache`] (or `karat_meta::clear_doctype_cache`) in any Karat process publishes to the channel
//! `<db_name>|karat:invalidate`, or when the pub/sub bus reconnects. The code that saves a Single (M3) must call
//! [`invalidate`] when it writes and [`clear_cache`] after the commit and also after a rollback of the transaction that
//! wrote `tabSingles` (D-13; upstream's `Database.commit`/`rollback` clear `value_cache`, and `clear_document_cache`
//! registers `clear_in_redis` with `after_commit` and `after_rollback`; Karat:
//! `karat_doc::single::invalidate_after_tx`, review finding L5-02).
//!
//! Rest of L5-02 (M4-D17, stage S15 M4): a transaction that has already written ([`Tx::has_writes`], including every
//! `tabSingles` write through `karat_db::execute`) neither reads nor fills the shared L1; [`get`] loads the Single
//! through that transaction itself. Without this, a value that is not committed yet is stored in L1 and served to other
//! requests until the after-commit/after-rollback invalidation runs, and the writing request can read an old L1 value
//! that another request refilled after the local `invalidate`. Upstream has an equivalent window:
//! `model/document.py:clear_document_cache` clears Redis immediately and again in `after_commit`/`after_rollback`, so a
//! `frappe.get_cached_doc` between the two can fill the cache from a connection that has not committed yet. Karat
//! chooses not to replicate that window (it is not visible without concurrent requests; `docs/m3/report.md` section
//! 11). The per-transaction write marker is coarser than "writes `tabSingles`": a request that writes another table
//! also bypasses L1 until the commit, at the cost of one `select` per Single read (pure read paths are not affected).
//!
//! A cold cache is read through the request transaction ([`Tx`]), like `frappe.db.get_singles_dict`, which uses the
//! request's `frappe.db` connection (`database/database.py:Database.get_singles_dict`). One request never holds two
//! pool connections at once: taking a second connection while the request transaction is open makes requests that run
//! at the same time wait for each other until the pool is exhausted (hold-and-wait, RF2-1). A value from a transaction
//! that was already open before the last invalidation is not stored in L1, because its read view can be older than the
//! announced change ([`karat_core::cache::CacheEpochs::stamp_for`], K-M6-111; DEV-55).

use crate::{Result, Tx, sql};
use karat_core::cache::{CacheKind, CacheResult, EpochMap, Invalidation};
use karat_core::{SingleDoc, Site, Value};
use std::sync::Arc;

struct SinglesCache(EpochMap<Arc<SingleDoc>>);

impl Default for SinglesCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Singles))
    }
}

fn cache(site: &Site) -> Arc<SinglesCache> {
    site.ext.get_or_default::<SinglesCache>()
}

fn cached(site: &Site, doctype: &str) -> Option<Arc<SingleDoc>> {
    cache(site).0.get(&site.epochs, doctype)
}

/// Content of Single `doctype` from the site cache; if it is not there yet, it is loaded from `tabSingles` through the
/// request transaction `tx` (no second pool connection). A transaction that has already written reads through `tx`
/// without touching L1 (L5-02, M4-D17).
pub async fn get(site: &Site, tx: &mut Tx, doctype: &str) -> Result<Arc<SingleDoc>> {
    if tx.has_writes() {
        return Ok(Arc::new(load(tx, doctype).await?));
    }
    if let Some(doc) = cached(site, doctype) {
        return Ok(doc);
    }
    // The stamp is taken before the DB is read: an invalidation that arrives during the load keeps this value out of
    // the cache.
    let stamp = site.epochs.stamp_for(CacheKind::Singles, tx);
    let doc = Arc::new(load(tx, doctype).await?);
    if let Some(stamp) = stamp {
        cache(site)
            .0
            .insert(&site.epochs, stamp, doc.doctype.clone(), doc.clone());
    }
    Ok(doc)
}

/// [`get`] for callers that do **not** hold the request transaction (before `Ctx` is created, after the request
/// transaction is closed, or outside the HTTP cycle). A cold cache is read through its own transaction, which is rolled
/// back right away. Do not call it while the request transaction is still open (RF2-1).
pub async fn get_detached(site: &Site, doctype: &str) -> Result<Arc<SingleDoc>> {
    if let Some(doc) = cached(site, doctype) {
        return Ok(doc);
    }
    let mut tx = Tx::new(site.pool.clone());
    let res = get(site, &mut tx, doctype).await;
    tx.rollback_and_chain().await?;
    res
}

/// Fill the cache with a value that is already known (tests without a DB). Dropped too when the epoch rises, like a
/// value loaded from the DB.
pub fn prime(site: &Site, doc: SingleDoc) {
    let stamp = site.epochs.stamp(CacheKind::Singles);
    cache(site)
        .0
        .insert(&site.epochs, stamp, doc.doctype.clone(), Arc::new(doc));
}

/// Drop the Single cache of `doctype` in this process (local `clear_document_cache`). Other processes: [`clear_cache`].
pub fn invalidate(site: &Site, doctype: &str) {
    cache(site).0.remove(doctype);
}

/// `clear_document_cache(doctype)` for a Single in all Karat processes: drop this process's L1, then publish
/// `{"kind": "singles", "doctype": ...}` to the channel `<db_name>|karat:invalidate` (M2-D4). Called after the commit
/// of a transaction that changes `tabSingles` (D-13); an unreachable Redis is swallowed (the bus of the other processes
/// is down too and clears their L1 when it reconnects).
pub async fn clear_cache(site: &Site, doctype: &str) -> CacheResult<()> {
    invalidate(site, doctype);
    site.cache
        .publish_invalidate(&Invalidation::doctype(CacheKind::Singles, doctype))
        .await
}

/// `frappe.db.get_singles_dict(doctype, cast=False)` inside transaction `tx`.
pub async fn load(tx: &mut Tx, doctype: &str) -> Result<SingleDoc> {
    let rows = sql(
        tx,
        "select `field`, `value` from `tabSingles` where `doctype` = ?",
        &[Value::from(doctype)],
    )
    .await?;
    let mut doc = SingleDoc::new(doctype);
    for row in rows {
        let Some(Value::Str(field)) = row.get("field").cloned() else {
            continue;
        };
        let value = match row.get("value") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        };
        doc.values.insert(field, value);
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::Sites;
    use std::path::PathBuf;

    /// Site with a private DB that holds the snapshot
    /// (`KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh`, then
    /// `KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-db --lib singles`); skipped without the test env.
    async fn site() -> Option<Arc<Site>> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = Sites::with_max_connections(PathBuf::from(sites), 4);
        Some(sites.get("karat.localhost").await.unwrap())
    }

    async fn write_step(tx: &mut Tx, value: &str) {
        crate::execute(
            tx,
            "delete from `tabSingles` where `doctype` = 'KT Single' and `field` = 'company_name'",
            &[],
        )
        .await
        .unwrap();
        crate::execute(
            tx,
            "insert into `tabSingles` (doctype, field, value) values ('KT Single', 'company_name', ?)",
            &[Value::from(value)],
        )
        .await
        .unwrap();
    }

    /// L5-02 (M4-D17): `get` through a transaction that has already written `tabSingles` reads its own value, but other
    /// requests (shared L1, another connection) keep seeing the committed value, before and after the rollback. Without
    /// the `has_writes` branch, the first `get` fills L1 with the uncommitted value and `get_detached` serves it.
    #[tokio::test]
    async fn writing_transaction_does_not_fill_l1() {
        let Some(site) = site().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        invalidate(&site, "KT Single");
        let initial = get_detached(&site, "KT Single").await.unwrap();
        let initial_name = initial.get_str("company_name").map(str::to_owned);
        assert!(initial_name.is_some());
        invalidate(&site, "KT Single");

        let mut tx = Tx::new(site.pool.clone());
        write_step(&mut tx, "e2e-l5-02-uncommitted").await;
        let inner = get(&site, &mut tx, "KT Single").await.unwrap();
        assert_eq!(inner.get_str("company_name"), Some("e2e-l5-02-uncommitted"));
        assert!(
            cached(&site, "KT Single").is_none(),
            "the shared L1 is filled from a transaction that has already written"
        );
        let another = get_detached(&site, "KT Single").await.unwrap();
        assert_eq!(
            another.get_str("company_name").map(str::to_owned),
            initial_name,
            "another request sees a value that is not committed yet"
        );
        // L1 now holds the committed value (filled by another request); the writer still reads its own write.
        assert!(cached(&site, "KT Single").is_some());
        let inner = get(&site, &mut tx, "KT Single").await.unwrap();
        assert_eq!(inner.get_str("company_name"), Some("e2e-l5-02-uncommitted"));
        tx.rollback_and_chain().await.unwrap();

        // After the rollback the transaction is clean again: L1 is used and filled as usual.
        invalidate(&site, "KT Single");
        let after = get(&site, &mut tx, "KT Single").await.unwrap();
        assert_eq!(
            after.get_str("company_name").map(str::to_owned),
            initial_name
        );
        assert!(cached(&site, "KT Single").is_some());
        tx.rollback_and_chain().await.unwrap();
    }
}
