//! Cache Single DocType per site: L1 per proses yang diinvalidasi lintas proses (M2-D4).
//!
//! Upstream membaca System Settings dan OAuth Settings lewat cache Redis (`frappe.get_system_settings` =
//! `client_cache.get_doc`, `frappe.get_cached_value`: `document_cache::<dt>::<dt>`) yang dibersihkan saat
//! dokumennya disimpan (`model/document.py:clear_document_cache`). Karat menyimpan `tabSingles` di L1 per proses
//! ([`EpochMap`] jenis [`CacheKind::Singles`]) yang dianggap kosong begitu epoch `Singles` atau `All` DB ini naik:
//! saat [`clear_cache`] (atau `karat_meta::clear_doctype_cache`) di proses Karat mana pun mem-publish ke kanal
//! `<db_name>|karat:invalidate`, atau saat bus pub/sub tersambung ulang. Penyimpan Single (M3) wajib memanggil
//! [`invalidate`] saat menulis dan [`clear_cache`] setelah commit maupun setelah rollback transaksi yang menulis
//! `tabSingles` (D-13; upstream `Database.commit`/`rollback` mengosongkan `value_cache`, dan `clear_document_cache`
//! mendaftarkan `clear_in_redis` ke `after_commit` dan `after_rollback`; Karat:
//! `karat_doc::single::invalidate_after_tx`, temuan review L5-02). Sisa yang diketahui: [`get`] lewat transaksi yang
//! sudah menulis `tabSingles` mengisi L1 bersama dengan nilai yang belum di-commit sampai invalidasi setelah
//! commit/rollback itu berjalan (jendela setara cache Redis upstream; dicatat di `docs/m3/report.md`).
//!
//! Cache yang dingin dibaca lewat transaksi request ([`Tx`]), seperti `frappe.db.get_singles_dict` yang memakai
//! koneksi `frappe.db` milik request (`database/database.py:Database.get_singles_dict`). Satu request tidak pernah
//! memegang dua koneksi pool sekaligus: mengambil koneksi kedua sambil transaksi request terbuka membuat
//! request-request yang berjalan bersamaan saling menunggu sampai pool habis (hold-and-wait, RF2-1).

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

/// Isi Single `doctype` dari cache site; bila belum ada, dimuat dari `tabSingles` lewat transaksi request `tx`
/// (tanpa koneksi pool kedua).
pub async fn get(site: &Site, tx: &mut Tx, doctype: &str) -> Result<Arc<SingleDoc>> {
    if let Some(doc) = cached(site, doctype) {
        return Ok(doc);
    }
    // Penanda diambil sebelum membaca DB: invalidasi yang tiba selama memuat membuat nilai ini tidak disimpan.
    let stamp = site.epochs.stamp(CacheKind::Singles);
    let doc = Arc::new(load(tx, doctype).await?);
    cache(site)
        .0
        .insert(&site.epochs, stamp, doc.doctype.clone(), doc.clone());
    Ok(doc)
}

/// [`get`] untuk pemanggil yang **tidak** memegang transaksi request (sebelum `Ctx` dibuat, setelah transaksi
/// request ditutup, atau di luar siklus HTTP). Cache dingin dibaca lewat transaksi sendiri yang langsung
/// di-rollback. Jangan dipanggil selama transaksi request masih terbuka (RF2-1).
pub async fn get_detached(site: &Site, doctype: &str) -> Result<Arc<SingleDoc>> {
    if let Some(doc) = cached(site, doctype) {
        return Ok(doc);
    }
    let mut tx = Tx::new(site.pool.clone());
    let res = get(site, &mut tx, doctype).await;
    tx.rollback_and_chain().await?;
    res
}

/// Isi cache dengan nilai yang sudah diketahui (uji tanpa DB). Ikut terbuang saat epoch naik, seperti nilai yang
/// dimuat dari DB.
pub fn prime(site: &Site, doc: SingleDoc) {
    let stamp = site.epochs.stamp(CacheKind::Singles);
    cache(site)
        .0
        .insert(&site.epochs, stamp, doc.doctype.clone(), Arc::new(doc));
}

/// Buang cache Single `doctype` di proses ini (`clear_document_cache` lokal). Proses lain: [`clear_cache`].
pub fn invalidate(site: &Site, doctype: &str) {
    cache(site).0.remove(doctype);
}

/// `clear_document_cache(doctype)` untuk Single di semua proses Karat: buang L1 proses ini lalu publish
/// `{"kind": "singles", "doctype": ...}` ke kanal `<db_name>|karat:invalidate` (M2-D4). Dipanggil setelah commit
/// transaksi yang mengubah `tabSingles` (D-13); Redis yang tidak terjangkau ditelan (bus proses lain juga putus dan
/// mengosongkan L1-nya saat tersambung ulang).
pub async fn clear_cache(site: &Site, doctype: &str) -> CacheResult<()> {
    invalidate(site, doctype);
    site.cache
        .publish_invalidate(&Invalidation::doctype(CacheKind::Singles, doctype))
        .await
}

/// `frappe.db.get_singles_dict(doctype, cast=False)` di dalam transaksi `tx`.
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
