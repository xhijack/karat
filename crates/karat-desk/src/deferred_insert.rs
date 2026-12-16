//! `frappe/deferred_insert.py`: catatan yang disisipkan belakangan (Route History, Access Log, Error Log, dst.).
//!
//! - `deferred_insert(doctype, records)`: `json.dumps(records)` (atau string apa adanya) di-`RPUSH` ke list Redis Karat
//!   `<db_name>|insert_queue_for_<doctype>` tanpa batas panjang, seperti upstream; request itu sendiri tidak menulis
//!   DB. Redis tidak terjangkau: `insert_record` per elemen `records` (M5 S20, sebelumnya D-4 S-MISC-04).
//! - Job scheduler `frappe.deferred_insert.save_to_db` (cron 15 menit, `hooks.py:scheduler_events`; M5 S20): setiap
//!   kunci `insert_queue_for_*`, `LPOP` sampai kosong atau lebih dari 10.000 catatan, `insert_record` per catatan,
//!   commit setiap 100 catatan; deadlock/timeout: rollback, catatan yang belum ter-commit dikembalikan ke depan
//!   antrean (`LPUSH`), galat diteruskan (job diulang pelaksana, `execute_job`).
//!
//! Kunci `insert_queue_for_*` termasuk `persistent_cache_keys` upstream (tidak dihapus `clear_cache()`), tetapi ikut
//! terhapus pola `*{doctype}*` `clear_doctype_cache` seperti upstream. Penulis antrean Error Log
//! (`Document.deferred_insert`, `karat_doc::error_log::deferred_insert`) memakai kunci yang sama dan dipindah ke DB
//! oleh job yang sama; keduanya port fungsi upstream yang berbeda, jadi tidak digabung.

use karat_core::cache::{CacheError, SiteCache};
use karat_core::json::py_json_dumps;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};
use std::sync::{Arc, OnceLock};

/// `queue_prefix` upstream.
pub const QUEUE_PREFIX: &str = "insert_queue_for_";

/// Path bertitik job `save_to_db`.
pub const SAVE_TO_DB: &str = "frappe.deferred_insert.save_to_db";

/// Batas catatan per kunci per job (`record_count <= 10000`).
const MAX_RECORDS_PER_KEY: u64 = 10_000;

/// Perintah Redis `redis_cache` mentah yang tidak ada di `SiteCache` (`LPOP` untuk `save_to_db`, `SISMEMBER` untuk
/// `has_app_update_notifications` boot). Dipasang komposisi (`karat_cli::registry`, implementasi di atas klien Redis
/// `karat-jobs`), karena `karat-desk` tidak bergantung ke `karat-jobs` di luar uji.
pub trait RawCache: Send + Sync + 'static {
    /// `frappe.cache.lpop(key)`.
    fn lpop<'a>(
        &'a self,
        site: &'a Site,
        key: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<String>>>;
    /// `frappe.cache.sismember(key, member)`.
    fn sismember<'a>(
        &'a self,
        site: &'a Site,
        key: &'a str,
        member: &'a str,
    ) -> BoxFuture<'a, FrappeResult<bool>>;
}

static RAW_CACHE: OnceLock<Arc<dyn RawCache>> = OnceLock::new();

/// Pasang [`RawCache`] proses (sekali; pemasangan berikutnya diabaikan).
pub fn install_raw_cache(ops: Arc<dyn RawCache>) {
    let _ = RAW_CACHE.set(ops);
}

fn raw_cache() -> Option<&'static Arc<dyn RawCache>> {
    RAW_CACHE.get()
}

/// `frappe.cache.lpop(key)` lewat [`RawCache`]; tanpa jembatan (komposisi tidak lengkap) galat.
async fn lpop(site: &Site, key: &str) -> FrappeResult<Option<String>> {
    match raw_cache() {
        Some(ops) => ops.lpop(site, key).await,
        None => Err(FrappeError::internal(
            "deferred_insert.save_to_db: RawCache belum dipasang (komposisi karat_cli::registry)",
        )),
    }
}

