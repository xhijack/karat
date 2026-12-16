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

// --- Pemuatan segar untuk L1 (G2D-1, K-M5-31, DEV-55) ------------------------------------------------------------
//
// Transaksi request (REPEATABLE READ, `karat_core::Tx`) membentuk read view pada SELECT pertamanya, mis. bacaan
// `tabUser` auth token, jauh sebelum `get_meta`. Bila proses lain meng-commit perubahan izin (Custom DocPerm lewat
// `permission_manager.update`) dan pesan invalidasinya tiba di antara bacaan pertama itu dan `get_meta`, stamp epoch
// yang diambil saat L1 kosong sudah baru tetapi data yang dimuat lewat `ctx.db` berasal dari read view lama, sehingga
// meta basi tersimpan di L1 sampai TTL 600 detik (review G2 D5/D6: 2/10 revoke basi di bawah beban). Upstream punya race
// yang sama dengan akibat lebih parah: `frappe/model/meta.py:get_meta` menyimpan meta dari koneksi request ke
// `client_cache` tanpa TTL Redis (`utils/redis_wrapper.py:ClientCache.set_value`), basi untuk semua worker sampai
// invalidasi berikutnya (OE 2/10). Karat memilih fail-safe (DEV-55): saat L1 kosong, meta dimuat lewat read view yang
// pasti lebih baru dari stamp, yaitu transaksi baru di pool lepas (`karat_db::detached::pool`, autocommit di sisi server,
// BEGIN sqlx membuka transaksi baca yang read view-nya terbentuk pada SELECT pertamanya, sesudah stamp), dengan
// pemeriksaan epoch ganda: stamp dicatat sebelum memuat dan nilai hanya disimpan bila epoch tidak berubah selama
// memuat ([`EpochMap::insert`]); selain itu nilai dipakai request itu saja.
//
// - Transaksi request yang sudah menulis ([`karat_core::Tx::has_writes`]) memuat lewat transaksi itu sendiri (melihat
//   tulisannya yang belum di-commit, seperti upstream) dan tidak mengisi L1 ([`Fill::RequestOnly`], pola L5-02/M4-D17
//   `karat_db::singles::get`).
// - Pemuatan bersarang di dalam cakupan segar (mis. `is_table` dari dalam `load_meta`) memakai transaksi segar yang
//   sama dan stamp cakupan terluar, tanpa koneksi lepas kedua (pool lepas berbatas; tidak ada tunggu melingkar).
// - `ctx.db` ditukar selama memuat dan selalu dipulihkan, juga bila future dibatalkan ([`FreshRead`] `Drop`).
//
// Pola yang sama berlaku untuk cache lain yang diisi dari DB lalu dibuang lintas proses sesudah commit (cache user
// dan role S17, K-M5-31): ambil penanda sebelum memuat, muat lewat transaksi baru di pool lepas bila transaksi request
// belum menulis, dan jangan simpan bila penanda berubah.

/// Penanda cakupan pemuatan segar di `ctx.ext`: stamp epoch `Meta` yang diambil sebelum transaksi segar dibuka.
#[derive(Debug, Clone, Copy)]
struct FreshScope(EpochStamp);

/// Cara menyimpan nilai L1 yang baru dimuat ([`FreshRead`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fill {
    /// Simpan dengan stamp ini; [`EpochMap::insert`] menolaknya bila epoch berubah sejak stamp (nilai lalu dipakai
    /// request itu saja).
    Store(EpochStamp),
    /// Dimuat lewat transaksi request yang sudah menulis: jangan isi L1.
    RequestOnly,
}

/// Sumber bacaan pemuatan L1 menurut keadaan `ctx` (fungsi murni, diuji unit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FreshMode {
    /// Sudah di dalam cakupan segar: transaksi segar yang sama, stamp terluar.
    Nested(EpochStamp),
    /// Transaksi request sudah menulis.
    OwnWrites,
    /// Buka transaksi segar di pool lepas dengan stamp baru.
    Fresh,
}

fn fresh_mode(scope: Option<EpochStamp>, has_writes: bool) -> FreshMode {
    match scope {
        Some(stamp) => FreshMode::Nested(stamp),
        None if has_writes => FreshMode::OwnWrites,
        None => FreshMode::Fresh,
    }
}

/// Cakupan pemuatan L1 dengan read view yang tidak lebih tua dari stamp-nya (G2D-1). Pakai:
/// `let mut fr = FreshRead::begin(ctx); let v = muat(fr.ctx()).await; let fill = fr.finish().await;` lalu simpan
/// `v` hanya bila `fill` = [`Fill::Store`] (lewat `EpochMap::insert`, yang memeriksa epoch lagi).
pub(crate) struct FreshRead<'a> {
    ctx: &'a mut Ctx,
    /// Transaksi request yang ditukar keluar (hanya cakupan terluar yang membuka transaksi segar).
    saved: Option<karat_core::Tx>,
    fill: Fill,
}

