//! Per-site meta cache: an L1 per process that is invalidated across processes (FR-META-3, M2-D4).
//!
//! Counterpart of `frappe.client_cache` (`utils/redis_wrapper.py:ClientCache`) for `doctype_meta::<dt>`,
//! `doctype_form_meta::<dt>`, and `is_table`. Upstream keeps an L2 in Redis (pickle) and an L1 per process that is
//! dropped through `CLIENT TRACKING`; Karat only replicates the effect (M2-D4): an L1 per process ([`EpochMap`] of kind
//! [`CacheKind::Meta`]) that counts as empty as soon as the `Meta` or `All` epoch of this DB goes up, that is when
//! [`crate::clear_doctype_cache`] in any process publishes to the channel `<db_name>|karat:invalidate` or when
//! the pub/sub bus reconnects. No L2 for meta and form meta (DEV-22).
//!
//! Whoever fills the L1 takes an [`EpochStamp`] **before** loading from the DB ([`MetaCache::stamp`]); a value that was
//! being loaded when an invalidation arrived is not stored ([`EpochMap::insert`]).
//!
//! B5 (NFR-2 memory, K-G1-1): form meta is the same meta as `doctype_meta::<dt>` plus `links` rows with `added`
//! (`FormMeta.load_dashboard`) and assets. The L1 form meta entry ([`FormEntry::Shared`]) does not keep a second
//! [`DocMeta`] tree: it holds the `Arc` of the same plain meta, the form `links` rows, and the assets (`Arc`), and
//! [`MetaCache::form`] assembles a new [`FormMeta`] per hit. The memory of the M4 worst case (`getdoctype` for all
//! DocTypes) drops by the size of the second meta tree; the cost per hit is one temporary copy of the meta tree. When
//! the plain meta in the L1 is not the meta that built the form (apart from `links`), the entry stores the whole form
//! ([`FormEntry::Full`]), as before B5.

use crate::error::MetaError;
use crate::form::{Assets, FormMeta};
use karat_core::cache::{
    CLIENT_CACHE_LIMITS, CacheEpochs, CacheError, CacheKind, EpochMap, EpochStamp, Invalidation,
    KARAT_RESERVED_KEYS, PERSISTENT_CACHE_KEYS, USER_CACHE_KEYS,
};
use karat_core::{Ctx, DocMeta, FrappeError, MetaRow, Site, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// The single key for `is_table` in an [`EpochMap`].
const IS_TABLE: &str = "is_table";

/// Redis key `metadata_version` (`cache_manager.py:reset_metadata_version`).
pub const METADATA_VERSION: &str = "metadata_version";

/// `cache_manager.py:doctype_cache_keys`: hashes whose fields are DocType names.
const DOCTYPE_CACHE_KEYS: [&str; 3] = ["last_modified", "linked_doctypes", "workflow"];

pub(crate) struct MetaCache {
    /// `doctype_meta::<meta.name>`.
    meta: EpochMap<Arc<DocMeta>>,
    /// `doctype_form_meta::<meta.name>` (canonical name, review G3 D-1: number of entries ≤ number of DocTypes;
    /// upstream uses the requested name as the key with a bounded L1) (B5: without a second meta tree, [`FormEntry`]).
    form: EpochMap<Arc<FormEntry>>,
    /// `is_table`: names of DocTypes with `istable=1`.
    is_table: EpochMap<Arc<Vec<String>>>,
}

impl Default for MetaCache {
    /// L1 for meta and form meta, bounded like the upstream `ClientCache` (TTL 600 seconds, 1,024 keys, FIFO; M5-D11
    /// c).
    fn default() -> Self {
        Self {
            meta: EpochMap::bounded(CacheKind::Meta, CLIENT_CACHE_LIMITS),
            form: EpochMap::bounded(CacheKind::Meta, CLIENT_CACHE_LIMITS),
            is_table: EpochMap::new(CacheKind::Meta),
        }
    }
}

pub(crate) fn of(site: &Site) -> Arc<MetaCache> {
    // Cache clearing bridge of `karat-http` (M5-D11): installed as soon as this process uses the meta of any site.
    register_hooks();
    site.ext.get_or_default::<MetaCache>()
}

/// Register the repeat bodies of `clear_doctype_cache` and `clear_global_cache` in the bridge
/// `karat_http::after_commit_cache` (idempotent; also called by [`crate::register`]).
pub fn register_hooks() {
    karat_http::after_commit_cache::register_doctype_cache(repeat_doctype_cache);
    karat_http::after_commit_cache::register_global_cache(global_cache_hook);
}

fn repeat_doctype_cache<'a>(
    ctx: &'a mut Ctx,
    doctype: Option<&'a str>,
) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<()>> {
    Box::pin(async move {
        let site = ctx.site.clone();
        let Some(dt) = doctype else {
            return Ok(purge(&site, None, &[]).await?);
        };
        match parents_of(ctx, dt, true).await {
            Ok(parents) => purge(&site, Some(dt), &parents).await?,
            Err(e) => {
                // Its parents are unknown: all DocTypes are dropped too, then the caller logs the error.
                purge(&site, Some(dt), &[]).await?;
                purge(&site, None, &[]).await?;
                return Err(e.into());
            }
        }
        Ok(())
    })
}

fn global_cache_hook<'a>(
    ctx: &'a mut Ctx,
) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<()>> {
    Box::pin(async move { clear_global_cache(ctx).await.map_err(FrappeError::from) })
}

// --- Fresh loading for the L1 (G2D-1, K-M5-31, DEV-55) ------------------------------------------------------------
//
// The request transaction (REPEATABLE READ, `karat_core::Tx`) forms its read view on its first SELECT, e.g. the
// `tabUser` read of token auth, long before `get_meta`. When another process commits a permission change (Custom
// DocPerm through `permission_manager.update`) and its invalidation message arrives between that first read and
// `get_meta`, the epoch stamp taken when the L1 is empty is already new but the data loaded through `ctx.db` comes from
// the old read view, so stale meta is stored in the L1 until the 600 second TTL (review G2 D5/D6: 2/10 stale revokes
// under load). Upstream has the same race with a worse effect: `frappe/model/meta.py:get_meta` stores meta from the
// request connection in `client_cache` without a Redis TTL (`utils/redis_wrapper.py:ClientCache.set_value`), stale for
// all workers until the next invalidation (OE 2/10). Karat chooses fail-safe (DEV-55): when the L1 is empty, meta is
// loaded through a read view that is certainly newer than the stamp, namely a new transaction in the detached pool
// (`karat_db::detached::pool`, autocommit on the server side, the sqlx BEGIN opens a read transaction whose read view
// forms on its first SELECT, after the stamp), with a double epoch check: the stamp is recorded before loading and the
// value is only stored when the epoch did not change while loading ([`EpochMap::insert`]); otherwise the value is used
// by that request only.
//
// - A request transaction that has already written meta sources ([`karat_core::Tx::has_meta_writes`]) loads through
//   that same transaction (it sees its own uncommitted writes, as upstream) and does not fill the L1
//   ([`Fill::RequestOnly`], the L5-02/M4-D17 pattern of `karat_db::singles::get`). Other writes do not change meta, so
//   their loads stay fresh (K-M6-77); without that, meta that is always first needed after a write (Version, Comment)
//   would be reloaded on every save.
// - A nested load inside a fresh scope (e.g. `is_table` from inside `load_meta`) uses the same fresh transaction
//   and the stamp of the outermost scope, without a second detached connection (the detached pool is bounded).
// - A fresh scope only reads `META_TABLES` and `information_schema`, never a document table: the request may hold the
//   metadata lock of a document table that an ALTER is waiting for, and a detached read behind that ALTER would wait
//   for this very request without MariaDB seeing it (K-M6-98, `loader::check_recent_row`).
// - `ctx.db` is swapped while loading and is always restored, also when the future is cancelled ([`FreshRead`] `Drop`).
//
// The same pattern applies to other caches that are filled from the DB and then dropped across processes after commit
// (the user and role caches of S17, K-M5-31): take a marker before loading, load through a new transaction in the
// detached pool when the request transaction has not written yet, and do not store when the marker changed.