/// `frappe.cache.sismember(key, member)` lewat [`RawCache`]. Tanpa jembatan (uji crate ini tanpa komposisi): kunci
/// yang tidak ada = `False` seperti `SISMEMBER`; kunci yang ada tidak bisa diperiksa: galat.
pub async fn sismember(site: &Site, key: &str, member: &str) -> FrappeResult<bool> {
    if let Some(ops) = raw_cache() {
        return ops.sismember(site, key, member).await;
    }
    if !site.cache.exists(key).await.map_err(FrappeError::from)? {
        return Ok(false);
    }
    Err(FrappeError::internal(format!(
        "sismember {key}: RawCache belum dipasang (komposisi karat_cli::registry)"
    )))
}

/// Kunci list (tanpa prefix DB) untuk `doctype`.
pub fn queue_key(doctype: &str) -> String {
    format!("{QUEUE_PREFIX}{doctype}")
}

/// Hasil [`push`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// Masuk antrean Redis.
    Queued,
    /// Redis tidak terjangkau (`redis.exceptions.ConnectionError`): pemanggil jatuh ke `insert_record` per elemen.
    Unreachable,
}

/// `deferred_insert(doctype, records)`: list/dict -> `json.dumps(records)` (pemisah default `", "`/`": "`,
/// `ensure_ascii`), string apa adanya; lalu `frappe.cache.rpush(f"{queue_prefix}{doctype}", _records)`.
///
/// Redis yang tidak terjangkau: `for record in records: insert_record(record, doctype)`. String diiterasi per
/// karakter dan dict per key (keduanya gagal di `record.update` lalu hanya dicatat), elemen list yang dict di-insert
/// ke DB. Error Redis lain diteruskan (500).
pub async fn deferred_insert(ctx: &mut Ctx, doctype: &str, records: &Json) -> FrappeResult<()> {
    match push(&ctx.site.cache, doctype, records)
        .await
        .map_err(FrappeError::from)?
    {
        Pushed::Queued => Ok(()),
        Pushed::Unreachable => {
            for mut record in iter_records(records)? {
                insert_record(ctx, &mut record, doctype).await?;
            }
            Ok(())
        }
    }
}

/// Bagian `deferred_insert` di atas cache site: `RPUSH` teks.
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
            Ok(Pushed::Unreachable)
        }
        Err(e) => Err(e),
    }
}

/// `for record in records` Python: list per elemen, dict per key, string per karakter; tipe lain `TypeError`
/// ("'int' object is not iterable").
fn iter_records(records: &Json) -> FrappeResult<Vec<Json>> {
    match records {
        Json::Array(items) => Ok(items.clone()),
        Json::Object(m) => Ok(m.keys().map(|k| Json::from(k.clone())).collect()),
        Json::String(s) => Ok(s.chars().map(|c| Json::from(c.to_string())).collect()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py_type_name(other)),
        )),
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

/// `QueryDeadlockError`/`QueryTimeoutError` (diteruskan `insert_record` dan `save_to_db`).
fn is_deadlock_or_timeout(e: &FrappeError) -> bool {
    matches!(
        e.exc,
        ExcType::QueryDeadlockError | ExcType::QueryTimeoutError
    )
}

/// `frappe.get_doc(record)` + `doc.flags.keep_user_and_timestamp = True` + `doc.insert()` (izin dicek seperti
/// upstream; job berjalan sebagai Administrator).
async fn insert_doc(ctx: &mut Ctx, record: Map<String, Json>) -> FrappeResult<()> {
    let mut st = karat_doc::DocState::from_dict(ctx, record).await?;
    st.from_client = false;
    st.flags.keep_user_and_timestamp = true;
    karat_doc::lifecycle::insert(ctx, &mut st).await
}