impl<'a> FreshRead<'a> {
    pub(crate) fn begin(ctx: &'a mut Ctx) -> Self {
        let scope = ctx.ext.get::<FreshScope>().map(|s| s.0);
        match fresh_mode(scope, ctx.db.has_writes()) {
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
                // Stamp lebih dulu, lalu transaksi segar: read view-nya terbentuk pada SELECT pertama sesudah ini.
                let stamp = MetaCache::stamp(&ctx.site.epochs);
                let fresh = karat_core::Tx::new(karat_db::detached::pool(&ctx.site));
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

    /// `Ctx` untuk memuat (dengan `ctx.db` = transaksi segar di cakupan terluar).
    pub(crate) fn ctx(&mut self) -> &mut Ctx {
        self.ctx
    }

    /// Tutup cakupan: transaksi segar di-rollback (hanya baca) dan transaksi request dipulihkan.
    pub(crate) async fn finish(mut self) -> Fill {
        if let Some(saved) = self.saved.take() {
            let mut fresh = std::mem::replace(&mut self.ctx.db, saved);
            self.ctx.ext.remove::<FreshScope>();
            // Transaksi hanya baca: rollback yang gagal berarti koneksinya putus, dan sqlx tidak mengembalikan koneksi
            // rusak ke pool. Nilai yang sudah dimuat tetap sah (read view-nya sesudah stamp), jadi galat dibuang.
            let _ = fresh.rollback_and_chain().await;
        }
        self.fill
    }
}

impl Drop for FreshRead<'_> {
    /// Future yang dibatalkan di tengah pemuatan: transaksi request tetap dipulihkan; transaksi segar dibuang (sqlx
    /// me-rollback koneksinya saat kembali ke pool).
    fn drop(&mut self) {
        if let Some(saved) = self.saved.take() {
            drop(std::mem::replace(&mut self.ctx.db, saved));
            self.ctx.ext.remove::<FreshScope>();
        }
    }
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

    /// G2D-1: sumber bacaan pemuatan L1. Cakupan bersarang memakai stamp terluar walau transaksi request sudah
    /// menulis (transaksi yang dipakai adalah transaksi segar); transaksi request yang menulis tidak mengisi L1.
    #[test]
    fn fresh_mode_memilih_sumber_bacaan() {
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

        /// Tunggu langganan pertama bus invalidasi hub site ini. `karat_db::cache::bus::run` menaikkan epoch `All`
        /// saat langganan tersambung (pesan sebelum itu tidak terlihat), dan hub menyambung di task latar sejak
        /// `Sites::get`. Tanpa menunggu, kenaikan itu bisa jatuh di tengah pemuatan pertama uji di bawah beban
        /// `cargo test --workspace`, sehingga pemeriksaan epoch ganda G2D-1 (`EpochMap::insert`) dengan benar menolak
        /// simpan L1 dan uji gagal palsu ("form disimpan", 16 Des 2026). Batas 10 detik; tanpa `redis_cache` tidak
        /// menunggu.
        async fn tunggu_bus_tersambung(sites: &karat_db::Sites, site: &Site) {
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
            panic!("bus invalidasi {url} tidak tersambung dalam 10 detik");
        }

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
            tunggu_bus_tersambung(&sites, &site).await;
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

        /// G2D-1 (K-M5-31): [`FreshRead`] membaca lewat read view yang lebih baru dari read view transaksi request,
        /// memeriksa epoch dua kali (stamp sebelum memuat, [`EpochMap::insert`] menolak bila epoch naik selama memuat),
        /// cakupan bersarang tidak membuka transaksi kedua, transaksi request yang sudah menulis memuat lewat dirinya
        /// tanpa mengisi L1, dan `ctx.db` selalu dipulihkan (juga saat cakupan di-drop tanpa `finish`). Baris uji
        /// ditulis ke `tabToDo` (bukan data meta, tanpa kunci cache bersama; A9) dan dihapus lagi.
        #[tokio::test]
        async fn fresh_read_read_view_baru_dan_epoch_ganda() {
            let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            };
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            tunggu_bus_tersambung(&sites, &site).await;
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
            // Read view transaksi request terbentuk sebelum baris uji di-commit.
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
                "transaksi segar, bukan transaksi request"
            );
            let fresh = karat_db::sql(&mut fr.ctx().db, count, &[Value::from(name.as_str())])
                .await
                .unwrap();
            assert_eq!(n(fresh), Some(1), "read view segar melihat commit lain");
            // Bersarang: transaksi segar yang sama, stamp terluar.
            {
                let mut inner = FreshRead::begin(fr.ctx());
                assert_eq!(inner.fill, Fill::Store(stamp));
                assert_eq!(inner.ctx().db.query_count(), 1);
                assert_eq!(inner.finish().await, Fill::Store(stamp));
            }
            assert!(
                fr.ctx().ext.get::<FreshScope>().is_some(),
                "cakupan terluar tetap"
            );
            // Invalidasi tiba selama memuat: stamp cakupan sudah tua, nilai tidak disimpan (dipakai request saja).
            ep.bump(CacheKind::Meta);
            let fill = fr.finish().await;
            assert_eq!(fill, Fill::Store(stamp));
            let c = MetaCache::default();
            if let Fill::Store(st) = fill {
                c.set_meta(&ep, st, Arc::new(DocMeta::new("KT Simple")));
            }
            assert!(c.meta(&ep, "KT Simple").is_none(), "epoch ganda menolak");
            // `ctx.db` dipulihkan: transaksi request dengan read view lamanya.
            assert_eq!(ctx.db.query_count(), request_queries);
            assert!(ctx.ext.get::<FreshScope>().is_none());
            let old = karat_db::sql(&mut ctx.db, count, &[Value::from(name.as_str())])
                .await
                .unwrap();
            assert_eq!(n(old), Some(0), "read view transaksi request tidak berubah");

            // Transaksi request yang sudah menulis: dimuat lewat dirinya, L1 tidak diisi.
            ctx.db.record_query(
                "UPDATE `tabToDo` SET `modified` = `modified` WHERE 0",
                std::time::Duration::ZERO,
                true,
            );
            let mut fr = FreshRead::begin(&mut ctx);
            assert_eq!(fr.fill, Fill::RequestOnly);
            assert_eq!(fr.ctx().db.query_count(), request_queries + 2);
            assert_eq!(fr.finish().await, Fill::RequestOnly);
            ctx.db.rollback_and_chain().await.unwrap();

            // Future dibatalkan di tengah cakupan: `Drop` memulihkan transaksi request.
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
