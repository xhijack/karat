//! `frappe/deferred_insert.py:deferred_insert`: catatan yang disisipkan belakangan (Route History, dst.).
//!
//! Upstream: `json.dumps(records)` di-`rpush` ke list Redis `insert_queue_for_<doctype>`, lalu job scheduler
//! `frappe.deferred_insert.save_to_db` (cron 15 menit, `hooks.py:scheduler_events`) memindahkannya ke DB. Request
//! itu sendiri tidak menulis DB.
//!
//! STUB S-MISC-04: Karat M1 tanpa Redis (D-1) dan tanpa scheduler: antrean in-process per site, paling banyak
//! [`MAX_PER_QUEUE`] entri dan [`MAX_QUEUE_BYTES`] byte per DocType (entri tertua dibuang), hilang saat Karat
//! restart, dan tidak pernah dipindahkan ke DB (`save_to_db` belum ada). Oracle menjalankan site dengan scheduler
//! mati, jadi isinya juga tidak pernah sampai ke DB. Batas byte menjaga memori proses web (SEC-4): satu entri bisa
//! sebesar body request (25 MB); di oracle list Redis dibatasi `maxmemory` Redis, bukan proses web.

use karat_core::Site;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// `queue_prefix` upstream.
pub const QUEUE_PREFIX: &str = "insert_queue_for_";

/// Batas entri per antrean in-process (pengganti list Redis tanpa batas).
pub const MAX_PER_QUEUE: usize = 10_000;

/// Batas total byte entri per antrean in-process.
pub const MAX_QUEUE_BYTES: usize = 64 * 1024 * 1024;

/// List Redis `insert_queue_for_<doctype>` satu site: entri `json.dumps(records)` dan total byte-nya.
#[derive(Default)]
struct Queue {
    entries: VecDeque<String>,
    bytes: usize,
}

#[derive(Default)]
struct Queues(Mutex<HashMap<String, Queue>>);

fn with_queues<R>(site: &Site, f: impl FnOnce(&mut HashMap<String, Queue>) -> R) -> R {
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
    let dropped = with_queues(site, |q| push_bounded(q.entry(key).or_default(), records));
    if dropped > 0 {
        tracing::warn!(
            site = %site.name,
            doctype,
            dropped,
            "antrean deferred_insert in-process penuh, entri tertua dibuang (S-MISC-04)"
        );
    }
}

/// `rpush` lalu buang entri tertua sampai antrean di bawah [`MAX_PER_QUEUE`] dan [`MAX_QUEUE_BYTES`] (entri yang
/// baru masuk ikut terbuang bila sendirian sudah melewati batas byte). Jumlah entri yang dibuang.
fn push_bounded(list: &mut Queue, records: String) -> usize {
    list.bytes += records.len();
    list.entries.push_back(records);
    let mut dropped = 0;
    while list.entries.len() > MAX_PER_QUEUE || list.bytes > MAX_QUEUE_BYTES {
        let Some(old) = list.entries.pop_front() else {
            break;
        };
        list.bytes -= old.len();
        dropped += 1;
    }
    dropped
}

/// Isi antrean `insert_queue_for_<doctype>` (urutan `rpush`), untuk uji dan job `save_to_db` M5.
pub fn queued(site: &Site, doctype: &str) -> Vec<String> {
    let key = format!("{QUEUE_PREFIX}{doctype}");
    with_queues(site, |q| {
        q.get(&key)
            .map(|l| l.entries.iter().cloned().collect())
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antrean_dibatasi_jumlah_dan_byte() {
        let mut q = Queue::default();
        for i in 0..MAX_PER_QUEUE + 5 {
            push_bounded(&mut q, i.to_string());
        }
        assert_eq!(q.entries.len(), MAX_PER_QUEUE);
        assert_eq!(q.entries.front().map(String::as_str), Some("5"));
        assert_eq!(q.bytes, q.entries.iter().map(String::len).sum::<usize>());

        let mut q = Queue::default();
        let half = "x".repeat(MAX_QUEUE_BYTES / 2);
        assert_eq!(push_bounded(&mut q, half.clone()), 0);
        assert_eq!(push_bounded(&mut q, half), 0, "tepat di batas masih muat");
        assert_eq!(push_bounded(&mut q, "y".into()), 1, "entri tertua dibuang");
        assert_eq!(q.entries.len(), 2);
        assert_eq!(q.bytes, MAX_QUEUE_BYTES / 2 + 1);
        assert_eq!(push_bounded(&mut q, "z".repeat(MAX_QUEUE_BYTES + 1)), 3);
        assert!(q.entries.is_empty() && q.bytes == 0);
    }
}