/// `insert_record(record, doctype)`: `record.update({"doctype": doctype})` (dict diubah di tempat, ikut terbawa bila
/// dikembalikan ke antrean), insert; `true` bila tersimpan. Deadlock/timeout diteruskan; galat lain dicatat
/// `frappe.logger().error("Error while inserting deferred {doctype} record: {e}")` lalu `false`.
pub async fn insert_record(ctx: &mut Ctx, record: &mut Json, doctype: &str) -> FrappeResult<bool> {
    let Json::Object(m) = record else {
        tracing::error!(
            "Error while inserting deferred {doctype} record: '{}' object has no attribute 'update'",
            py_type_name(record)
        );
        return Ok(false);
    };
    m.insert("doctype".into(), Json::from(doctype));
    match insert_doc(ctx, m.clone()).await {
        Ok(()) => Ok(true),
        Err(e) if is_deadlock_or_timeout(&e) => Err(e),
        Err(e) => {
            tracing::error!(
                "Error while inserting deferred {doctype} record: {}",
                e.message
            );
            Ok(false)
        }
    }
}

/// `get_key_name(key)`: `cstr(key).split("|")[1]`.
fn get_key_name(key: &str) -> Option<&str> {
    key.split('|').nth(1)
}

/// `get_doctype_name(key)`: `cstr(key).split(queue_prefix)[1]`.
fn get_doctype_name(key: &str) -> Option<&str> {
    key.split(QUEUE_PREFIX).nth(1)
}

/// `frappe.db.commit()` di tengah job (item after-commit yang siap ikut dijalankan).
async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `save_to_db()` (lihat dokumen modul).
pub async fn save_to_db(ctx: &mut Ctx) -> FrappeResult<()> {
    let keys = ctx
        .site
        .cache
        .get_keys(QUEUE_PREFIX)
        .await
        .map_err(FrappeError::from)?;
    for key in keys {
        let (Some(queue_key), Some(doctype)) = (get_key_name(&key), get_doctype_name(&key)) else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        };
        let (queue_key, doctype) = (queue_key.to_owned(), doctype.to_owned());
        let mut record_count: u64 = 0;
        let mut uncommitted: Vec<Json> = Vec::new();
        while record_count <= MAX_RECORDS_PER_KEY
            && ctx
                .site
                .cache
                .llen(&queue_key)
                .await
                .map_err(FrappeError::from)?
                > 0
        {
            let Some(raw) = lpop(&ctx.site, &queue_key).await? else {
                // `None.decode(...)`: antrean dikosongkan proses lain di antara llen dan lpop.
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'NoneType' object has no attribute 'decode'",
                ));
            };
            let parsed: Json = serde_json::from_str(&raw)
                .map_err(|e| FrappeError::new(ExcType::JSONDecodeError, e.to_string()))?;
            let mut records = match parsed {
                Json::Object(m) => vec![Json::Object(m)],
                other => iter_records(&other)?,
            };
            for index in 0..records.len() {
                record_count += 1;
                match insert_record(ctx, &mut records[index], &doctype).await {
                    Ok(true) => uncommitted.push(records[index].clone()),
                    Ok(false) => {}
                    Err(e) => {
                        ctx.db.rollback_and_chain().await?;
                        let mut retry = std::mem::take(&mut uncommitted);
                        retry.extend(records[index..].iter().cloned());
                        ctx.site
                            .cache
                            .lpush_raw(&queue_key, &py_json_dumps(&Json::Array(retry)))
                            .await
                            .map_err(FrappeError::from)?;
                        return Err(e);
                    }
                }
                if record_count.is_multiple_of(100) {
                    commit(ctx).await?;
                    uncommitted.clear();
                }
            }
        }
    }
    Ok(())
}

fn save_to_db_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        save_to_db(ctx).await?;
        Ok(None)
    })
}

/// Daftarkan job `frappe.deferred_insert.save_to_db`.
pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(SAVE_TO_DB, save_to_db_job));
}

