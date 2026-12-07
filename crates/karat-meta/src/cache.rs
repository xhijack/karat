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

use crate::error::MetaError;
use crate::form::FormMeta;
use karat_core::cache::{CacheEpochs, CacheError, CacheKind, EpochMap, EpochStamp, Invalidation};
use karat_core::{Ctx, DocMeta, FrappeError, Site, Value};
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
    /// `doctype_form_meta::<doctype yang diminta>`.
    form: EpochMap<Arc<FormMeta>>,
    /// `is_table`: nama DocType `istable=1`.
    is_table: EpochMap<Arc<Vec<String>>>,
}

impl Default for MetaCache {
    fn default() -> Self {
        Self {
            meta: EpochMap::new(CacheKind::Meta),
            form: EpochMap::new(CacheKind::Meta),
            is_table: EpochMap::new(CacheKind::Meta),
        }
    }
}

pub(crate) fn of(site: &Site) -> Arc<MetaCache> {
    site.ext.get_or_default::<MetaCache>()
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

    pub(crate) fn form(&self, epochs: &CacheEpochs, doctype: &str) -> Option<Arc<FormMeta>> {
        self.form.get(epochs, doctype)
    }

    pub(crate) fn set_form(
        &self,
        epochs: &CacheEpochs,
        stamp: EpochStamp,
        doctype: &str,
        form: Arc<FormMeta>,
    ) {
        self.form.insert(epochs, stamp, doctype.to_owned(), form);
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

/// `frappe.clear_cache(doctype=doctype)` (`cache_manager.py:clear_doctype_cache` lalu `reset_metadata_version`):
///
/// 1. `_clear_doctype_cache_from_redis`: untuk `doctype`, setiap `parent` DocField Table/Table MultiSelect dengan
///    `options = doctype`, lalu setiap `dt` Custom Field Table dengan `options = doctype`: `clear_document_cache`
///    (Single di [`karat_db::singles`]), `client_cache.delete_keys("*{dt}*")` (glob Redis peka huruf: semua kunci
///    site yang **memuat** nama itu, termasuk `insert_queue_for_<dt>`), `hdel_names(doctype_cache_keys, dt)`,
///    `clear_meta_cache(dt)`. Lalu `notification_count:<doctype>`, `notifications::*`, `is_table`,
///    `doctype_modules`.
/// 2. `reset_metadata_version`.
/// 3. L1 proses ini dibuang (epoch `Meta`; `All` untuk `doctype == "DocType"`, padanan `_SITE_CACHE.clear()` dan
///    `client_cache.clear_cache()`), lalu pesan invalidasi `Meta` dan `Singles` di-publish ke kanal
///    `<db_name>|karat:invalidate` supaya L1 proses Karat lain ikut kosong (FR-META-3, M2-D4).
///
/// Upstream mengulang langkah 1 setelah commit dan rollback (`db.after_commit`, `db.after_rollback`); jalur
/// tulis yang memanggil fungsi ini (DocType, Custom Field, Property Setter, ...) dan pengulangan itu milik M3
/// (M2-D4). Tidak ada jalur M2 yang memanggilnya; diuji lewat `tests/cache_redis.rs`.
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: &str) -> Result<(), MetaError> {
    let site = ctx.site.clone();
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
            .delete_keys(&format!("*{dt}*"))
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
    site.cache
        .delete_keys("notifications::")
        .await
        .map_err(cache_err)?;
    site.cache
        .delete(&["is_table", "doctype_modules"])
        .await
        .map_err(cache_err)?;
    reset_metadata_version(&site).await?;

    site.epochs.bump(if doctype == "DocType" {
        CacheKind::All
    } else {
        CacheKind::Meta
    });
    for kind in [CacheKind::Meta, CacheKind::Singles] {
        site.cache
            .publish_invalidate(&Invalidation::doctype(kind, doctype))
            .await
            .map_err(cache_err)?;
    }
    Ok(())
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
}
