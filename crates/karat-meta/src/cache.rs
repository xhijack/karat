//! Cache meta per site: L1 per proses yang diinvalidasi lintas proses (FR-META-3, M2-D4).
//!
//! Padanan `frappe.client_cache` (`utils/redis_wrapper.py:ClientCache`) untuk `doctype_meta::<dt>`,
//! `doctype_form_meta::<dt>`, dan `is_table`. Upstream menyimpan L2 di Redis (pickle) dan L1 per proses yang
//! dibuang lewat `CLIENT TRACKING`; Karat hanya meniru efeknya (M2-D4): L1 per proses ([`EpochMap`] jenis
//! [`CacheKind::Meta`]) yang dianggap kosong begitu epoch `Meta` atau `All` DB ini naik, yaitu saat
//! [`crate::clear_doctype_cache`] di proses mana pun mem-publish ke kanal `<db_name>|karat:invalidate` atau saat
//! bus pub/sub tersambung ulang. Tanpa L2 untuk meta dan form meta (DEV-22).
//!
//! Pengisi L1 mengambil [`EpochStamp`] **sebelum** memuat dari DB ([`MetaCache::stamp`]); nilai yang dimuat
//! selagi invalidasi tiba tidak disimpan ([`EpochMap::insert`]).
//!
//! B5 (NFR-2 memori, K-G1-1): form meta adalah meta yang sama dengan `doctype_meta::<dt>` ditambah baris `links`
//! ber-`added` (`FormMeta.load_dashboard`) dan aset. Entri L1 form meta ([`FormEntry::Shared`]) tidak menyimpan pohon
//! [`DocMeta`] kedua: ia memegang `Arc` meta biasa yang sama, baris `links` form, dan aset (`Arc`), lalu
//! [`MetaCache::form`] merakit [`FormMeta`] baru per hit. Memori kasus terburuk M4 (`getdoctype` semua DocType)
//! turun sebesar pohon meta kedua; biaya per hit satu salinan pohon meta sementara. Bila meta biasa di L1 bukan meta
//! pembangun form (selain `links`), entri menyimpan form utuh ([`FormEntry::Full`]), seperti sebelum B5.

use crate::error::MetaError;
use crate::form::{Assets, FormMeta};
use karat_core::cache::{
    CLIENT_CACHE_LIMITS, CacheEpochs, CacheError, CacheKind, EpochMap, EpochStamp, Invalidation,
    KARAT_RESERVED_KEYS, PERSISTENT_CACHE_KEYS, USER_CACHE_KEYS,
};
use karat_core::{Ctx, DocMeta, FrappeError, MetaRow, Site, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// Key tunggal untuk `is_table` di [`EpochMap`].
const IS_TABLE: &str = "is_table";

/// Kunci Redis `metadata_version` (`cache_manager.py:reset_metadata_version`).
pub const METADATA_VERSION: &str = "metadata_version";

/// `cache_manager.py:doctype_cache_keys`: hash yang field-nya nama DocType.
const DOCTYPE_CACHE_KEYS: [&str; 3] = ["last_modified", "linked_doctypes", "workflow"];

pub(crate) struct MetaCache {
    /// `doctype_meta::<meta.name>`.
    meta: EpochMap<Arc<DocMeta>>,
    /// `doctype_form_meta::<meta.name>` (nama kanonik, review G3 D-1: jumlah entri ≤ jumlah DocType; upstream
    /// berkunci nama yang diminta dengan L1 berbatas) (B5: tanpa pohon meta kedua, [`FormEntry`]).
    form: EpochMap<Arc<FormEntry>>,
    /// `is_table`: nama DocType `istable=1`.
    is_table: EpochMap<Arc<Vec<String>>>,
}

impl Default for MetaCache {
    /// L1 meta dan form meta berbatas seperti `ClientCache` upstream (TTL 600 detik, 1.024 kunci, FIFO; M5-D11 c).
    fn default() -> Self {
        Self {
            meta: EpochMap::bounded(CacheKind::Meta, CLIENT_CACHE_LIMITS),
            form: EpochMap::bounded(CacheKind::Meta, CLIENT_CACHE_LIMITS),
            is_table: EpochMap::new(CacheKind::Meta),
        }
    }
}

pub(crate) fn of(site: &Site) -> Arc<MetaCache> {
    // Jembatan pembuangan cache `karat-http` (M5-D11): terpasang begitu proses ini memakai meta site mana pun.
    register_hooks();
    site.ext.get_or_default::<MetaCache>()
}

/// Daftarkan badan pengulangan `clear_doctype_cache` dan `clear_global_cache` di jembatan
/// `karat_http::after_commit_cache` (idempoten; juga dipanggil [`crate::register`]).
pub fn register_hooks() {
    karat_http::after_commit_cache::register_doctype_cache(repeat_doctype_cache);
    karat_http::after_commit_cache::register_global_cache(global_cache_hook);
}

fn repeat_doctype_cache<'a>(
    ctx: &'a mut Ctx,
    doctype: Option<&'a str>,
) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<()>> {
    Box::pin(async move {
        clear_doctype_cache_from_redis(ctx, doctype)
            .await
            .map_err(FrappeError::from)
    })
}

