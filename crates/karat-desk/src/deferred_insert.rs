//! `frappe/deferred_insert.py:deferred_insert`: catatan yang disisipkan belakangan (Route History, dst.).
//!
//! Upstream: `json.dumps(records)` di-`rpush` ke list Redis `insert_queue_for_<doctype>`, lalu job scheduler
//! `frappe.deferred_insert.save_to_db` (cron 15 menit, `hooks.py:scheduler_events`) memindahkannya ke DB. Request
//! itu sendiri tidak menulis DB.
//!
//! STUB S-MISC-04: Karat M1 tanpa Redis (D-1) dan tanpa scheduler: antrean in-process per site, paling banyak
//! [`MAX_PER_QUEUE`] entri per DocType (entri tertua dibuang), hilang saat Karat restart, dan tidak pernah
//! dipindahkan ke DB (`save_to_db` belum ada). Oracle menjalankan site dengan scheduler mati, jadi isinya juga tidak
//! pernah sampai ke DB.

use karat_core::Site;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// `queue_prefix` upstream.
pub const QUEUE_PREFIX: &str = "insert_queue_for_";

/// Batas entri per antrean in-process (pengganti list Redis tanpa batas).
pub const MAX_PER_QUEUE: usize = 10_000;

/// List Redis `insert_queue_for_<doctype>` satu site: key -> entri `json.dumps(records)`.
#[derive(Default)]
struct Queues(Mutex<HashMap<String, VecDeque<String>>>);

fn with_queues<R>(site: &Site, f: impl FnOnce(&mut HashMap<String, VecDeque<String>>) -> R) -> R {
    let q = site.ext.get_or_default::<Queues>();
    let mut g = match q.0.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    f(&mut g)
}

/// `deferred_insert(doctype, records)` dengan `records` yang sudah berupa string `json.dumps(...)`:
/// `frappe.cache.rpush(f"{queue_prefix}{doctype}", records)`.
pub fn deferred_insert(site: &Site, doctype: &str, records: String) {
    // STUB S-MISC-04: antrean in-process tanpa save_to_db.
    let key = format!("{QUEUE_PREFIX}{doctype}");
    let dropped = with_queues(site, |q| {
        let list = q.entry(key).or_default();
        list.push_back(records);
        let mut dropped = 0;
        while list.len() > MAX_PER_QUEUE {
            list.pop_front();
            dropped += 1;
        }
        dropped
    });
    if dropped > 0 {
        tracing::warn!(
            site = %site.name,
            doctype,
            dropped,
            "antrean deferred_insert in-process penuh, entri tertua dibuang (S-MISC-04)"
        );
    }
}

/// Isi antrean `insert_queue_for_<doctype>` (urutan `rpush`), untuk uji dan job `save_to_db` M5.
pub fn queued(site: &Site, doctype: &str) -> Vec<String> {
    let key = format!("{QUEUE_PREFIX}{doctype}");
    with_queues(site, |q| {
        q.get(&key)
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default()
    })
}
