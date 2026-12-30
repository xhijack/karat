//! Loads and caches the effective meta (FR-META-1, FR-META-4).
//!
//! Port of `frappe/model/meta.py` (`get_meta`, `Meta.process`, `sort_fields`, ...), `frappe/desk/form/meta.py`
//! (`FormMeta`), `frappe/desk/form/load.py:get_meta_bundle`, and `frappe/model/utils/user_settings.py`.
//! The whitelisted endpoints (`getdoctype`, `get_list_settings`, `user_settings.get/save`) are in `karat-desk`.
//!
//! Interface for other stages:
//!
//! - [`get_meta`]: `frappe.get_meta(doctype)` (L1 per process with epochs, FR-META-3).
//! - [`clear_doctype_cache`]: `frappe.clear_cache(doctype=...)`, clears all processes through Redis pub/sub;
//!   [`metadata_version`]/[`reset_metadata_version`] in the Karat Redis.
//! - [`get_form_meta`] and [`get_meta_bundle`]: `FormMeta`/`get_meta_bundle` for `getdoctype` and
//!   `boot.docs` (Page meta + Has Role).
//! - [`get_parent_dt`], [`is_table`].
//! - [`user_settings`]: `get_user_settings`/`update_user_settings` (also used by reportview's `save_user_settings`).

pub mod cache;
pub mod cast;
pub mod dashboard;
mod error;
pub mod form;
pub mod include;
pub mod loader;
pub mod modules;
pub mod query_env;
pub mod schema;
pub mod sort;
pub mod user_settings;
mod workflow;

pub use cache::{METADATA_VERSION, clear_doctype_cache, metadata_version, reset_metadata_version};
pub use error::MetaError;
pub use form::{Asset, FormMeta};