fn global_cache_hook<'a>(
    ctx: &'a mut Ctx,
) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<()>> {
    Box::pin(async move { clear_global_cache(ctx).await.map_err(FrappeError::from) })
}

impl MetaCache {
    /// Penanda epoch `Meta` sekarang; diambil sebelum memuat dari DB.
    pub(crate) fn stamp(epochs: &CacheEpochs) -> EpochStamp {
        epochs.stamp(CacheKind::Meta)
    }

    pub(crate) fn meta(&self, epochs: &CacheEpochs, doctype: &str) -> Option<Arc<DocMeta>> {
        self.meta.get(epochs, doctype)
    }

    /// Simpan meta dengan key `meta.name` (`get_meta`: `doctype_meta::{meta.name}`).
    pub(crate) fn set_meta(&self, epochs: &CacheEpochs, stamp: EpochStamp, meta: Arc<DocMeta>) {
        self.meta.insert(epochs, stamp, meta.name.clone(), meta);
    }

    /// Form meta ber-cache: [`FormEntry::Shared`] dirakit ulang (meta biasa + `links` form + aset bersama).
    pub(crate) fn form(&self, epochs: &CacheEpochs, doctype: &str) -> Option<Arc<FormMeta>> {
        Some(self.form.get(epochs, doctype)?.form())
    }

    /// Simpan form meta dengan key `form.meta.name` (nama kanonik, review G3 D-1). Bila meta biasa di L1
    /// (`doctype_meta::<meta.name>`) sama dengan meta form kecuali `links`, entri hanya merujuk meta itu (B5); selain
    /// itu form utuh disimpan.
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

