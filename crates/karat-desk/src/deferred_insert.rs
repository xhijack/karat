//! `frappe/deferred_insert.py:deferred_insert`: catatan yang disisipkan belakangan (Route History, dst.).
//!
//! `json.dumps(records)` (atau string apa adanya) di-`RPUSH` ke list Redis Karat `<db_name>|insert_queue_for_<doctype>`
//! tanpa batas panjang, seperti upstream; request itu sendiri tidak menulis DB. Job scheduler
//! `frappe.deferred_insert.save_to_db` (cron 15 menit, `hooks.py:scheduler_events`) yang memindahkannya ke DB
//! belum ada (STUB S-MISC-04, M5); oracle menjalankan site dengan scheduler mati, jadi antreannya juga tidak pernah
//! sampai ke DB. Kunci `insert_queue_for_*` termasuk `persistent_cache_keys` upstream (tidak dihapus
//! `clear_cache()`), tetapi ikut terhapus pola `*{doctype}*` `clear_doctype_cache` seperti upstream.

use karat_core::cache::{CacheError, SiteCache};
use karat_core::json::py_json_dumps;
use karat_core::{Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;

/// `queue_prefix` upstream.
pub const QUEUE_PREFIX: &str = "insert_queue_for_";

/// Kunci list (tanpa prefix DB) untuk `doctype`.
pub fn queue_key(doctype: &str) -> String {
    format!("{QUEUE_PREFIX}{doctype}")
}

/// Hasil [`push`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// Masuk antrean Redis.
    Queued,
    /// Redis tidak terjangkau dan `records` tidak memuat dict yang bisa di-insert (string, dict, atau list tanpa
    /// elemen dict): fallback upstream tidak menyimpan apa pun.
    Skipped,
    /// Redis tidak terjangkau dan `records` list dengan elemen dict: upstream insert elemen itu langsung ke DB.
    NeedsInsert,
}

/// `deferred_insert(doctype, records)`: list/dict -> `json.dumps(records)` (pemisah default `", "`/`": "`,
/// `ensure_ascii`), string apa adanya; lalu `frappe.cache.rpush(f"{queue_prefix}{doctype}", _records)`.
///
/// Redis yang tidak terjangkau (`redis.exceptions.ConnectionError`): upstream jatuh ke `insert_record` per elemen
/// `records`. Untuk string (per karakter), dict (per key), dan elemen list yang bukan dict, `insert_record` gagal
/// di `record.update` lalu ditelan (hanya log), jadi tidak ada yang tersimpan; Karat meniru itu. Elemen list
/// berupa dict di-insert langsung ke DB (`frappe.get_doc(record).insert()`), yang belum di-port: D-4 (STUB
/// S-MISC-04). Error Redis lain diteruskan (500).
pub async fn deferred_insert(ctx: &mut Ctx, doctype: &str, records: &Json) -> FrappeResult<()> {
    match push(&ctx.site.cache, doctype, records)
        .await
        .map_err(FrappeError::from)?
    {
        Pushed::Queued | Pushed::Skipped => Ok(()),
        // STUB S-MISC-04: fallback insert_record saat Redis tidak terjangkau.
        Pushed::NeedsInsert => Err(ctx.not_implemented(format!(
            "deferred_insert {doctype} saat Redis tidak terjangkau (fallback insert_record ke DB)"
        ))),
    }
}