/// Isi antrean `insert_queue_for_<doctype>` (urutan `rpush`), untuk uji.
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
    async fn redis_mati_jatuh_ke_insert_record() {
        let backend = Arc::new(MemoryBackend::default());
        backend.set_unreachable(true);
        let cache = SiteCache::new(backend, "karat_t");
        assert_eq!(
            push(&cache, "Route History", &json!([{}])).await.unwrap(),
            Pushed::Unreachable
        );
    }

    #[test]
    fn iterasi_records_seperti_python() {
        assert_eq!(
            iter_records(&json!([{"a": 1}, "b"])).unwrap(),
            vec![json!({"a": 1}), json!("b")]
        );
        assert_eq!(
            iter_records(&json!({"route": "x", "user": "y"})).unwrap(),
            vec![json!("route"), json!("user")]
        );
        assert_eq!(
            iter_records(&json!("ab")).unwrap(),
            vec![json!("a"), json!("b")]
        );
        let e = iter_records(&json!(5)).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(e.message, "'int' object is not iterable");
    }

    #[test]
    fn nama_kunci_dan_doctype() {
        let key = "karat_t|insert_queue_for_Route History";
        assert_eq!(get_key_name(key), Some("insert_queue_for_Route History"));
        assert_eq!(get_doctype_name(key), Some("Route History"));
        assert_eq!(get_key_name("tanpa_pipa"), None);
    }

    /// Ketiga DocType antrean `deferred_insert` di Karat (Route History, Access Log, API Request Log) berkelas tanpa
    /// hook/init di manifest controller inti (hanya `clear_old_logs` statis), jadi promosi `Plain` S20 sah (M5-D17).
    #[test]
    fn doctype_antrean_plain_tanpa_hook_manifest() {
        let m = karat_doc::controller::core_manifest().unwrap();
        for dt in ["Route History", "Access Log", "API Request Log"] {
            let c = m.get(dt).unwrap();
            assert!(c.hooks.is_empty(), "{dt}: {:?}", c.hooks);
            assert!(c.init.is_empty(), "{dt}: {:?}", c.init);
            assert!(c.overrides.is_empty(), "{dt}: {:?}", c.overrides);
            assert_eq!(c.bases, vec!["Document"], "{dt}");
        }
    }

    /// `insert_record` (`deferred_insert.py:insert_record`): `keep_user_and_timestamp` mempertahankan `owner` dan
    /// `creation` rekaman antrean; DocType yang belum di-port dicatat dan `false`. Transaksi di-rollback.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib deferred_insert
    /// ```
    #[tokio::test]
    async fn insert_record_mempertahankan_owner_dan_creation_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::none(),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        let route = format!("app/s20-{}", std::process::id());
        let mut rec = json!({
            "route": route,
            "user": "user_limited@example.com",
            "owner": "user_limited@example.com",
            "creation": "2026-12-01 10:00:00.000001",
            "modified": "2026-12-01 10:00:00.000001",
        });
        assert!(
            insert_record(&mut ctx, &mut rec, "Route History")
                .await
                .unwrap()
        );
        assert_eq!(rec["doctype"], json!("Route History"));
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `owner`, cast(`creation` as char) as `c` from `tabRoute History` where `route` = ?",
            &[karat_core::Value::Str(route.clone())],
        )
        .await
        .unwrap();
        let row = rows.first().unwrap();
        assert_eq!(
            row["owner"],
            karat_core::Value::Str("user_limited@example.com".into())
        );
        let karat_core::Value::Str(c) = &row["c"] else {
            panic!("{row:?}");
        };
        assert!(c.starts_with("2026-12-01 10:00:00"), "{c}");
        // DocType tanpa controller Karat (D-4) dicatat dan dilewati, seperti `except Exception` upstream.
        let mut bad = json!({"subject": "s20"});
        assert!(!insert_record(&mut ctx, &mut bad, "Address").await.unwrap());
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