    /// Buang L1 proses ini saja: `clear_meta_cache(doctype)` + `doctype_form_meta::<doctype>` + `is_table`
    /// (`None` = semuanya). Proses lain dibersihkan lewat [`crate::clear_doctype_cache`].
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

/// Entri L1 form meta (B5).
pub(crate) enum FormEntry {
    /// Meta biasa yang sama dengan meta pembangun form kecuali `links`.
    Shared {
        base: Arc<DocMeta>,
        /// Baris `links` form (ber-`added` dari `FormMeta.load_dashboard`).
        links: Arc<Vec<MetaRow>>,
        assets: Assets,
    },
    /// Form utuh (meta biasa di L1 berbeda atau tidak ada).
    Full(Arc<FormMeta>),
}

impl FormEntry {
    /// [`FormMeta`] entri ini. `Shared`: pohon meta baru dari `base` dengan `links` form; aset dibagi.
    fn form(&self) -> Arc<FormMeta> {
        match self {
            FormEntry::Full(f) => f.clone(),
            FormEntry::Shared {
                base,
                links,
                assets,
            } => {
                // Daftar field lengkap (tanpa `..`): field DocMeta baru harus diputuskan di sini.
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

/// `a` dan `b` sama kecuali `links` (daftar field lengkap, tanpa `..`).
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

/// `metadata_version` untuk boot (`sessions.py:get`): `client_cache.get_value("metadata_version")`, atau
/// [`reset_metadata_version`] bila kosong. Disimpan di Redis Karat sehingga sama untuk semua proses site ini dan
/// bertahan saat Karat restart (S-BOOT-24 dihapus). Redis tidak terjangkau: hash baru setiap panggilan, seperti
/// upstream (`get` dan `set` ditelan).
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

/// `cache_manager.py:reset_metadata_version`: `frappe.generate_hash()` (56 hex) baru di `metadata_version`.
pub async fn reset_metadata_version(site: &Site) -> Result<String, MetaError> {
    let v = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    site.cache
        .set(METADATA_VERSION, &v, None)
        .await
        .map_err(cache_err)?;
    Ok(v)
}

/// `frappe.clear_cache(doctype=doctype)` (`cache_manager.py:clear_cache` 306-308: `clear_doctype_cache(doctype)` lalu
/// `reset_metadata_version`):
///
/// 1. `_clear_doctype_cache_from_redis(doctype)` sekarang ([`clear_doctype_cache_from_redis`]).
/// 2. `db.after_commit.add(...)` dan `db.after_rollback.add(...)` (`cache_manager.py` 141-143): langkah 1 diulang
///    sesudah commit dan sesudah rollback lewat
///    [`Invalidate::DoctypeCache`](karat_core::after_commit::Invalidate::DoctypeCache) (M5-D11 a).
/// 3. `reset_metadata_version`.
/// 4. `doctype == "DocType"`: `_SITE_CACHE.clear()` dan `client_cache.clear_cache()` = epoch `All` dinaikkan.
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: &str) -> Result<(), MetaError> {
    clear_doctype_cache_from_redis(ctx, Some(doctype)).await?;
    queue_repeat(ctx, Some(doctype));
    reset_metadata_version(&ctx.site.clone()).await?;
    if doctype == "DocType" {
        ctx.site.epochs.bump(CacheKind::All);
    }
    Ok(())
}

/// `cache_manager.py:clear_doctype_cache()` tanpa DocType (dipanggil `clear_global_cache`): bagian Redis semua
/// DocType, lalu pengulangan sesudah commit dan rollback (M5-D11 a). Tanpa `reset_metadata_version`.
pub async fn clear_doctype_cache_all(ctx: &mut Ctx) -> Result<(), MetaError> {
    clear_doctype_cache_from_redis(ctx, None).await?;
    queue_repeat(ctx, None);
    Ok(())
}

/// Antre pengulangan sesudah commit dan sesudah rollback (badan [`repeat_doctype_cache`] di jembatan).
fn queue_repeat(ctx: &mut Ctx, doctype: Option<&str>) {
    use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
    register_hooks();
    let inv = Invalidate::DoctypeCache(doctype.map(str::to_owned));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

/// `cache_manager.py:_clear_doctype_cache_from_redis(doctype)` (146-195), tanpa antrean:
///
/// - `doctype`: untuk `doctype`, setiap `parent` DocField Table/Table MultiSelect dengan `options = doctype`, lalu
///   setiap `dt` Custom Field Table dengan `options = doctype`: `clear_document_cache` (Single di
///   [`karat_db::singles`]), `client_cache.delete_keys("*{dt}*")` (glob Redis peka huruf: semua kunci site yang
///   **memuat** nama itu, termasuk `insert_queue_for_<dt>`; kunci antrean/scheduler Karat
///   [`KARAT_RESERVED_KEYS`] yang di upstream ada di luar keyspace site dilewati), `hdel_names(doctype_cache_keys,
///   dt)`, `clear_meta_cache(dt)`; lalu `notification_count:<doctype>`.
/// - `None`: hash `doctype_cache_keys` utuh, kunci `document_cache::*`, `table_columns::*`, `<doctype>_map::*`
///   (`wildcard_keys`), `clear_meta_cache()` (`doctype_meta::*`).
/// - Keduanya: `clear_notification_cache` (`notifications::*`), `is_table`, `doctype_modules`.
///
/// L1 proses ini dibuang (epoch `Meta`, ditambah `Singles` untuk `None` karena `document_cache::*`), lalu pesan
/// invalidasi `Meta` dan `Singles` di-publish ke kanal `<db_name>|karat:invalidate` supaya L1 proses Karat lain ikut
/// kosong (FR-META-3, M2-D4).
pub async fn clear_doctype_cache_from_redis(
    ctx: &mut Ctx,
    doctype: Option<&str>,
) -> Result<(), MetaError> {
    let site = ctx.site.clone();
    match doctype {
        Some(doctype) => {
            let mut targets = vec![doctype.to_owned()];
            // `frappe.get_all("DocField", "parent", {fieldtype: ["in", table_fields], options: doctype},
            // ignore_ddl=True)`; Custom Field sama (bukan saat install). Urutan tidak berpengaruh.
            for (table, column) in [("tabDocField", "parent"), ("tabCustom Field", "dt")] {
                let sql = format!(
                    "SELECT {} FROM {} WHERE `fieldtype` IN (?, ?) AND `options` = ?",
                    karat_db::quote_ident(column),
                    karat_db::quote_ident(table)
                );
                let rows = match karat_db::sql(
                    &mut ctx.db,
                    &sql,
                    &[
                        Value::from("Table"),
                        Value::from("Table MultiSelect"),
                        Value::from(doctype),
                    ],
                )
                .await
                {
                    Ok(rows) => rows,
                    // `ignore_ddl=True`: tabel yang tidak ada (saat migrasi) diabaikan.
                    Err(e) if e.is_missing_table_or_column() => Vec::new(),
                    Err(e) => return Err(e.into()),
                };
                for row in rows {
                    if let Some(Value::Str(parent)) = row.into_iter().next().map(|(_, v)| v) {
                        targets.push(parent);
                    }
                }
            }
            for dt in &targets {
                karat_db::singles::invalidate(&site, dt);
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
                of(&site).clear(Some(dt));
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
            of(&site).clear(None);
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

/// `global_cache_keys` (`cache_manager.py` 23-57), dihapus apa adanya (`frappe.cache.delete_value`; kunci
/// `<doctype>_map::*` di sini literal, bukan pola).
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
    // `website/utils.py:clear_cache()` (`clear_website_cache` tanpa path).
    "website_generator_routes",
    "website_pages",
];

/// Kunci `website/utils.py:clear_cache()` sisa (selain dua di [`GLOBAL_CACHE_KEYS`]).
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
/// `clear_user_cache("Guest")`, `delete_page_cache()` = `website_page::*`, kunci website), `global_cache_keys`,
/// `bench_cache_keys` (`assets_json` bersama bench; Karat menyimpannya di L1 `Www`), `setup_module_map` (peta modul
/// per proses). L1 Karat semua jenis dibuang dan diumumkan (`All`): `installed_apps`, `system_settings`, peta modul,
/// dan `assets.json` per proses ikut segar. Hook `website_clear_cache` app tidak ada di frappe maupun
/// `karat_fixtures` (SDK app M6).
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

/// `frappe.clear_cache()` penuh (`cache_manager.py:clear_cache` 311-329): semua kunci `<db_name>|*` kecuali
/// [`PERSISTENT_CACHE_KEYS`] ([`karat_core::cache::SiteCache::clear_site`]; tidak pernah `FLUSHALL`),
/// `reset_metadata_version`, cache lokal (`frappe.local.cache`, `valid_columns`, `new_doc_templates`), `_SITE_CACHE` dan
/// `client_cache.clear_cache()`: L1 semua jenis proses ini dibuang dan diumumkan ke proses lain (`All`). Hook
/// `clear_cache` app tidak ada di frappe maupun `karat_fixtures`.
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
    fn meta_dibuang_saat_epoch_meta_atau_all_naik() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        c.set_meta(&ep, st, meta("KT Simple"));
        c.set_is_table(&ep, st, Arc::new(vec!["KT Child".into()]));
        assert!(c.meta(&ep, "KT Simple").is_some());
        // Lookup peka huruf: key = meta.name (upstream `doctype_meta::{meta.name}`).
        assert!(c.meta(&ep, "kt simple").is_none());
        ep.bump(CacheKind::Singles);
        assert!(c.meta(&ep, "KT Simple").is_some(), "jenis lain tidak");
        ep.bump(CacheKind::Meta);
        assert!(c.meta(&ep, "KT Simple").is_none());
        assert!(c.is_table(&ep).is_none());

        let st = MetaCache::stamp(&ep);
        c.set_meta(&ep, st, meta("KT Simple"));
        ep.bump(CacheKind::All);
        assert!(c.meta(&ep, "KT Simple").is_none());
    }

    #[test]
    fn nilai_yang_dimuat_saat_invalidasi_tiba_tidak_disimpan() {
        let ep = CacheEpochs::default();
        let c = MetaCache::default();
        let st = MetaCache::stamp(&ep);
        // Invalidasi tiba selagi meta dimuat dari DB.
        ep.bump(CacheKind::Meta);
        c.set_meta(&ep, st, meta("KT Simple"));
        assert!(c.meta(&ep, "KT Simple").is_none());
    }

    #[test]
    fn clear_lokal_per_doctype() {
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

    /// Meta biasa dan meta form seperti `get_form_meta`: form = meta yang sama dengan `links` ber-`added`.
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

    /// B5: entri form meta merujuk meta biasa yang sama (tanpa pohon kedua) dan hasilnya sama persis dengan form yang
    /// disimpan, termasuk `links` ber-`added` dan keluaran `as_dict`.
    #[test]
    fn form_meta_berbagi_meta_biasa() {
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
                assert!(Arc::ptr_eq(b, &base), "meta biasa dibagi");
                assert!(Arc::ptr_eq(assets, form.shared_assets()), "aset dibagi");
            }
            FormEntry::Full(_) => panic!("form utuh padahal meta biasa sama"),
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
        // Review G3 D-1: key form = nama kanonik `meta.name`, bukan nama yang diminta; satu entri per DocType.
        c.set_form(&ep, st, form.clone());
        assert!(c.form(&ep, "kt simple").is_none());
        assert_eq!(c.form.len(&ep), 1);
        // Epoch Meta naik: form ikut basi.
        ep.bump(CacheKind::Meta);
        assert!(c.form(&ep, "KT Simple").is_none());
    }

    /// B5: meta biasa di L1 tidak ada atau berbeda selain `links` (dimuat ulang sesudah DB berubah): form utuh disimpan.
    #[test]
    fn form_meta_utuh_bila_meta_biasa_beda() {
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
            FormEntry::Shared { .. } => panic!("meta biasa beda attrs"),
        }
        assert_eq!(*c.form(&ep, "KT Simple").unwrap(), *form);
        assert!(same_except_links(&base, &form.meta));
        assert!(!same_except_links(&base, &DocMeta::new("KT Simple")));
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use karat_core::{RequestHead, SystemClock};
        use std::path::PathBuf;

        /// B5 terhadap DB pribadi (`KARAT_TEST_SITES`, butuh `var/apps`): `get_form_meta` menyimpan entri yang merujuk
        /// meta biasa (tanpa pohon kedua) untuk DocType inti dan fixture, termasuk yang `links`-nya diberi `added`
        /// (User), dan hit berikutnya sama persis dengan form yang dibangun.
        #[tokio::test]
        async fn get_form_meta_menyimpan_entri_bersama() {
            let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            };
            let apps = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
            if !apps.join("frappe/frappe/modules.txt").exists() {
                eprintln!("var/apps tidak ada, dilewati");
                return;
            }
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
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
                assets: PathBuf::new(),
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
                let entry = cache.form.get(&site.epochs, dt).expect("form disimpan");
                let FormEntry::Shared { base, .. } = &*entry else {
                    panic!("{dt}: form utuh, meta biasa tidak dibagi");
                };
                let meta = crate::get_meta(&mut ctx, dt).await.unwrap();
                assert!(Arc::ptr_eq(base, &meta), "{dt}: meta biasa yang sama");
                let hit = crate::get_form_meta(&mut ctx, dt).await.unwrap();
                assert_eq!(*hit, *built, "{dt}");
                assert_eq!(hit.to_json(true, &[]), built.to_json(true, &[]), "{dt}");
            }
            // Review G3 D-1: varian huruf/spasi akhir (collation PAD SPACE) memakai entri kanonik; jumlah entri L1
            // form tidak bertambah dan meta biasa tidak diganti (Arc sama).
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
            // Varian sebelum entri kanonik ada: entri disimpan dengan nama kanonik.
            cache.clear(Some("KT Parent"));
            crate::get_form_meta(&mut ctx, "kt PARENT").await.unwrap();
            assert!(cache.form.get(&site.epochs, "KT Parent").is_some());
            assert!(cache.form.get(&site.epochs, "kt PARENT").is_none());
            let user = crate::get_form_meta(&mut ctx, "User").await.unwrap();
            assert!(!user.meta.links.is_empty());
            assert!(user.meta.links.iter().all(|l| l.get("added").is_some()));
            ctx.db.rollback_and_chain().await.unwrap();
        }
    }

    /// Ctx Administrator atas DB pribadi (`KARAT_TEST_SITES`) dengan prefix Redis acak per uji (aturan A9 review
    /// pembuka: uji yang menyentuh kunci cache bersama memakai prefix sendiri) dan epoch sendiri; None = dilewati.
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

    /// Jalankan item after-commit yang siap lewat runner `karat-http` (lengan `Invalidate::DoctypeCache`).
    async fn run_ready(ctx: &mut Ctx) {
        let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
        karat_http::after_commit::run_ready(ctx, &make).await;
    }

    /// M5-D11 a: `clear_doctype_cache` membuang kunci sekarang (tanpa kunci antrean Karat), lalu mengantre
    /// pengulangan untuk commit dan rollback; pengulangan membuang kunci yang diisi ulang di sela itu.
    #[tokio::test]
    async fn clear_doctype_cache_diulang_sesudah_commit_dan_rollback() {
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
        // Proses lain mengisi ulang sebelum commit; commit lalu runner membuang lagi.
        cache.set("x::KT Simple::2", &1, None).await.unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        run_ready(&mut ctx).await;
        assert!(!exists(&ctx, "x::KT Simple::2").await);
        // Rollback juga mengulang.
        clear_doctype_cache(&mut ctx, "KT Simple").await.unwrap();
        cache.set("x::KT Simple::3", &1, None).await.unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        run_ready(&mut ctx).await;
        assert!(!exists(&ctx, "x::KT Simple::3").await);
        assert!(exists(&ctx, "karat:jobs:job:s||KT Simple-1").await);
        cache.clear_site(&[]).await.unwrap();
    }

    /// M5-D11 b: `clear_global_cache` (kunci global, website, Guest, semua DocType) dan `clear_site_cache`
    /// (`frappe.clear_cache()`: semua kunci DB ini kecuali pola persisten, termasuk antrean job Karat).
    #[tokio::test]
    async fn clear_global_dan_site_tidak_menghapus_antrean() {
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
        assert!(exists(&ctx, "lain_tetap").await, "bukan kunci global");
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