/// Bagian `deferred_insert` di atas cache site: `RPUSH` teks, atau keputusan fallback saat Redis mati.
pub async fn push(cache: &SiteCache, doctype: &str, records: &Json) -> Result<Pushed, CacheError> {
    let text = match records {
        Json::String(s) => s.clone(),
        // `json.dumps` untuk list/dict; tipe lain tidak terjadi lewat pemanggil Karat (selalu list atau string).
        other => py_json_dumps(other),
    };
    match cache.rpush_raw(&queue_key(doctype), &text).await {
        Ok(_) => Ok(Pushed::Queued),
        Err(CacheError::Connection(e)) => {
            tracing::warn!(doctype, error = %e, "Redis Karat tidak terjangkau saat deferred_insert");
            // `for record in records: insert_record(record, doctype)`: string diiterasi per karakter, dict per
            // key, list per elemen. Hanya elemen dict yang lolos `record.update(...)`; sisanya gagal dengan
            // `AttributeError`, dicatat `frappe.logger().error`, lalu dilewati.
            let skipped: Vec<&str> = match records {
                Json::String(s) => vec!["str"; s.chars().count()],
                Json::Object(m) => vec!["str"; m.len()],
                Json::Array(items) => items
                    .iter()
                    .filter(|r| !r.is_object())
                    .map(py_type_name)
                    .collect(),
                _ => Vec::new(),
            };
            for t in skipped {
                tracing::error!(
                    "Error while inserting deferred {doctype} record: '{t}' object has no attribute 'update'"
                );
            }
            if matches!(records, Json::Array(items) if items.iter().any(Json::is_object)) {
                Ok(Pushed::NeedsInsert)
            } else {
                Ok(Pushed::Skipped)
            }
        }
        Err(e) => Err(e),
    }
}

/// Nama tipe Python untuk nilai JSON hasil `json.loads`.
fn py_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// Isi antrean `insert_queue_for_<doctype>` (urutan `rpush`), untuk uji dan job `save_to_db` M5.
pub async fn queued(cache: &SiteCache, doctype: &str) -> Result<Vec<String>, CacheError> {
    cache.lrange_raw(&queue_key(doctype), 0, -1).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::cache::MemoryBackend;
    use serde_json::json;
    use std::sync::Arc;

    #[tokio::test]
    async fn rpush_teks_json_dumps_tanpa_batas() {
        let backend = Arc::new(MemoryBackend::default());
        let cache = SiteCache::new(backend.clone(), "karat_t");
        let records = json!([{"user": "Administrator", "route": "List/KT Simple/List", "creation": "2026-12-07 16:06:01", "x": "é"}]);
        assert_eq!(
            push(&cache, "Route History", &records).await.unwrap(),
            Pushed::Queued
        );
        assert_eq!(
            push(&cache, "Route History", &json!("[]")).await.unwrap(),
            Pushed::Queued
        );
        for _ in 0..10_005 {
            push(&cache, "Error Log", &json!("{}")).await.unwrap();
        }
        assert_eq!(
            queued(&cache, "Route History").await.unwrap(),
            vec![
                r#"[{"user": "Administrator", "route": "List/KT Simple/List", "creation": "2026-12-07 16:06:01", "x": "\u00e9"}]"#,
                "[]"
            ]
        );
        assert_eq!(cache.llen(&queue_key("Error Log")).await.unwrap(), 10_005);
        assert_eq!(
            backend.all_keys(),
            vec![
                "karat_t|insert_queue_for_Error Log",
                "karat_t|insert_queue_for_Route History"
            ]
        );
    }

    #[tokio::test]
    async fn redis_mati_list_perlu_insert_string_dilewati() {
        let backend = Arc::new(MemoryBackend::default());
        backend.set_unreachable(true);
        let cache = SiteCache::new(backend, "karat_t");
        assert_eq!(
            push(&cache, "Route History", &json!("[{}]")).await.unwrap(),
            Pushed::Skipped
        );
        assert_eq!(
            push(&cache, "Route History", &json!([{}])).await.unwrap(),
            Pushed::NeedsInsert
        );
        // dict diiterasi per key (string): tidak ada yang di-insert.
        assert_eq!(
            push(&cache, "Route History", &json!({"route": "x"}))
                .await
                .unwrap(),
            Pushed::Skipped
        );
        assert_eq!(
            push(&cache, "Route History", &json!(["a", 1, [2]]))
                .await
                .unwrap(),
            Pushed::Skipped
        );
        assert_eq!(
            push(&cache, "Route History", &json!(["a", {"route": "x"}]))
                .await
                .unwrap(),
            Pushed::NeedsInsert
        );
    }
}