use karat_core::{Ctx, DocMeta, Site, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// This crate registers no methods; the meta endpoints are in `karat-desk` (`karat_desk::register`). Installs the cache
/// clearing bridge `karat_http::after_commit_cache` (M5-D11, S7).
pub fn register(reg: &mut karat_http::Registry) {
    cache::register_hooks();
    user_settings::register(reg);
}

/// `frappe.get_meta(doctype, cached=True)`: from the per-site cache, or loaded and then stored under the key
/// `meta.name`.
pub async fn get_meta(ctx: &mut Ctx, doctype: &str) -> Result<Arc<DocMeta>, MetaError> {
    if let Some(m) = cache::of(&ctx.site).meta(&ctx.site.epochs, doctype) {
        return Ok(m);
    }
    get_meta_uncached(ctx, doctype).await
}

/// `frappe.get_meta(doctype, cached=False)`: always read from the DB, the result is still stored in the cache.
///
/// G2D-1 (K-M5-31, DEV-55): read through a read view that is newer than the epoch stamp ([`cache::FreshRead`]: a fresh
/// transaction in the detached pool, or the request transaction when it has already written meta sources, K-M6-77) and
/// stored in the L1 only when the epoch did not change while loading; meta from a request transaction read view that is
/// older than the last invalidation never enters the L1.
pub async fn get_meta_uncached(ctx: &mut Ctx, doctype: &str) -> Result<Arc<DocMeta>, MetaError> {
    let (meta, fill) = load_meta_fresh(ctx, doctype).await?;
    let meta = Arc::new(meta);
    if let cache::Fill::Store(stamp) = fill {
        cache::of(&ctx.site).set_meta(&ctx.site.epochs, stamp, meta.clone());
    }
    Ok(meta)
}

/// `loader::load_meta` with the meta sources read inside [`cache::FreshRead`] (G2D-1): the meta and how to store it in
/// the L1. The age of the rows in its document table is read after that scope is closed ([`loader::check_recent_row`]).
async fn load_meta_fresh(
    ctx: &mut Ctx,
    doctype: &str,
) -> Result<(DocMeta, cache::Fill), MetaError> {
    let mut fr = cache::FreshRead::begin(ctx);
    let meta = loader::load_sources(fr.ctx(), doctype).await;
    let fill = fr.finish().await;
    let mut meta = meta?;
    loader::check_recent_row(ctx, &mut meta).await?;
    Ok((meta, fill))
}

/// `frappe.desk.form.meta.get_meta(doctype)`: `FormMeta` from the cache `doctype_form_meta::<doctype>`, or built
/// from meta just read from the DB. With `developer_mode` it is not cached and uses the cached meta.
///
/// Review G3 D-1: the form L1 uses the canonical name `meta.name` as its key, not the requested name. Upstream uses the
/// requested name, but its L1 per worker is a bounded `ClientCache` (`utils/redis_wrapper.py`: 1024 keys FIFO, local
/// TTL 600 s); Karat's L1 ([`karat_core::cache::EpochMap`]) is unbounded, so the endless letter case/trailing space
/// variants of a DocType name (collation `utf8mb4_unicode_ci` PAD SPACE) would pile up a meta tree per variant. The
/// contents of `FormMeta` depend only on the meta (canonical name), so the response does not change; a variant that is
/// not the canonical name reads the meta from the DB every time (one `load_meta`, like [`get_meta`] for a variant) and
/// then uses the canonical entry. Upstream's variant keys are not dropped by `clear_doctype_cache(dt)`
/// (`delete_keys("*{dt}*")` is case-sensitive); Karat is always fresh (DEV-22).
pub async fn get_form_meta(ctx: &mut Ctx, doctype: &str) -> Result<Arc<FormMeta>, MetaError> {
    let cache = cache::of(&ctx.site);
    let epochs = ctx.site.epochs.clone();
    if ctx.site.config.truthy("developer_mode") {
        let stamp = cache::MetaCache::stamp(&epochs);
        // `get_meta` with the way to store it in the L1 (G2D-1): an L1 hit is valid for `stamp`; a miss is loaded
        // fresh.
        let (meta, fill) = match cache.meta(&epochs, doctype) {
            Some(m) => (m, cache::Fill::Store(stamp)),
            None => {
                let (m, fill) = load_meta_fresh(ctx, doctype).await?;
                let m = Arc::new(m);
                if let cache::Fill::Store(s) = fill {
                    cache.set_meta(&epochs, s, m.clone());
                }
                (m, fill)
            }
        };
        let form = Arc::new(form::build(ctx, (*meta).clone()).await?);
        // Upstream mutates the link documents of the cached meta (attribute `added`); store the meta that FormMeta
        // produced.
        if let cache::Fill::Store(s) = fill {
            cache.set_meta(&epochs, s, form.meta.clone());
        }
        return Ok(form);
    }
    if let Some(f) = cache.form(&epochs, doctype) {
        return Ok(f);
    }
    // G2D-1: meta from a read view that is newer than the stamp ([`load_meta_fresh`]). The other parts of the form
    // (`form::build`: scripts, print formats, workflow, dashboard) are still read through the request transaction,
    // because `form::build` uses its own detached reads (`installed_apps`, site hooks), which would wait for a second
    // detached connection inside a fresh scope; those parts are not permission data.
    let (meta, fill) = load_meta_fresh(ctx, doctype).await?;
    if meta.name != doctype
        && let Some(f) = cache.form(&epochs, &meta.name)
    {
        return Ok(f);
    }
    // `FormMeta(doctype, cached=False)` calls `frappe.get_meta(doctype, cached=False)`, which stores the meta in the
    // cache (L2 Redis, pickle) **before** `load_dashboard` mutates the `links` rows (`added`). Steady-state behaviour
    // of the oracle: plain meta (REST v2 `doctype/<dt>/meta`, `get_meta` of other consumers) without `added`, form meta
    // with `added` (docs/m2/meta.md 2.5, gaps V14). The L1 of the upstream process that built it holds the same object
    // (with `added`) for 600 seconds at most; Karat does not replicate that window.
    if let cache::Fill::Store(stamp) = fill {
        cache.set_meta(&epochs, stamp, Arc::new(meta.clone()));
    }
    // `form::build` reads Client Script, Print Format, and Workflow through the request transaction: a form from a
    // transaction that has already written is not stored, whatever it wrote; neither is a form from a transaction that
    // was already open before the last invalidation, because its read view may be older than the announced change
    // (K-M6-111, DEV-55).
    let own_writes = ctx.db.has_writes();
    let old_view = epochs
        .stamp_for(karat_core::cache::CacheKind::Meta, &ctx.db)
        .is_none();
    let form = Arc::new(form::build(ctx, meta).await?);
    if let cache::Fill::Store(stamp) = fill
        && !own_writes
        && !old_view
    {
        cache.set_form(&epochs, stamp, form.clone());
    }
    Ok(form)
}

/// `frappe/desk/form/load.py:get_meta_bundle(doctype)`: the form meta of the DocType and then of every child table
/// (Table/Table MultiSelect fields, in field order), `as_dict(no_nulls=True)`. Link target DocTypes are not included.
pub async fn get_meta_bundle(ctx: &mut Ctx, doctype: &str) -> Result<Vec<Json>, MetaError> {
    let form = get_form_meta(ctx, doctype).await?;
    // `FormMeta.as_dict`: `masked_fields` per session user (`Meta.get_masked_fields`, through `PermBridge`).
    let masked = karat_http::bridge::masked_fields(ctx, &form.meta, None).await?;
    let mut bundle = vec![Json::Object(form.to_json(true, &masked))];
    let children: Vec<String> = form
        .meta
        .fields
        .iter()
        .filter(|df| karat_core::meta::is_table_fieldtype(df.fieldtype()))
        .map(|df| df.options().unwrap_or_default().to_owned())
        .collect();
    for child in children {
        let child_form = get_form_meta(ctx, &child).await?;
        // `as_dict(no_nulls=True, parenttype=doctype)`: parenttype only affects `masked_fields` (mask permission
        // from the parent's DocPerm).
        let masked =
            karat_http::bridge::masked_fields(ctx, &child_form.meta, Some(doctype)).await?;
        bundle.push(Json::Object(child_form.to_json(true, &masked)));
    }
    Ok(bundle)
}

/// `frappe.is_table(doctype)`: the name is in the list of DocTypes with `istable=1` (cache `is_table`, case-sensitive).
pub async fn is_table(ctx: &mut Ctx, doctype: &str) -> Result<bool, MetaError> {
    let cache = cache::of(&ctx.site);
    let epochs = ctx.site.epochs.clone();
    let tables = match cache.is_table(&epochs) {
        Some(t) => t,
        None => {
            // G2D-1: a fresh read view like `get_meta_uncached` (also from inside a nested `load_meta`).
            let mut fr = cache::FreshRead::begin(ctx);
            let rows = karat_db::sql(
                &mut fr.ctx().db,
                "SELECT `name` FROM `tabDocType` WHERE `istable` = 1",
                &[],
            )
            .await;
            let fill = fr.finish().await;
            let rows = rows?;
            let names: Vec<String> = rows
                .into_iter()
                .filter_map(|r| match r.get("name") {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                })
                .collect();
            let names = Arc::new(names);
            if let cache::Fill::Store(stamp) = fill {
                cache.set_is_table(&epochs, stamp, names.clone());
            }
            names
        }
    };
    Ok(tables.iter().any(|t| t == doctype))
}

/// `frappe.model.meta.get_parent_dt(dt)`: the parent DocType that has a Table field to `dt` (the DocField with the
/// latest `creation`; Custom Fields are not searched). `""` when `dt` is not a child table or is not used.
pub async fn get_parent_dt(ctx: &mut Ctx, doctype: &str) -> Result<String, MetaError> {
    if !is_table(ctx, doctype).await? {
        return Ok(String::new());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent` FROM `tabDocField` WHERE `fieldtype` IN (?, ?) AND `options` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        &[
            Value::from("Table"),
            Value::from("Table MultiSelect"),
            Value::from(doctype),
        ],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| match r.get("parent") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default())
}

/// Drop the meta and form meta L1 of this process only, for one DocType or all of them (no Redis, no publish).
/// A DocType change uses [`clear_doctype_cache`], which also clears other processes (FR-META-3).
pub fn clear_cache(site: &Site, doctype: Option<&str>) {
    cache::of(site).clear(doctype);
}
