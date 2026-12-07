//! Cache Single DocType per site (D-1: in-process, tanpa Redis di M1).
//!
//! Upstream membaca System Settings dan OAuth Settings lewat cache Redis (`frappe.get_system_settings`,
//! `frappe.get_cached_value`) yang dibersihkan saat dokumennya disimpan. Karat M1 memuat `tabSingles` sekali per
//! site per proses; penyimpan Single (M3+) wajib memanggil [`invalidate`]. Selama M1 tidak ada jalur yang
//! mengubah keduanya.

use crate::{Result, sql_conn};
use karat_core::{SingleDoc, Site, Value};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Default)]
struct SinglesCache(RwLock<HashMap<String, Arc<SingleDoc>>>);

/// Isi Single `doctype` dari cache site, dimuat dari `tabSingles` bila belum ada.
pub async fn get(site: &Site, doctype: &str) -> Result<Arc<SingleDoc>> {
    // STUB S-HTTP-14: cache seumur proses tanpa invalidasi lintas proses (upstream: Redis).
    let cache = site.ext.get_or_default::<SinglesCache>();
    if let Ok(map) = cache.0.read()
        && let Some(doc) = map.get(doctype)
    {
        return Ok(doc.clone());
    }
    let doc = Arc::new(load(site, doctype).await?);
    match cache.0.write() {
        Ok(mut map) => {
            map.insert(doctype.to_owned(), doc.clone());
        }
        Err(poisoned) => {
            poisoned
                .into_inner()
                .insert(doctype.to_owned(), doc.clone());
        }
    }
    Ok(doc)
}

/// Isi cache dengan nilai yang sudah diketahui (uji tanpa DB, atau setelah menyimpan Single).
pub fn prime(site: &Site, doc: SingleDoc) {
    let cache = site.ext.get_or_default::<SinglesCache>();
    let doc = Arc::new(doc);
    match cache.0.write() {
        Ok(mut map) => {
            map.insert(doc.doctype.clone(), doc);
        }
        Err(poisoned) => {
            poisoned.into_inner().insert(doc.doctype.clone(), doc);
        }
    }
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

/// `frappe.db.get_singles_dict(doctype, cast=False)`: baca langsung dari pool (di luar transaksi request).
pub async fn load(site: &Site, doctype: &str) -> Result<SingleDoc> {
    let mut conn = site.pool.acquire().await?;
    let rows = sql_conn(
        &mut conn,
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