/// Marker of a fresh loading scope in `ctx.ext`: the `Meta` epoch stamp taken before the fresh transaction was opened.
#[derive(Debug, Clone, Copy)]
struct FreshScope(EpochStamp);

/// How to store an L1 value that was just loaded ([`FreshRead`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fill {
    /// Store with this stamp; [`EpochMap::insert`] rejects it when the epoch changed since the stamp (the value is then
    /// used by that request only).
    Store(EpochStamp),
    /// Loaded through a request transaction that has already written meta sources: do not fill the L1.
    RequestOnly,
}

/// Read source of an L1 load according to the state of `ctx` (pure function, unit tested).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FreshMode {
    /// Already inside a fresh scope: the same fresh transaction, the outermost stamp.
    Nested(EpochStamp),
    /// The request transaction has already written meta sources.
    OwnWrites,
    /// Open a fresh transaction in the detached pool with a new stamp.
    Fresh,
}

fn fresh_mode(scope: Option<EpochStamp>, has_meta_writes: bool) -> FreshMode {
    match scope {
        Some(stamp) => FreshMode::Nested(stamp),
        None if has_meta_writes => FreshMode::OwnWrites,
        None => FreshMode::Fresh,
    }
}

/// L1 loading scope with a read view that is not older than its stamp (G2D-1). Usage:
/// `let mut fr = FreshRead::begin(ctx); let v = load(fr.ctx()).await; let fill = fr.finish().await;` then store
/// `v` only when `fill` = [`Fill::Store`] (through `EpochMap::insert`, which checks the epoch again).
pub(crate) struct FreshRead<'a> {
    ctx: &'a mut Ctx,
    /// The request transaction that was swapped out (only the outermost scope opens a fresh transaction).
    saved: Option<karat_core::Tx>,
    fill: Fill,
}

impl<'a> FreshRead<'a> {
    pub(crate) fn begin(ctx: &'a mut Ctx) -> Self {
        let scope = ctx.ext.get::<FreshScope>().map(|s| s.0);
        match fresh_mode(scope, ctx.db.has_meta_writes()) {
            FreshMode::Nested(stamp) => Self {
                ctx,
                saved: None,
                fill: Fill::Store(stamp),
            },
            FreshMode::OwnWrites => Self {
                ctx,
                saved: None,
                fill: Fill::RequestOnly,
            },
            FreshMode::Fresh => {
                // Stamp first, then the fresh transaction: its read view forms on the first SELECT after this.
                let stamp = MetaCache::stamp(&ctx.site.epochs);
                let fresh = karat_core::Tx::new(karat_db::detached::pool(&ctx.site))
                    .with_refused_wait(karat_db::detached::REFUSED_WAIT);
                let saved = std::mem::replace(&mut ctx.db, fresh);
                ctx.ext.insert(FreshScope(stamp));
                Self {
                    ctx,
                    saved: Some(saved),
                    fill: Fill::Store(stamp),
                }
            }
        }
    }

    /// `Ctx` for loading (with `ctx.db` = the fresh transaction of the outermost scope).
    pub(crate) fn ctx(&mut self) -> &mut Ctx {
        self.ctx
    }

    /// Close the scope: the fresh transaction is rolled back (read only) and the request transaction is restored.
    pub(crate) async fn finish(mut self) -> Fill {
        if let Some(saved) = self.saved.take() {
            let mut fresh = std::mem::replace(&mut self.ctx.db, saved);
            self.ctx.ext.remove::<FreshScope>();
            // Read-only transaction: a failed rollback means its connection broke, and sqlx does not return a broken
            // connection to the pool. The values already loaded stay valid (their read view is after the stamp), so the
            // error is discarded.
            let _ = fresh.rollback_and_chain().await;
        }
        self.fill
    }
}

impl Drop for FreshRead<'_> {
    /// A future cancelled in the middle of loading: the request transaction is still restored; the fresh transaction is
    /// dropped (sqlx rolls back its connection when it returns to the pool).
    fn drop(&mut self) {
        if let Some(saved) = self.saved.take() {
            drop(std::mem::replace(&mut self.ctx.db, saved));
            self.ctx.ext.remove::<FreshScope>();
        }
    }
}

impl MetaCache {
    /// Current `Meta` epoch marker; taken before loading from the DB.
    pub(crate) fn stamp(epochs: &CacheEpochs) -> EpochStamp {
        epochs.stamp(CacheKind::Meta)
    }

    pub(crate) fn meta(&self, epochs: &CacheEpochs, doctype: &str) -> Option<Arc<DocMeta>> {
        self.meta.get(epochs, doctype)
    }

    /// Store meta under the key `meta.name` (`get_meta`: `doctype_meta::{meta.name}`).
    pub(crate) fn set_meta(&self, epochs: &CacheEpochs, stamp: EpochStamp, meta: Arc<DocMeta>) {
        self.meta.insert(epochs, stamp, meta.name.clone(), meta);
    }

    /// Cached form meta: [`FormEntry::Shared`] is assembled again (plain meta + form `links` + shared assets).
    pub(crate) fn form(&self, epochs: &CacheEpochs, doctype: &str) -> Option<Arc<FormMeta>> {
        Some(self.form.get(epochs, doctype)?.form())
    }

