//! Memuat dan meng-cache meta efektif (FR-META-1, FR-META-4).
//!
//! Port `frappe/model/meta.py` (`get_meta`, `Meta.process`, `sort_fields`, ...), `frappe/desk/form/meta.py`
//! (`FormMeta`), `frappe/desk/form/load.py:get_meta_bundle`, dan `frappe/model/utils/user_settings.py`.
//! Endpoint whitelisted (`getdoctype`, `get_list_settings`, `user_settings.get/save`) ada di `karat-desk`.
//!
//! Antarmuka untuk tahap lain:
//!
//! - [`get_meta`]: `frappe.get_meta(doctype)` (L1 per proses ber-epoch, FR-META-3).
//! - [`clear_doctype_cache`]: `frappe.clear_cache(doctype=...)`, membersihkan semua proses lewat Redis pub/sub;
//!   [`metadata_version`]/[`reset_metadata_version`] di Redis Karat.
//! - [`get_form_meta`] dan [`get_meta_bundle`]: `FormMeta`/`get_meta_bundle` untuk `getdoctype` dan
//!   `boot.docs` (meta Page + Has Role).
//! - [`get_parent_dt`], [`is_table`].
//! - [`user_settings`]: `get_user_settings`/`update_user_settings` (dipakai juga `save_user_settings` reportview).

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

pub use cache::{METADATA_VERSION, clear_doctype_cache, metadata_version, reset_metadata_version};
pub use error::MetaError;
pub use form::{Asset, FormMeta};

