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
use karat_core::cache::{CacheEpochs, CacheError, CacheKind, EpochMap, EpochStamp, Invalidation};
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
}
