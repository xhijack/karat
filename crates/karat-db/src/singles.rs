//! Cache Single DocType per site (D-1: in-process, tanpa Redis di M1).
//!
//! Upstream membaca System Settings dan OAuth Settings lewat cache Redis (`frappe.get_system_settings`,
//! `frappe.get_cached_value`) yang dibersihkan saat dokumennya disimpan. Karat M1 memuat `tabSingles` sekali per
//! site per proses; penyimpan Single (M3+) wajib memanggil [`invalidate`]. Selama M1 tidak ada jalur yang
//! mengubah keduanya.
//!
//! Cache yang dingin dibaca lewat transaksi request ([`Tx`]), seperti `frappe.db.get_singles_dict` yang memakai
//! koneksi `frappe.db` milik request (`database/database.py:Database.get_singles_dict`). Satu request tidak pernah
//! memegang dua koneksi pool sekaligus: mengambil koneksi kedua sambil transaksi request terbuka membuat
//! request-request yang berjalan bersamaan saling menunggu sampai pool habis (hold-and-wait, RF2-1).

use crate::{Result, Tx, sql};
use karat_core::{SingleDoc, Site, Value};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Default)]
struct SinglesCache(RwLock<HashMap<String, Arc<SingleDoc>>>);

fn cached(site: &Site, doctype: &str) -> Option<Arc<SingleDoc>> {
    let cache = site.ext.get_or_default::<SinglesCache>();
    let map = cache.0.read().ok()?;
    map.get(doctype).cloned()
}

fn store(site: &Site, doc: Arc<SingleDoc>) {
    let cache = site.ext.get_or_default::<SinglesCache>();
    match cache.0.write() {
        Ok(mut map) => {
            map.insert(doc.doctype.clone(), doc);
        }
        Err(poisoned) => {
            poisoned.into_inner().insert(doc.doctype.clone(), doc);
        }
    }
}

/// Isi Single `doctype` dari cache site; bila belum ada, dimuat dari `tabSingles` lewat transaksi request `tx`
/// (tanpa koneksi pool kedua).
pub async fn get(site: &Site, tx: &mut Tx, doctype: &str) -> Result<Arc<SingleDoc>> {
    // STUB S-HTTP-14: cache seumur proses tanpa invalidasi lintas proses (upstream: Redis).
    if let Some(doc) = cached(site, doctype) {
        return Ok(doc);
    }
    let doc = Arc::new(load(tx, doctype).await?);
    store(site, doc.clone());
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

/// Isi cache dengan nilai yang sudah diketahui (uji tanpa DB, atau setelah menyimpan Single).
pub fn prime(site: &Site, doc: SingleDoc) {
    store(site, Arc::new(doc));
}

/// Buang cache Single `doctype` (dipanggil setelah Single itu disimpan).
pub fn invalidate(site: &Site, doctype: &str) {
    let cache = site.ext.get_or_default::<SinglesCache>();
    match cache.0.write() {
        Ok(mut map) => {
            map.remove(doctype);
        }
        Err(poisoned) => {
            poisoned.into_inner().remove(doctype);
        }
    }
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