    /// Store form meta under the key `form.meta.name` (canonical name, review G3 D-1). When the plain meta in the L1
    /// (`doctype_meta::<meta.name>`) equals the form's meta except for `links`, the entry only refers to that meta
    /// (B5); otherwise the whole form is stored.
    pub(crate) fn set_form(&self, epochs: &CacheEpochs, stamp: EpochStamp, form: Arc<FormMeta>) {
        let key = form.meta.name.clone();
        let entry = match self.meta.get(epochs, &form.meta.name) {
            Some(base) if same_except_links(&base, &form.meta) => FormEntry::Shared {
                base,
                links: Arc::new(form.meta.links.clone()),
                assets: form.shared_assets().clone(),
            },
            _ => FormEntry::Full(form),
        };
        self.form.insert(epochs, stamp, key, Arc::new(entry));
    }

    pub(crate) fn is_table(&self, epochs: &CacheEpochs) -> Option<Arc<Vec<String>>> {
        self.is_table.get(epochs, IS_TABLE)
    }

    pub(crate) fn set_is_table(
        &self,
        epochs: &CacheEpochs,
        stamp: EpochStamp,
        tables: Arc<Vec<String>>,
    ) {
        self.is_table
            .insert(epochs, stamp, IS_TABLE.to_owned(), tables);
    }

    /// Drop the L1 of this process only: `clear_meta_cache(doctype)` + `doctype_form_meta::<doctype>` + `is_table`
    /// (`None` = everything). Other processes are cleared through [`crate::clear_doctype_cache`].
    pub(crate) fn clear(&self, doctype: Option<&str>) {
        match doctype {
            Some(dt) => {
                self.meta.remove(dt);
                self.form.remove(dt);
            }
            None => {
                self.meta.clear();
                self.form.clear();
            }
        }
        self.is_table.clear();
    }
}

/// L1 entry of form meta (B5).
pub(crate) enum FormEntry {
    /// The same plain meta as the meta that built the form, except `links`.
    Shared {
        base: Arc<DocMeta>,
        /// Form `links` rows (with `added` from `FormMeta.load_dashboard`).
        links: Arc<Vec<MetaRow>>,
        assets: Assets,
    },
    /// Whole form (the plain meta in the L1 differs or is absent).
    Full(Arc<FormMeta>),
}

impl FormEntry {
    /// [`FormMeta`] of this entry. `Shared`: a new meta tree from `base` with the form `links`; the assets are shared.
    fn form(&self) -> Arc<FormMeta> {
        match self {
            FormEntry::Full(f) => f.clone(),
            FormEntry::Shared {
                base,
                links,
                assets,
            } => {
                // Complete field list (without `..`): a new DocMeta field must be decided on here.
                let DocMeta {
                    name,
                    attrs,
                    fields,
                    permissions,
                    actions,
                    links: _,
                    states,
                    extra_attrs,
                    is_large_table,
                    table_columns,
                } = &**base;
                let meta = DocMeta {
                    name: name.clone(),
                    attrs: attrs.clone(),
                    fields: fields.clone(),
                    permissions: permissions.clone(),
                    actions: actions.clone(),
                    links: (**links).clone(),
                    states: states.clone(),
                    extra_attrs: extra_attrs.clone(),
                    is_large_table: *is_large_table,
                    table_columns: table_columns.clone(),
                };
                Arc::new(FormMeta::from_shared(Arc::new(meta), assets.clone()))
            }
        }
    }
}

/// `a` and `b` are equal except for `links` (complete field list, without `..`).
fn same_except_links(a: &DocMeta, b: &DocMeta) -> bool {
    let DocMeta {
        name,
        attrs,
        fields,
        permissions,
        actions,
        links: _,
        states,
        extra_attrs,
        is_large_table,
        table_columns,
    } = a;
    *name == b.name
        && *attrs == b.attrs
        && *fields == b.fields
        && *permissions == b.permissions
        && *actions == b.actions
        && *states == b.states
        && *extra_attrs == b.extra_attrs
        && *is_large_table == b.is_large_table
        && *table_columns == b.table_columns
}

fn cache_err(e: CacheError) -> MetaError {
    MetaError::Frappe(FrappeError::from(e))
}

/// `metadata_version` for boot (`sessions.py:get`): `client_cache.get_value("metadata_version")`, or
/// [`reset_metadata_version`] when empty. Stored in the Karat Redis, so it is the same for all processes of this site
/// and survives a Karat restart (S-BOOT-24 removed). Redis unreachable: a new hash on every call, as upstream (`get`
/// and `set` are swallowed).
pub async fn metadata_version(site: &Site) -> Result<String, MetaError> {
    match site
        .cache
        .get::<Json>(METADATA_VERSION)
        .await
        .map_err(cache_err)?
    {
        Some(Json::String(v)) if !v.is_empty() => Ok(v),
        _ => reset_metadata_version(site).await,
    }
}

/// `cache_manager.py:reset_metadata_version`: a new `frappe.generate_hash()` (56 hex) in `metadata_version`.
pub async fn reset_metadata_version(site: &Site) -> Result<String, MetaError> {
    let v = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    site.cache
        .set(METADATA_VERSION, &v, None)
        .await
        .map_err(cache_err)?;
    Ok(v)
}

/// `frappe.clear_cache(doctype=doctype)` (`cache_manager.py:clear_cache` 306-308: `clear_doctype_cache(doctype)` then
/// `reset_metadata_version`):
///
/// 1. `_clear_doctype_cache_from_redis(doctype)` now ([`clear_doctype_cache_from_redis`]).
/// 2. `db.after_commit.add(...)` and `db.after_rollback.add(...)` (`cache_manager.py` 141-143): step 1 is repeated
///    after commit and after rollback through
///    [`Invalidate::DoctypeCache`](karat_core::after_commit::Invalidate::DoctypeCache) (M5-D11 a).
/// 3. `reset_metadata_version`.
/// 4. `doctype == "DocType"`: `_SITE_CACHE.clear()` and `client_cache.clear_cache()` = the `All` epoch goes up.
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: &str) -> Result<(), MetaError> {
    clear_doctype_cache_from_redis(ctx, Some(doctype)).await?;
    queue_repeat(ctx, Some(doctype));
    reset_metadata_version(&ctx.site.clone()).await?;
    if doctype == "DocType" {
        ctx.site.epochs.bump(CacheKind::All);
    }
    Ok(())
}

/// `cache_manager.py:clear_doctype_cache()` without a DocType (called by `clear_global_cache`): the Redis part of all
/// DocTypes, then the repeat after commit and rollback (M5-D11 a). Without `reset_metadata_version`.
pub async fn clear_doctype_cache_all(ctx: &mut Ctx) -> Result<(), MetaError> {
    clear_doctype_cache_from_redis(ctx, None).await?;
    queue_repeat(ctx, None);
    Ok(())
}