use karat_core::{Ctx, DocMeta, Site, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// Crate ini tidak mendaftarkan method; endpoint meta ada di `karat-desk` (`karat_desk::register`). Memasang jembatan
/// pembuangan cache `karat_http::after_commit_cache` (M5-D11, S7).
pub fn register(reg: &mut karat_http::Registry) {
    cache::register_hooks();
    user_settings::register(reg);
}

/// `frappe.get_meta(doctype, cached=True)`: dari cache per site, atau dimuat lalu disimpan dengan key
/// `meta.name`.
pub async fn get_meta(ctx: &mut Ctx, doctype: &str) -> Result<Arc<DocMeta>, MetaError> {
    if let Some(m) = cache::of(&ctx.site).meta(&ctx.site.epochs, doctype) {
        return Ok(m);
    }
    get_meta_uncached(ctx, doctype).await
}

/// `frappe.get_meta(doctype, cached=False)`: selalu dibaca dari DB, hasilnya tetap disimpan ke cache.
///
/// G2D-1 (K-M5-31, DEV-55): dibaca lewat read view yang lebih baru dari stamp epoch ([`cache::FreshRead`]: transaksi
/// segar di pool lepas, atau transaksi request bila sudah menulis) dan disimpan ke L1 hanya bila epoch tidak berubah
/// selama memuat; meta dari read view transaksi request yang lebih tua dari invalidasi terakhir tidak pernah masuk L1.
pub async fn get_meta_uncached(ctx: &mut Ctx, doctype: &str) -> Result<Arc<DocMeta>, MetaError> {
    let (meta, fill) = load_meta_fresh(ctx, doctype).await?;
    let meta = Arc::new(meta);
    if let cache::Fill::Store(stamp) = fill {
        cache::of(&ctx.site).set_meta(&ctx.site.epochs, stamp, meta.clone());
    }
    Ok(meta)
}

/// `loader::load_meta` di dalam [`cache::FreshRead`] (G2D-1): meta beserta cara menyimpannya ke L1.
async fn load_meta_fresh(
    ctx: &mut Ctx,
    doctype: &str,
) -> Result<(DocMeta, cache::Fill), MetaError> {
    let mut fr = cache::FreshRead::begin(ctx);
    let meta = loader::load_meta(fr.ctx(), doctype).await;
    let fill = fr.finish().await;
    Ok((meta?, fill))
}

/// `frappe.desk.form.meta.get_meta(doctype)`: `FormMeta` dari cache `doctype_form_meta::<doctype>`, atau dibangun
/// dari meta yang baru dibaca DB. Dengan `developer_mode` tidak di-cache dan memakai meta ber-cache.
///
/// Review G3 D-1: L1 form berkunci nama kanonik `meta.name`, bukan nama yang diminta. Upstream berkunci nama yang
/// diminta, tetapi L1 per worker-nya `ClientCache` berbatas (`utils/redis_wrapper.py`: 1024 kunci FIFO, TTL lokal
/// 600 dtk); L1 Karat ([`karat_core::cache::EpochMap`]) tanpa batas, jadi varian huruf/spasi akhir nama DocType
/// (collation `utf8mb4_unicode_ci` PAD SPACE) yang tak terhingga akan menumpuk pohon meta per varian. Isi `FormMeta`
/// hanya bergantung pada meta (nama kanonik), jadi respons tidak berubah; varian yang bukan nama kanonik membaca
/// meta dari DB setiap kali (satu `load_meta`, seperti [`get_meta`] untuk varian) lalu memakai entri kanonik. Kunci
/// varian upstream tidak ikut dibuang `clear_doctype_cache(dt)` (`delete_keys("*{dt}*")` peka huruf); Karat selalu
/// segar (DEV-22).
pub async fn get_form_meta(ctx: &mut Ctx, doctype: &str) -> Result<Arc<FormMeta>, MetaError> {
    let cache = cache::of(&ctx.site);
    let epochs = ctx.site.epochs.clone();
    if ctx.site.config.truthy("developer_mode") {
        let stamp = cache::MetaCache::stamp(&epochs);
        // `get_meta` dengan cara simpan L1-nya (G2D-1): hit L1 sah untuk `stamp`; miss dimuat segar.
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
        // Upstream memutasi dokumen link meta ber-cache (atribut `added`); simpan meta hasil FormMeta.
        if let cache::Fill::Store(s) = fill {
            cache.set_meta(&epochs, s, form.meta.clone());
        }
        return Ok(form);
    }
    if let Some(f) = cache.form(&epochs, doctype) {
        return Ok(f);
    }
    // G2D-1: meta dari read view yang lebih baru dari stamp ([`load_meta_fresh`]). Bagian form lain (`form::build`:
    // skrip, print format, workflow, dashboard) tetap dibaca lewat transaksi request, karena `form::build` memakai
    // pembacaan lepas sendiri (`installed_apps`, hook site) yang akan menunggu koneksi lepas kedua di dalam cakupan
    // segar; bagian itu bukan data izin.
    let (meta, fill) = load_meta_fresh(ctx, doctype).await?;
    if meta.name != doctype
        && let Some(f) = cache.form(&epochs, &meta.name)
    {
        return Ok(f);
    }
    // `FormMeta(doctype, cached=False)` memanggil `frappe.get_meta(doctype, cached=False)`, yang menyimpan meta
    // ke cache (L2 Redis, pickle) **sebelum** `load_dashboard` memutasi baris `links` (`added`). Perilaku tunak
    // oracle: meta biasa (REST v2 `doctype/<dt>/meta`, `get_meta` konsumen lain) tanpa `added`, form meta dengan
    // `added` (docs/m2/meta.md 2.5, gaps V14). L1 proses pembangun upstream sempat memegang objek yang sama
    // (dengan `added`) paling lama 600 detik; Karat tidak meniru jendela itu.
    if let cache::Fill::Store(stamp) = fill {
        cache.set_meta(&epochs, stamp, Arc::new(meta.clone()));
    }
    let form = Arc::new(form::build(ctx, meta).await?);
    if let cache::Fill::Store(stamp) = fill {
        cache.set_form(&epochs, stamp, form.clone());
    }
    Ok(form)
}

/// `frappe/desk/form/load.py:get_meta_bundle(doctype)`: form meta DocType lalu form meta setiap child table
/// (field Table/Table MultiSelect, urutan field), `as_dict(no_nulls=True)`. DocType target Link tidak ikut.
pub async fn get_meta_bundle(ctx: &mut Ctx, doctype: &str) -> Result<Vec<Json>, MetaError> {
    let form = get_form_meta(ctx, doctype).await?;
    // `FormMeta.as_dict`: `masked_fields` per session user (`Meta.get_masked_fields`, lewat `PermBridge`).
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
        // `as_dict(no_nulls=True, parenttype=doctype)`: parenttype hanya memengaruhi `masked_fields` (izin mask
        // dari DocPerm induk).
        let masked =
            karat_http::bridge::masked_fields(ctx, &child_form.meta, Some(doctype)).await?;
        bundle.push(Json::Object(child_form.to_json(true, &masked)));
    }
    Ok(bundle)
}

/// `frappe.is_table(doctype)`: nama ada di daftar DocType `istable=1` (cache `is_table`, peka huruf).
pub async fn is_table(ctx: &mut Ctx, doctype: &str) -> Result<bool, MetaError> {
    let cache = cache::of(&ctx.site);
    let epochs = ctx.site.epochs.clone();
    let tables = match cache.is_table(&epochs) {
        Some(t) => t,
        None => {
            // G2D-1: read view segar seperti `get_meta_uncached` (juga dari dalam `load_meta` bersarang).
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

/// `frappe.model.meta.get_parent_dt(dt)`: parent DocType yang punya field Table ke `dt` (DocField dengan
/// `creation` terbaru; Custom Field tidak dicari). `""` bila `dt` bukan child table atau tidak dipakai.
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

/// Buang L1 meta dan form meta proses ini saja untuk satu DocType atau semuanya (tanpa Redis, tanpa publish).
/// Perubahan DocType memakai [`clear_doctype_cache`], yang juga membersihkan proses lain (FR-META-3).
pub fn clear_cache(site: &Site, doctype: Option<&str>) {
    cache::of(site).clear(doctype);
}