/// Queue the repeat after commit and after rollback (body [`repeat_doctype_cache`] in the bridge).
fn queue_repeat(ctx: &mut Ctx, doctype: Option<&str>) {
    use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
    register_hooks();
    let inv = Invalidate::DoctypeCache(doctype.map(str::to_owned));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

/// `cache_manager.py:_clear_doctype_cache_from_redis(doctype)` (146-195), without queueing:
///
/// - `doctype`: for `doctype`, every `parent` of a Table/Table MultiSelect DocField with `options = doctype`, then
///   every `dt` of a Table Custom Field with `options = doctype`: `clear_document_cache` (Singles in
///   [`karat_db::singles`]), `client_cache.delete_keys("*{dt}*")` (case-sensitive Redis glob: all site keys that
///   **contain** that name, including `insert_queue_for_<dt>`; Karat queue/scheduler keys [`KARAT_RESERVED_KEYS`],
///   which upstream keeps outside the site keyspace, are skipped), `hdel_names(doctype_cache_keys, dt)`,
///   `clear_meta_cache(dt)`; then `notification_count:<doctype>`.
/// - `None`: the whole `doctype_cache_keys` hashes, the keys `document_cache::*`, `table_columns::*`,
///   `<doctype>_map::*` (`wildcard_keys`), `clear_meta_cache()` (`doctype_meta::*`).
/// - Both: `clear_notification_cache` (`notifications::*`), `is_table`, `doctype_modules`.
///
/// The L1 of this process is dropped (epoch `Meta`, plus `Singles` for `None` because of `document_cache::*`), then
/// `Meta` and `Singles` invalidation messages are published to the channel `<db_name>|karat:invalidate` so that the L1
/// of other Karat processes is emptied too (FR-META-3, M2-D4).
pub async fn clear_doctype_cache_from_redis(
    ctx: &mut Ctx,
    doctype: Option<&str>,
) -> Result<(), MetaError> {
    let parents = match doctype {
        Some(dt) => parents_of(ctx, dt, false).await?,
        None => Vec::new(),
    };
    purge(&ctx.site.clone(), doctype, &parents).await
}

/// `parent` of DocFields and `dt` of Custom Fields whose table is `doctype`. `detached`: a repeat after the request
/// transaction has closed reads through the detached pool, so that the request does not open another transaction and
/// hold its connection while an after-commit `Job`, which has its own `Ctx`, waits for a second connection (RF2-1).
async fn parents_of(
    ctx: &mut Ctx,
    doctype: &str,
    detached: bool,
) -> Result<Vec<String>, MetaError> {
    let site = ctx.site.clone();
    let mut parents = Vec::new();
    // `frappe.get_all("DocField", "parent", {fieldtype: ["in", table_fields], options: doctype},
    // ignore_ddl=True)`; the same for Custom Field (not during install). The order has no effect.
    for (table, column) in [("tabDocField", "parent"), ("tabCustom Field", "dt")] {
        let sql = format!(
            "SELECT {} FROM {} WHERE `fieldtype` IN (?, ?) AND `options` = ?",
            karat_db::quote_ident(column),
            karat_db::quote_ident(table)
        );
        let params = [
            Value::from("Table"),
            Value::from("Table MultiSelect"),
            Value::from(doctype),
        ];
        let rows = if detached {
            karat_db::detached::sql(&site, &mut ctx.db, &sql, &params).await
        } else {
            karat_db::sql(&mut ctx.db, &sql, &params).await
        };
        let rows = match rows {
            Ok(rows) => rows,
            // `ignore_ddl=True`: a table that does not exist (during migration) is ignored.
            Err(e) if e.is_missing_table_or_column() => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        for row in rows {
            if let Some(Value::Str(parent)) = row.into_iter().next().map(|(_, v)| v) {
                parents.push(parent);
            }
        }
    }
    Ok(parents)
}

/// The clearing of [`clear_doctype_cache_from_redis`] for `doctype` and its `parents`, or for all DocTypes.
async fn purge(site: &Site, doctype: Option<&str>, parents: &[String]) -> Result<(), MetaError> {
    match doctype {
        Some(doctype) => {
            let targets = std::iter::once(doctype).chain(parents.iter().map(String::as_str));
            for dt in targets {
                karat_db::singles::invalidate(site, dt);
                site.cache
                    .delete_pattern_keep(&format!("*{dt}*"), KARAT_RESERVED_KEYS)
                    .await
                    .map_err(cache_err)?;
                site.cache
                    .hdel_names(&DOCTYPE_CACHE_KEYS, dt)
                    .await
                    .map_err(cache_err)?;
                site.cache
                    .delete(&[&format!("doctype_meta::{dt}")])
                    .await
                    .map_err(cache_err)?;
                of(site).clear(Some(dt));
            }
            site.cache
                .delete(&[&format!("notification_count:{doctype}")])
                .await
                .map_err(cache_err)?;
        }
        None => {
            site.cache
                .delete(&DOCTYPE_CACHE_KEYS)
                .await
                .map_err(cache_err)?;
            for prefix in [
                "document_cache::",
                "table_columns::",
                "assignment_rule_map::",
                "milestone_tracker_map::",
                "document_naming_rule_map::",
                "doctype_meta::",
            ] {
                site.cache.delete_keys(prefix).await.map_err(cache_err)?;
            }
            of(site).clear(None);
        }
    }
    site.cache
        .delete_keys("notifications::")
        .await
        .map_err(cache_err)?;
    site.cache
        .delete(&["is_table", "doctype_modules"])
        .await
        .map_err(cache_err)?;
    site.epochs.bump(CacheKind::Meta);
    if doctype.is_none() {
        site.epochs.bump(CacheKind::Singles);
    }
    let name = doctype.unwrap_or("*");
    for kind in [CacheKind::Meta, CacheKind::Singles] {
        site.cache
            .publish_invalidate(&Invalidation::doctype(kind, name))
            .await
            .map_err(cache_err)?;
    }
    Ok(())
}

/// `global_cache_keys` (`cache_manager.py` 23-57), deleted as they are (`frappe.cache.delete_value`; the key
/// `<doctype>_map::*` is literal here, not a pattern).
const GLOBAL_CACHE_KEYS: [&str; 29] = [
    "app_hooks",
    "installed_apps",
    "all_apps",
    "app_modules",
    "installed_app_modules",
    "module_app",
    "module_installed_app",
    "system_settings",
    "scheduler_events",
    "time_zone",
    "webhooks",
    "active_domains",
    "active_modules",
    "assignment_rule",
    "server_script_map",
    "wkhtmltopdf_version",
    "domain_restricted_doctypes",
    "domain_restricted_pages",
    "sidebar_computed_base",
    "dock_layers",
    "information_schema:counts",
    "db_tables",
    "server_script_autocompletion_items",
    "flow_enabled",
    "assignment_rule_map::*",
    "milestone_tracker_map::*",
    "document_naming_rule_map::*",
    // `website/utils.py:clear_cache()` (`clear_website_cache` without a path).
    "website_generator_routes",
    "website_pages",
];

/// The remaining keys of `website/utils.py:clear_cache()` (other than the two in [`GLOBAL_CACHE_KEYS`]).
const WEBSITE_CACHE_KEYS: [&str; 9] = [
    "website_full_index",
    "languages_with_name",
    "languages",
    "website_404",
    "portal_menu_items",
    "home_page",
    "website_route_rules",
    "doctypes_with_web_view",
    "website_redirects",
];

/// `cache_manager.py:clear_global_cache()` (114-120): `clear_doctype_cache()` ([`clear_doctype_cache_all`]),
/// `clear_website_cache()` (`website/utils.py:clear_cache`: `clear_routing_cache`, `frappe.clear_cache("Guest")` =
/// `clear_user_cache("Guest")`, `delete_page_cache()` = `website_page::*`, website keys), `global_cache_keys`,
/// `bench_cache_keys` (`assets_json` shared by the bench; Karat keeps it in the `Www` L1), `setup_module_map` (module
/// map per process). Every kind of Karat L1 is dropped and announced (`All`): `installed_apps`, `system_settings`, the
/// module map, and the per-process `assets.json` are refreshed too. The app hook `website_clear_cache` exists neither
/// in frappe nor in `karat_fixtures` (M6 app SDK).
pub async fn clear_global_cache(ctx: &mut Ctx) -> Result<(), MetaError> {
    clear_doctype_cache_all(ctx).await?;
    let site = ctx.site.clone();
    let cache = &site.cache;
    // `frappe.clear_cache("Guest")` -> `clear_user_cache("Guest")`.
    cache
        .hdel_names(&USER_CACHE_KEYS, "Guest")
        .await
        .map_err(cache_err)?;
    cache.delete_keys("user:Guest").await.map_err(cache_err)?;
    cache
        .delete(&[
            "defaults::Guest",
            "defaults::__default",
            "defaults::__global",
        ])
        .await
        .map_err(cache_err)?;
    cache
        .delete_keys("website_page::")
        .await
        .map_err(cache_err)?;
    cache.delete(&WEBSITE_CACHE_KEYS).await.map_err(cache_err)?;
    cache.delete(&GLOBAL_CACHE_KEYS).await.map_err(cache_err)?;
    site.epochs.bump(CacheKind::All);
    cache
        .publish_invalidate(&Invalidation::new(CacheKind::All))
        .await
        .map_err(cache_err)?;
    Ok(())
}

/// Full `frappe.clear_cache()` (`cache_manager.py:clear_cache` 311-329): all `<db_name>|*` keys except
/// [`PERSISTENT_CACHE_KEYS`] ([`karat_core::cache::SiteCache::clear_site`]; never `FLUSHALL`),
/// `reset_metadata_version`, the local caches (`frappe.local.cache`, `valid_columns`, `new_doc_templates`),
/// `_SITE_CACHE` and `client_cache.clear_cache()`: every kind of L1 in this process is dropped and announced to other
/// processes (`All`). The app hook `clear_cache` exists neither in frappe nor in `karat_fixtures`.
pub async fn clear_site_cache(ctx: &mut Ctx) -> Result<u64, MetaError> {
    let site = ctx.site.clone();
    let n = site
        .cache
        .clear_site(PERSISTENT_CACHE_KEYS)
        .await
        .map_err(cache_err)?;
    reset_metadata_version(&site).await?;
    of(&site).clear(None);
    site.epochs.bump(CacheKind::All);
    site.cache
        .publish_invalidate(&Invalidation::new(CacheKind::All))
        .await
        .map_err(cache_err)?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str) -> Arc<DocMeta> {
        Arc::new(DocMeta::new(name))
    }

    #[test]
    fn meta_dropped_when_meta_or_all_epoch_rises() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        c.set_meta(&ep, st, meta("KT Simple"));
        c.set_is_table(&ep, st, Arc::new(vec!["KT Child".into()]));
        assert!(c.meta(&ep, "KT Simple").is_some());
        // Case-sensitive lookup: key = meta.name (upstream `doctype_meta::{meta.name}`).
        assert!(c.meta(&ep, "kt simple").is_none());
        ep.bump(CacheKind::Singles);
        assert!(c.meta(&ep, "KT Simple").is_some(), "another kind does not");
        ep.bump(CacheKind::Meta);
        assert!(c.meta(&ep, "KT Simple").is_none());
        assert!(c.is_table(&ep).is_none());

        let st = MetaCache::stamp(&ep);
        c.set_meta(&ep, st, meta("KT Simple"));
        ep.bump(CacheKind::All);
        assert!(c.meta(&ep, "KT Simple").is_none());
    }

    #[test]
    fn value_loaded_while_invalidation_arrives_is_not_stored() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        // An invalidation arrives while the meta is being loaded from the DB.
        ep.bump(CacheKind::Meta);
        c.set_meta(&ep, st, meta("KT Simple"));
        assert!(c.meta(&ep, "KT Simple").is_none());
    }

    #[test]
    fn local_clear_per_doctype() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        c.set_meta(&ep, st, meta("KT Simple"));
        c.set_meta(&ep, st, meta("KT Parent"));
        c.set_is_table(&ep, st, Arc::new(Vec::new()));
        c.clear(Some("KT Simple"));
        assert!(c.meta(&ep, "KT Simple").is_none());
        assert!(c.meta(&ep, "KT Parent").is_some());
        assert!(c.is_table(&ep).is_none());
        c.clear(None);
        assert!(c.meta(&ep, "KT Parent").is_none());
    }

    /// Plain meta and form meta as in `get_form_meta`: form = the same meta with `added` on its `links`.
    fn base_and_form() -> (Arc<DocMeta>, Arc<FormMeta>) {
        let row = |doctype: &str, kv: &[(&str, Value)]| {
            MetaRow::new(
                doctype,
                kv.iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
            )
        };
        let mut m = DocMeta::new("KT Simple");
        m.attrs.insert("name".into(), Value::from("KT Simple"));
        m.attrs
            .insert("module".into(), Value::from("Karat Fixtures"));
        m.fields.push(row(
            "DocField",
            &[
                ("fieldname", Value::from("title")),
                ("permlevel", Value::Int(0)),
            ],
        ));
        m.links.push(row(
            "DocType Link",
            &[
                ("link_doctype", Value::from("KT Child")),
                ("group", Value::Null),
            ],
        ));
        let base = Arc::new(m.clone());
        for l in &mut m.links {
            l.values.insert("added".into(), Value::Int(1));
        }
        let assets = [
            (
                "__js",
                crate::form::Asset::Str("frappe.ui.form.on(...)".into()),
            ),
            ("__assets_loaded", crate::form::Asset::Bool(true)),
        ]
        .into_iter()
        .collect();
        (base, Arc::new(FormMeta::from_parts(Arc::new(m), assets)))
    }

    /// B5: the form meta entry refers to the same plain meta (without a second tree) and its result is exactly the form
    /// that was stored, including `links` with `added` and the `as_dict` output.
    #[test]
    fn form_meta_shares_plain_meta() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        let (base, form) = base_and_form();
        c.set_meta(&ep, st, base.clone());
        c.set_form(&ep, st, form.clone());
        match &*c.form.get(&ep, "KT Simple").unwrap() {
            FormEntry::Shared {
                base: b, assets, ..
            } => {
                assert!(Arc::ptr_eq(b, &base), "the plain meta is shared");
                assert!(
                    Arc::ptr_eq(assets, form.shared_assets()),
                    "the assets are shared"
                );
            }
            FormEntry::Full(_) => panic!("full form although the plain meta is the same"),
        }
        let got = c.form(&ep, "KT Simple").unwrap();
        assert_eq!(*got, *form);
        assert!(got.meta.links.iter().all(|l| l.get("added").is_some()));
        assert!(base.links.iter().all(|l| l.get("added").is_none()));
        assert_eq!(got.to_json(true, &[]), form.to_json(true, &[]));
        assert_eq!(
            got.to_json(false, &["title".into()]),
            form.to_json(false, &["title".into()])
        );
        // Review G3 D-1: form key = the canonical name `meta.name`, not the requested name; one entry per DocType.
        c.set_form(&ep, st, form.clone());
        assert!(c.form(&ep, "kt simple").is_none());
        assert_eq!(c.form.len(&ep), 1);
        // The Meta epoch goes up: the form becomes stale too.
        ep.bump(CacheKind::Meta);
        assert!(c.form(&ep, "KT Simple").is_none());
    }

    /// B5: the plain meta in the L1 is absent or differs in more than `links` (reloaded after the DB changed): the
    /// whole form is stored.
    #[test]
    fn form_meta_whole_when_plain_meta_differs() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        let (base, form) = base_and_form();
        c.set_form(&ep, st, form.clone());
        assert!(matches!(
            &*c.form.get(&ep, "KT Simple").unwrap(),
            FormEntry::Full(_)
        ));
        let mut other = (*base).clone();
        other.attrs.insert("module".into(), Value::from("Lain"));
        c.set_meta(&ep, st, Arc::new(other));
        c.set_form(&ep, st, form.clone());
        let entry = c.form.get(&ep, "KT Simple").unwrap();
        match &*entry {
            FormEntry::Full(f) => assert!(Arc::ptr_eq(f, &form)),
            FormEntry::Shared { .. } => panic!("plain meta with different attrs"),
        }
        assert_eq!(*c.form(&ep, "KT Simple").unwrap(), *form);
        assert!(same_except_links(&base, &form.meta));
        assert!(!same_except_links(&base, &DocMeta::new("KT Simple")));
    }

    /// G2D-1: read source of an L1 load. A nested scope uses the outermost stamp even when the request transaction has
    /// already written (the transaction in use is the fresh one); a request transaction that has written does not fill
    /// the L1.
    #[test]
    fn fresh_mode_selects_read_source() {
        let ep = CacheEpochs::default();
        let st = MetaCache::stamp(&ep);
        assert_eq!(fresh_mode(None, false), FreshMode::Fresh);
        assert_eq!(fresh_mode(None, true), FreshMode::OwnWrites);
        assert_eq!(fresh_mode(Some(st), false), FreshMode::Nested(st));
        assert_eq!(fresh_mode(Some(st), true), FreshMode::Nested(st));
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use karat_core::{RequestHead, SystemClock};
        use std::path::PathBuf;

        /// Wait for the first subscription of the invalidation bus of this site's hub. `karat_db::cache::bus::run`
        /// raises the `All` epoch when the subscription connects (messages before that are not seen), and the hub
        /// connects in a background task from `Sites::get` on. Without waiting, that raise could land in the middle of
        /// the first load of a test under the load of `cargo test --workspace`, so that the double epoch check of G2D-1
        /// (`EpochMap::insert`) correctly refuses to store in the L1 and the test fails falsely ("form stored", 16 Dec
        /// 2026). Limit 10 seconds; without `redis_cache` it does not wait.
        async fn wait_for_bus_connected(sites: &karat_db::Sites, site: &Site) {
            let Some(url) = site.config.str("redis_cache") else {
                return;
            };
            use std::sync::atomic::Ordering;
            let hub = sites.cache_hub(url);
            for _ in 0..200 {
                if hub.stats().connects.load(Ordering::Acquire) > 0 {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("invalidation bus {url} did not connect within 10 seconds");
        }

        /// B5 against a private DB (`KARAT_TEST_SITES`, needs `var/apps`): `get_form_meta` stores an entry that refers
        /// to the plain meta (without a second tree) for core and fixture DocTypes, including one whose `links` were
        /// given `added` (User), and the next hit equals exactly the form that was built.
        #[tokio::test]
        async fn get_form_meta_stores_shared_entry() {
            let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let apps = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
            if !apps.join("frappe/frappe/modules.txt").exists() {
                eprintln!("var/apps does not exist, skipped");
                return;
            }
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            wait_for_bus_connected(&sites, &site).await;
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site.clone(),
                RequestHead::for_test("GET", "/api/method/x", &[]),
                Arc::new(SystemClock),
                ss,
            );
            ctx.set_user("Administrator", Some("System User".into()));
            ctx.ext
                .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
            ctx.ext.insert(Arc::new(karat_http::ServerPaths {
                apps: karat_core::AppFiles::new(apps),
                assets: PathBuf::new().into(),
                sites: PathBuf::new(),
            }));
            let cache = of(&site);
            for dt in [
                "User",
                "KT Simple",
                "KT Parent",
                "KT Child",
                "ToDo",
                "DocType",
            ] {
                cache.clear(Some(dt));
                let built = crate::get_form_meta(&mut ctx, dt).await.unwrap();
                let entry = cache.form.get(&site.epochs, dt).expect("form is stored");
                let FormEntry::Shared { base, .. } = &*entry else {
                    panic!("{dt}: full form, plain meta not shared");
                };
                let meta = crate::get_meta(&mut ctx, dt).await.unwrap();
                assert!(Arc::ptr_eq(base, &meta), "{dt}: the same plain meta");
                let hit = crate::get_form_meta(&mut ctx, dt).await.unwrap();
                assert_eq!(*hit, *built, "{dt}");
                assert_eq!(hit.to_json(true, &[]), built.to_json(true, &[]), "{dt}");
            }
            // Review G3 D-1: letter case/trailing space variants (PAD SPACE collation) use the canonical entry; the
            // number of form L1 entries does not grow and the plain meta is not replaced (same Arc).
            let before = cache.form.len(&site.epochs);
            let base_before = cache.meta(&site.epochs, "KT Simple").unwrap();
            let canon = crate::get_form_meta(&mut ctx, "KT Simple").await.unwrap();
            for v in ["kt simple", "kT sImPlE", "KT Simple  ", "kt simple "] {
                let got = crate::get_form_meta(&mut ctx, v).await.unwrap();
                assert_eq!(*got, *canon, "{v:?}");
                assert_eq!(got.to_json(true, &[]), canon.to_json(true, &[]), "{v:?}");
                assert!(cache.form.get(&site.epochs, v).is_none(), "{v:?}");
            }
            assert_eq!(cache.form.len(&site.epochs), before);
            let base_after = cache.meta(&site.epochs, "KT Simple").unwrap();
            assert!(Arc::ptr_eq(&base_before, &base_after));
            // A variant before the canonical entry exists: the entry is stored under the canonical name.
            cache.clear(Some("KT Parent"));
            crate::get_form_meta(&mut ctx, "kt PARENT").await.unwrap();
            assert!(cache.form.get(&site.epochs, "KT Parent").is_some());
            assert!(cache.form.get(&site.epochs, "kt PARENT").is_none());
            let user = crate::get_form_meta(&mut ctx, "User").await.unwrap();
            assert!(!user.meta.links.is_empty());
            assert!(user.meta.links.iter().all(|l| l.get("added").is_some()));
            ctx.db.rollback_and_chain().await.unwrap();
        }

        /// G2D-1 (K-M5-31): [`FreshRead`] reads through a read view that is newer than the read view of the request
        /// transaction, checks the epoch twice (a stamp before loading, and [`EpochMap::insert`] rejects when the epoch
        /// went up while loading), a nested scope does not open a second transaction, a request transaction that has
        /// already written meta sources loads through itself without filling the L1 (other writes do not count,
        /// K-M6-77), and `ctx.db` is always restored (also when the scope is dropped without `finish`). The test rows
        /// are written to `tabToDo` (not meta data, no shared cache key; A9) and deleted again.
        #[tokio::test]
        async fn fresh_read_new_read_view_and_double_epoch() {
            let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            wait_for_bus_connected(&sites, &site).await;
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let new_ctx = |site: &Arc<Site>| {
                Ctx::new(
                    site.clone(),
                    RequestHead::for_test("GET", "/api/method/x", &[]),
                    Arc::new(SystemClock),
                    ss.clone(),
                )
            };
            let mut ctx = new_ctx(&site);
            let mut writer = new_ctx(&site);
            let name = format!("g2d1-{}", karat_core::random::generate_hash(10).unwrap());
            let count = "SELECT COUNT(*) AS `n` FROM `tabToDo` WHERE `name` = ?";
            let n = |rows: Vec<karat_db::Row>| rows.first().and_then(|r| r.get("n")?.as_i64());
            // The read view of the request transaction forms before the test row is committed.
            let before = karat_db::sql(&mut ctx.db, count, &[Value::from(name.as_str())])
                .await
                .unwrap();
            assert_eq!(n(before), Some(0));
            karat_db::execute(
                &mut writer.db,
                "INSERT INTO `tabToDo` (`name`, `status`, `description`) VALUES (?, 'Open', 'g2d1')",
                &[Value::from(name.as_str())],
            )
            .await
            .unwrap();
            writer.db.commit_and_chain().await.unwrap();
            let request_queries = ctx.db.query_count();

            let ep = site.epochs.clone();
            let stamp = MetaCache::stamp(&ep);
            let mut fr = FreshRead::begin(&mut ctx);
            assert_eq!(fr.fill, Fill::Store(stamp));
            assert_eq!(
                fr.ctx().db.query_count(),
                0,
                "a fresh transaction, not the request transaction"
            );
            let fresh = karat_db::sql(&mut fr.ctx().db, count, &[Value::from(name.as_str())])
                .await
                .unwrap();
            assert_eq!(
                n(fresh),
                Some(1),
                "the fresh read view sees the other commit"
            );
            // Nested: the same fresh transaction, the outermost stamp.
            {
                let mut inner = FreshRead::begin(fr.ctx());
                assert_eq!(inner.fill, Fill::Store(stamp));
                assert_eq!(inner.ctx().db.query_count(), 1);
                assert_eq!(inner.finish().await, Fill::Store(stamp));
            }
            assert!(
                fr.ctx().ext.get::<FreshScope>().is_some(),
                "the outermost scope stays"
            );
            // An invalidation arrives while loading: the scope's stamp is already old, the value is not stored (used by
            // the request only).
            ep.bump(CacheKind::Meta);
            let fill = fr.finish().await;
            assert_eq!(fill, Fill::Store(stamp));
            let c = MetaCache::default();
            if let Fill::Store(st) = fill {
                c.set_meta(&ep, st, Arc::new(DocMeta::new("KT Simple")));
            }
            assert!(
                c.meta(&ep, "KT Simple").is_none(),
                "the double epoch check rejects it"
            );
            // `ctx.db` is restored: the request transaction with its old read view.
            assert_eq!(ctx.db.query_count(), request_queries);
            assert!(ctx.ext.get::<FreshScope>().is_none());
            let old = karat_db::sql(&mut ctx.db, count, &[Value::from(name.as_str())])
                .await
                .unwrap();
            assert_eq!(
                n(old),
                Some(0),
                "the read view of the request transaction does not change"
            );

            // Ordinary write: still a fresh transaction.
            let write_step = |ctx: &mut Ctx, table: &str| {
                let sql = format!("UPDATE `{table}` SET `modified` = `modified` WHERE 0");
                ctx.db.record_query(&sql, std::time::Duration::ZERO, true);
            };
            write_step(&mut ctx, "tabToDo");
            let fr = FreshRead::begin(&mut ctx);
            assert!(matches!(fr.fill, Fill::Store(_)));
            assert!(matches!(fr.finish().await, Fill::Store(_)));
            // A request transaction that has already written meta sources: loaded through itself, the L1 is not filled.
            write_step(&mut ctx, "tabCustom Field");
            let mut fr = FreshRead::begin(&mut ctx);
            assert_eq!(fr.fill, Fill::RequestOnly);
            assert_eq!(fr.ctx().db.query_count(), request_queries + 3);
            assert_eq!(fr.finish().await, Fill::RequestOnly);
            ctx.db.rollback_and_chain().await.unwrap();

            // Future cancelled in the middle of a scope: `Drop` restores the request transaction.
            let queries = ctx.db.query_count();
            drop(FreshRead::begin(&mut ctx));
            assert_eq!(ctx.db.query_count(), queries);
            assert!(ctx.ext.get::<FreshScope>().is_none());

            karat_db::execute(
                &mut writer.db,
                "DELETE FROM `tabToDo` WHERE `name` = ?",
                &[Value::from(name.as_str())],
            )
            .await
            .unwrap();
            writer.db.commit_and_chain().await.unwrap();
        }
    }

    /// K-M6-77, K-M6-98: inside a fresh scope the meta loader only reads [`karat_core::tx::META_TABLES`] and
    /// `information_schema`, for every DocType on the site. Nothing inside it reads through the detached pool, so that
    /// the loader does not wait for a second detached connection.
    #[tokio::test]
    async fn meta_sources_registered() {
        use karat_core::tx::{META_TABLES, TxEvent};
        let Some(mut ctx) = db_ctx("sumber").await else {
            return;
        };
        let names = karat_db::sql(&mut ctx.db, "SELECT `name` FROM `tabDocType`", &[])
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        assert!(names.len() > 300, "{}", names.len());
        let mut tables_read = std::collections::BTreeSet::new();
        for row in &names {
            let doctype = row["name"].as_str().unwrap();
            let mut fr = FreshRead::begin(&mut ctx);
            fr.ctx().db.start_recording();
            crate::loader::load_sources(fr.ctx(), doctype)
                .await
                .unwrap();
            crate::is_table(fr.ctx(), doctype).await.unwrap();
            let events = fr.ctx().db.stop_recording();
            fr.finish().await;
            for e in events {
                let sql = match e {
                    TxEvent::Statement { sql, write } => {
                        assert!(!write, "{doctype}: {sql}");
                        sql
                    }
                    TxEvent::Detached { sql } => panic!("{doctype}: detached read {sql}"),
                    TxEvent::Begin | TxEvent::Commit | TxEvent::Rollback => continue,
                };
                if sql.contains("information_schema") {
                    continue;
                }
                let tables: Vec<&str> = sql.split('`').filter(|t| t.starts_with("tab")).collect();
                assert!(!tables.is_empty(), "{doctype}: unrecognized table: {sql}");
                for t in tables {
                    assert!(
                        META_TABLES.contains(&t),
                        "{doctype}: {t} outside META_TABLES: {sql}"
                    );
                    tables_read.insert(t.to_owned());
                }
            }
        }
        let registered = META_TABLES.iter().map(|t| (*t).to_owned()).collect();
        assert_eq!(tables_read, registered);
    }

    /// Administrator Ctx on a private DB (`KARAT_TEST_SITES`) with a random Redis prefix per test (rule A9 of the
    /// opening review: tests that touch shared cache keys use their own prefix) and its own epochs; None = skipped.
    async fn db_ctx(tag: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let suffix = karat_core::random::generate_hash(8).ok()?;
        let prefix = format!("{}_t{tag}{suffix}", site.cache.db_name());
        let isolated = Site::new(
            site.name.clone(),
            site.config.clone(),
            site.pool.clone(),
            karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix),
            Arc::new(CacheEpochs::default()),
        );
        let mut ctx = Ctx::new(
            Arc::new(isolated),
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    async fn exists(ctx: &Ctx, key: &str) -> bool {
        ctx.site.cache.exists(key).await.unwrap_or(false)
    }

    /// Run the after-commit items that are ready through the `karat-http` runner (arm `Invalidate::DoctypeCache`).
    async fn run_ready(ctx: &mut Ctx) {
        let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
        karat_http::after_commit::run_ready(ctx, &make).await;
    }

    /// M5-D11 a: `clear_doctype_cache` drops the keys now (without the Karat queue keys), then queues the repeat
    /// for commit and rollback; the repeat drops keys that were refilled in between.
    #[tokio::test]
    async fn clear_doctype_cache_repeated_after_commit_and_rollback() {
        let Some(mut ctx) = db_ctx("dt").await else {
            return;
        };
        let cache = ctx.site.cache.clone();
        for k in [
            "x::KT Simple::1",
            "karat:jobs:job:s||KT Simple-1",
            "doctype_meta::KT Simple",
        ] {
            cache.set(k, &1, None).await.unwrap();
        }
        clear_doctype_cache(&mut ctx, "KT Simple").await.unwrap();
        assert!(!exists(&ctx, "x::KT Simple::1").await);
        assert!(!exists(&ctx, "doctype_meta::KT Simple").await);
        assert!(exists(&ctx, "karat:jobs:job:s||KT Simple-1").await);
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 2);
        // Another process refills before the commit; the commit and then the runner drop it again.
        cache.set("x::KT Simple::2", &1, None).await.unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        run_ready(&mut ctx).await;
        assert!(!exists(&ctx, "x::KT Simple::2").await);
        // A rollback repeats too.
        clear_doctype_cache(&mut ctx, "KT Simple").await.unwrap();
        cache.set("x::KT Simple::3", &1, None).await.unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        run_ready(&mut ctx).await;
        assert!(!exists(&ctx, "x::KT Simple::3").await);
        assert!(exists(&ctx, "karat:jobs:job:s||KT Simple-1").await);
        cache.clear_site(&[]).await.unwrap();
    }

    /// M5-D11 b: `clear_global_cache` (global keys, website, Guest, all DocTypes) and `clear_site_cache`
    /// (`frappe.clear_cache()`: all keys of this DB except the persistent patterns, including the Karat job queue).
    #[tokio::test]
    async fn clear_global_and_site_does_not_delete_queue() {
        let Some(mut ctx) = db_ctx("gl").await else {
            return;
        };
        let cache = ctx.site.cache.clone();
        for k in [
            "installed_apps",
            "website_page::about",
            "document_cache::KT Single::KT Single",
            "lain_tetap",
            "rl:limited",
            "insert_queue_for_Route History",
            "karat:jobs:queue:default",
            "karat:sched:leader",
            "user_lain",
        ] {
            cache.set(k, &1, None).await.unwrap();
        }
        cache.hset("roles", "Guest", &1).await.unwrap();
        cache
            .hset("roles", "user_limited@example.com", &1)
            .await
            .unwrap();
        let before = ctx.site.epochs.stamp(CacheKind::InstalledApps);
        clear_global_cache(&mut ctx).await.unwrap();
        for k in [
            "installed_apps",
            "website_page::about",
            "document_cache::KT Single::KT Single",
        ] {
            assert!(!exists(&ctx, k).await, "{k}");
        }
        assert!(!ctx.site.epochs.is_current(CacheKind::InstalledApps, before));
        assert!(cache.hget::<i64>("roles", "Guest").await.unwrap().is_none());
        assert_eq!(
            cache
                .hget::<i64>("roles", "user_limited@example.com")
                .await
                .unwrap(),
            Some(1)
        );
        assert!(exists(&ctx, "lain_tetap").await, "not a global key");
        let n = clear_site_cache(&mut ctx).await.unwrap();
        assert!(n >= 3, "{n}");
        for k in ["lain_tetap", "user_lain", "roles"] {
            assert!(!exists(&ctx, k).await, "{k}");
        }
        for k in [
            "rl:limited",
            "insert_queue_for_Route History",
            "karat:jobs:queue:default",
            "karat:sched:leader",
        ] {
            assert!(exists(&ctx, k).await, "{k}");
        }
        cache.clear_site(&[]).await.unwrap();
    }
}
