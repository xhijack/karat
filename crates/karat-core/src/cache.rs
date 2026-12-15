//! Cache Redis per site (M2-D3), padanan `frappe.cache` (`utils/redis_wrapper.py:RedisWrapper`).
//!
//! - [`CacheBackend`]: perintah Redis mentah (byte) sebagai objek trait, supaya karat-core tidak bergantung pada
//!   crate `redis`. Backend Redis nyata (`ConnectionManager`, fail-open, bus pub/sub) ada di `karat_db::cache`;
//!   [`MemoryBackend`] untuk uji tanpa Redis.
//! - [`SiteCache`]: fasad per site. Kunci diberi prefix `<db_name>|` seperti `RedisWrapper.make_key` (satu server
//!   Redis dipakai semua instans Karat di server ini, M2-D1); `user:<user>:<key>` lewat [`SiteCache::user_key`].
//!   Nilai disimpan sebagai JSON kompak, bukan pickle: Karat tidak berbagi Redis dengan Frappe (SPEC "Larangan
//!   berbagi state"), jadi format internal bebas. List (`rpush`) menyimpan teks apa adanya seperti upstream.
//! - Fail-open seperti `RedisWrapper`: [`CacheError::Connection`] ditelan (miss/no-op) **hanya** pada perintah yang
//!   upstream bungkus `suppress(redis.exceptions.ConnectionError)` (`get_value`, `set_value`, `hget`, `hset`,
//!   `hdel`, `hdel_names`, `delete_value`, `get_keys`, `delete_keys`, `exists`, `hkeys`). `hgetall`, `rpush`,
//!   `lrange`, `llen` meneruskannya, seperti upstream. Error protokol dan serialisasi tidak pernah ditelan (gaps C2).
//!   Peringatan log untuk Redis yang tidak terjangkau dicatat backend (sekali per putus).
//! - [`CacheEpochs`], [`EpochMap`]: cache L1 per proses yang dikosongkan saat pesan invalidasi lintas proses
//!   (kanal `<db_name>|karat:invalidate`, [`Invalidation`]) tiba atau saat bus pub/sub tersambung ulang (M2-D4,
//!   FR-META-3). Padanan efek `ClientCache` upstream (`CLIENT TRACKING`) tanpa meniru mekanismenya.

use crate::BoxFuture;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Nama kanal invalidasi (tanpa prefix). Kanal lengkap `<db_name>|karat:invalidate`; bus berlangganan pola
/// [`INVALIDATE_PATTERN`].
pub const INVALIDATE_CHANNEL: &str = "karat:invalidate";
/// Pola `PSUBSCRIBE` bus invalidasi: semua DB pada satu server Redis.
pub const INVALIDATE_PATTERN: &str = "*|karat:invalidate";

/// Pola kunci site (tanpa prefix `<db_name>|`) yang tidak dihapus `frappe.clear_cache()` (M5-D11 b): padanan
/// `hooks.py:persistent_cache_keys` frappe (`changelog-*`, `insert_queue_for_*`, `recorder-*`, `global_search_queue`,
/// `monitor-transactions`, `rate-limit-counter-*`, `rl:*`, `concurrency:*`, `pulse-client:*`) ditambah
/// [`KARAT_RESERVED_KEYS`]. Satu sumber untuk [`SiteCache::clear_site`].
pub const PERSISTENT_CACHE_KEYS: &[&str] = &[
    "changelog-*",
    "insert_queue_for_*",
    "recorder-*",
    "global_search_queue",
    "monitor-transactions",
    "rate-limit-counter-*",
    "rl:*",
    "concurrency:*",
    "pulse-client:*",
    "karat:jobs:*",
    "karat:sched:*",
];

/// Kunci milik Karat yang upstream simpan di luar keyspace site (antrean RQ `rq:*`, lock scheduler berkas): antrean
/// job (`<db>|karat:jobs:*`, M5-D9) dan lease scheduler (`<db>|karat:sched:*`). Pembuangan cache berpola yang di
/// upstream tidak pernah menjangkau RQ (mis. `client_cache.delete_keys("*{doctype}*")`) melewati kunci ini.
pub const KARAT_RESERVED_KEYS: &[&str] = &["karat:jobs:*", "karat:sched:*"];

/// `cache_manager.py:user_cache_keys`: hash yang field-nya per user (satu sumber untuk `karat_auth::session` dan
/// `karat_meta::cache`, M5-D11 b).
pub const USER_CACHE_KEYS: [&str; 17] = [
    "bootinfo",
    "user_recent",
    "roles",
    "user_doc",
    "lang",
    "defaults",
    "user_permissions",
    "home_page",
    "linked_with",
    "desktop_icons",
    "portal_menu_items",
    "user_perm_can_read",
    "has_role:Page",
    "has_role:Report",
    "allowed_dashboards",
    "desk_sidebar_items",
    "contacts",
];

/// Hash `notification_count:<grup>` (field user) yang ditulis `frappe.desk.notifications.get_notification_info`
/// (M5 S14): grup = `get_notification_config()["for_doctype"]` frappe (`frappe/core/notifications.py` 9-15, tanpa
/// `for_module`). Dibuang `cache_manager.py:clear_user_cache` -> `desk/notifications.py:clear_notifications(user)`
/// (G2). Upstream memakai konfigurasi user sesi (tersaring `subscribed_documents`), Karat selalu kelima grup: hanya
/// lebih segar (pola M5-D11 a), tidak pernah menyimpan hitungan yang upstream buang.
pub const NOTIFICATION_COUNT_GROUPS: [&str; 5] = [
    "Error Log",
    "Communication",
    "ToDo",
    "Event",
    "Workflow Action",
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CacheError {
    /// `redis.exceptions.ConnectionError`: Redis tidak terjangkau, koneksi putus, atau batas waktu habis.
    #[error("Redis tidak terjangkau: {0}")]
    Connection(String),
    /// Redis menjawab error (`ResponseError`, `WRONGTYPE`, ...) atau balasan tidak terduga.
    #[error("Redis menolak perintah: {0}")]
    Protocol(String),
    /// Nilai cache bukan JSON yang diharapkan pemanggil (padanan `pickle.loads` yang gagal).
    #[error("nilai cache {key} tidak bisa di-(de)serialisasi: {message}")]
    Serde { key: String, message: String },
}

impl CacheError {
    pub fn is_connection(&self) -> bool {
        matches!(self, CacheError::Connection(_))
    }
}

/// Error cache yang tidak ditelan menjadi exception 500 di jalur request (oracle: `redis.exceptions.*` atau
/// `pickle.UnpicklingError`).
impl From<CacheError> for crate::FrappeError {
    fn from(err: CacheError) -> Self {
        tracing::error!(error = %err, "error cache Redis");
        crate::FrappeError::internal(err)
    }
}

pub type CacheResult<T> = Result<T, CacheError>;

/// Isi hash Redis: pasangan (field, nilai mentah).
pub type HashEntries = Vec<(String, Vec<u8>)>;

/// Fail-open seperti `suppress(redis.exceptions.ConnectionError)`: koneksi gagal menjadi `fallback`.
fn swallow<T>(res: CacheResult<T>, fallback: T) -> CacheResult<T> {
    match res {
        Err(CacheError::Connection(_)) => Ok(fallback),
        other => other,
    }
}

/// Perintah Redis mentah. Semua kunci sudah lengkap (dengan prefix); nilai berupa byte.
pub trait CacheBackend: Send + Sync + fmt::Debug + 'static {
    /// `GET`.
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>>;
    /// `SET key value [EX ttl]`.
    fn set<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        ttl: Option<Duration>,
    ) -> BoxFuture<'a, CacheResult<()>>;
    /// `UNLINK key...`; jumlah kunci yang terhapus.
    fn delete<'a>(&'a self, keys: &'a [String]) -> BoxFuture<'a, CacheResult<u64>>;
    /// Kunci yang cocok dengan pola glob Redis (`SCAN MATCH`, tidak memblokir server seperti `KEYS`).
    fn keys<'a>(&'a self, pattern: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>>;
    /// `EXISTS key`.
    fn exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<bool>>;
    /// `HGET`.
    fn hget<'a>(
        &'a self,
        key: &'a str,
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>>;
    /// `HSET key field value`.
    fn hset<'a>(
        &'a self,
        key: &'a str,
        field: &'a str,
        value: Vec<u8>,
    ) -> BoxFuture<'a, CacheResult<()>>;
    /// `HDEL key field...`; jumlah field yang terhapus.
    fn hdel<'a>(&'a self, key: &'a str, fields: &'a [String]) -> BoxFuture<'a, CacheResult<u64>>;
    /// `MULTI; HDEL k1 field; HDEL k2 field; ...; EXEC` (`RedisWrapper.hdel_names`).
    fn hdel_names<'a>(
        &'a self,
        keys: &'a [String],
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<()>>;
    /// `HGETALL` sebagai pasangan berurutan (urutan hash Redis tidak bermakna).
    fn hgetall<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<HashEntries>>;
    /// `HKEYS`.
    fn hkeys<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>>;
    /// `RPUSH key value...`; panjang list sesudahnya.
    fn rpush<'a>(&'a self, key: &'a str, values: &'a [Vec<u8>]) -> BoxFuture<'a, CacheResult<u64>>;
    /// `LRANGE key start stop` (indeks negatif dari akhir seperti Redis).
    fn lrange<'a>(
        &'a self,
        key: &'a str,
        start: i64,
        stop: i64,
    ) -> BoxFuture<'a, CacheResult<Vec<Vec<u8>>>>;
    /// `LLEN`.
    fn llen<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<u64>>;
    /// `LPUSH key value`; panjang list sesudahnya. M5 S9 (`utils/global_search.py:sync_value_in_queue`).
    fn lpush<'a>(&'a self, key: &'a str, value: Vec<u8>) -> BoxFuture<'a, CacheResult<u64>>;
    /// `RPOP key`: elemen terakhir, `None` bila list kosong atau tidak ada (list kosong dihapus seperti Redis). M5 S9
    /// (`utils/global_search.py:sync_global_search`).
    fn rpop<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>>;
    /// `PING`.
    fn ping(&self) -> BoxFuture<'_, CacheResult<()>>;
    /// `PUBLISH channel payload`; jumlah penerima.
    fn publish<'a>(&'a self, channel: &'a str, payload: &'a str)
    -> BoxFuture<'a, CacheResult<u64>>;
    /// `SET key value EX secs NX` (redis-py `set(name, value, ex=secs, nx=True)`); `true` bila tertulis. M5 S8
    /// (`frappe/rate_limiter.py:rate_limit`).
    fn set_nx_ex<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        secs: u64,
    ) -> BoxFuture<'a, CacheResult<bool>>;
    /// `INCRBY key by`; nilai sesudahnya (kunci baru mulai dari 0, expiry kunci lama dipertahankan).
    fn incrby<'a>(&'a self, key: &'a str, by: i64) -> BoxFuture<'a, CacheResult<i64>>;
    /// `TTL key`: detik tersisa (dibulatkan seperti Redis), -1 tanpa expiry, -2 bila kunci tidak ada.
    fn ttl<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<i64>>;
    /// `EXPIRE key secs`; `true` bila kunci ada.
    fn expire<'a>(&'a self, key: &'a str, secs: u64) -> BoxFuture<'a, CacheResult<bool>>;
}

/// Fasad cache satu site (`frappe.cache` dengan `conf.db_name` site itu). Murah di-clone.
#[derive(Clone)]
pub struct SiteCache {
    backend: Arc<dyn CacheBackend>,
    db_name: Arc<str>,
}

impl fmt::Debug for SiteCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SiteCache")
            .field("db_name", &self.db_name)
            .field("backend", &self.backend)
            .finish()
    }
}

impl SiteCache {
    /// Cache untuk DB `db_name` di atas `backend`. `db_name` = `conf.db_name` site (prefix `<db_name>|`).
    pub fn new(backend: Arc<dyn CacheBackend>, db_name: &str) -> Self {
        Self {
            backend,
            db_name: Arc::from(db_name),
        }
    }

    /// Cache di atas [`MemoryBackend`] baru (uji tanpa Redis).
    pub fn memory(db_name: &str) -> Self {
        Self::new(Arc::new(MemoryBackend::default()), db_name)
    }

    pub fn db_name(&self) -> &str {
        &self.db_name
    }

    pub fn backend(&self) -> &Arc<dyn CacheBackend> {
        &self.backend
    }

    /// `RedisWrapper.make_key(key)`: `"<db_name>|<key>"`.
    pub fn make_key(&self, key: &str) -> String {
        format!("{}|{key}", self.db_name)
    }

    /// Bagian kunci per user `RedisWrapper.make_key(key, user=user)`: `"user:<user>:<key>"` (prefix DB ditambahkan
    /// method lain seperti kunci biasa).
    pub fn user_key(user: &str, key: &str) -> String {
        format!("user:{user}:{key}")
    }

    /// Kanal invalidasi DB ini: `"<db_name>|karat:invalidate"`.
    pub fn invalidate_channel(&self) -> String {
        self.make_key(INVALIDATE_CHANNEL)
    }

    /// `get_value(key)` tanpa generator: None bila tidak ada atau Redis tidak terjangkau.
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> CacheResult<Option<T>> {
        let key = self.make_key(key);
        match swallow(self.backend.get(&key).await, None)? {
            Some(bytes) => decode(&key, &bytes).map(Some),
            None => Ok(None),
        }
    }

    /// `set_value(key, val, expires_in_sec=ttl)`.
    pub async fn set<T: Serialize + ?Sized>(
        &self,
        key: &str,
        value: &T,
        ttl: Option<Duration>,
    ) -> CacheResult<()> {
        let key = self.make_key(key);
        let bytes = encode(&key, value)?;
        swallow(self.backend.set(&key, bytes, ttl).await, ())
    }

    /// `hget(name, key)`: None bila tidak ada atau Redis tidak terjangkau.
    pub async fn hget<T: DeserializeOwned>(
        &self,
        name: &str,
        field: &str,
    ) -> CacheResult<Option<T>> {
        let key = self.make_key(name);
        match swallow(self.backend.hget(&key, field).await, None)? {
            Some(bytes) => decode(&key, &bytes).map(Some),
            None => Ok(None),
        }
    }

    /// `hset(name, key, value)`.
    pub async fn hset<T: Serialize + ?Sized>(
        &self,
        name: &str,
        field: &str,
        value: &T,
    ) -> CacheResult<()> {
        let key = self.make_key(name);
        let bytes = encode(&key, value)?;
        swallow(self.backend.hset(&key, field, bytes).await, ())
    }

    /// `hdel(name, keys)`.
    pub async fn hdel(&self, name: &str, fields: &[&str]) -> CacheResult<()> {
        if fields.is_empty() {
            return Ok(());
        }
        let key = self.make_key(name);
        let fields: Vec<String> = fields.iter().map(|f| (*f).to_owned()).collect();
        swallow(self.backend.hdel(&key, &fields).await.map(|_| ()), ())
    }

    /// `hdel_names(names, key)`: hapus `field` dari beberapa hash dalam satu `MULTI`/`EXEC`
    /// (`cache_manager.py:clear_user_cache`).
    pub async fn hdel_names(&self, names: &[&str], field: &str) -> CacheResult<()> {
        if names.is_empty() {
            return Ok(());
        }
        let keys: Vec<String> = names.iter().map(|n| self.make_key(n)).collect();
        swallow(self.backend.hdel_names(&keys, field).await, ())
    }

    /// `hgetall(name)`. Seperti upstream, Redis yang tidak terjangkau **tidak** ditelan.
    pub async fn hgetall<T: DeserializeOwned>(&self, name: &str) -> CacheResult<Vec<(String, T)>> {
        let key = self.make_key(name);
        self.backend
            .hgetall(&key)
            .await?
            .into_iter()
            .map(|(field, bytes)| decode(&key, &bytes).map(|v| (field, v)))
            .collect()
    }

    /// `hkeys(name)`: `[]` bila Redis tidak terjangkau.
    pub async fn hkeys(&self, name: &str) -> CacheResult<Vec<String>> {
        let key = self.make_key(name);
        swallow(self.backend.hkeys(&key).await, Vec::new())
    }

    /// `exists(key)`: false bila Redis tidak terjangkau.
    pub async fn exists(&self, key: &str) -> CacheResult<bool> {
        let key = self.make_key(key);
        swallow(self.backend.exists(&key).await, false)
    }

    /// `delete_value(keys)`.
    pub async fn delete(&self, keys: &[&str]) -> CacheResult<()> {
        if keys.is_empty() {
            return Ok(());
        }
        let keys: Vec<String> = keys.iter().map(|k| self.make_key(k)).collect();
        swallow(self.backend.delete(&keys).await.map(|_| ()), ())
    }

    /// `get_keys(key)`: kunci lengkap (dengan prefix) yang diawali `key`, pola glob `<db_name>|<key>*` apa adanya
    /// seperti upstream (karakter glob di `key` tidak di-escape). `[]` bila Redis tidak terjangkau.
    pub async fn get_keys(&self, key: &str) -> CacheResult<Vec<String>> {
        let pattern = self.make_key(&format!("{key}*"));
        swallow(self.backend.keys(&pattern).await, Vec::new())
    }

    /// `delete_keys(key)`: hapus semua kunci `<db_name>|<key>*`; jumlah yang terhapus.
    pub async fn delete_keys(&self, key: &str) -> CacheResult<u64> {
        self.delete_pattern(&format!("{key}*")).await
    }

    /// Hapus semua kunci yang cocok dengan pola glob `<db_name>|<pattern>` (mis. `*KT Simple*` untuk
    /// `_clear_doctype_cache_from_redis`); jumlah yang terhapus, 0 bila Redis tidak terjangkau.
    pub async fn delete_pattern(&self, pattern: &str) -> CacheResult<u64> {
        let pattern = self.make_key(pattern);
        let keys = swallow(self.backend.keys(&pattern).await, Vec::new())?;
        if keys.is_empty() {
            return Ok(0);
        }
        swallow(self.backend.delete(&keys).await, 0)
    }

    /// Hapus semua kunci `<db_name>|<pattern>` kecuali yang cocok dengan salah satu pola `keep` (relatif prefix, glob
    /// Redis); jumlah yang terhapus, 0 bila Redis tidak terjangkau.
    pub async fn delete_pattern_keep(&self, pattern: &str, keep: &[&str]) -> CacheResult<u64> {
        let full = self.make_key(pattern);
        let keys = swallow(self.backend.keys(&full).await, Vec::new())?;
        let keep: Vec<String> = keep.iter().map(|k| self.make_key(k)).collect();
        let keys: Vec<String> = keys
            .into_iter()
            .filter(|k| !keep.iter().any(|p| glob_match(p.as_bytes(), k.as_bytes())))
            .collect();
        if keys.is_empty() {
            return Ok(0);
        }
        swallow(self.backend.delete(&keys).await, 0)
    }

    /// `frappe.clear_cache()` penuh (`cache_manager.py:clear_cache` 311-316): `get_keys("")` (semua `<db_name>|*`)
    /// dikurangi `get_keys(<pola>)` setiap pola `persistent` (biasanya [`PERSISTENT_CACHE_KEYS`]), lalu dihapus.
    /// Hanya keyspace DB ini; tidak pernah `FLUSHALL`. Jumlah kunci yang terhapus.
    pub async fn clear_site(&self, persistent: &[&str]) -> Result<u64, CacheError> {
        self.delete_pattern_keep("*", persistent).await
    }

    /// `rpush(key, value)` dengan teks apa adanya (deferred insert menyimpan `json.dumps`). Tidak ditelan.
    pub async fn rpush_raw(&self, key: &str, value: &str) -> CacheResult<u64> {
        let key = self.make_key(key);
        self.backend.rpush(&key, &[value.as_bytes().to_vec()]).await
    }

    /// `lrange(key, start, stop)` sebagai teks. Tidak ditelan.
    pub async fn lrange_raw(&self, key: &str, start: i64, stop: i64) -> CacheResult<Vec<String>> {
        let key = self.make_key(key);
        self.backend
            .lrange(&key, start, stop)
            .await?
            .into_iter()
            .map(|b| {
                String::from_utf8(b).map_err(|e| CacheError::Serde {
                    key: key.clone(),
                    message: e.to_string(),
                })
            })
            .collect()
    }

    /// `llen(key)`. Tidak ditelan.
    pub async fn llen(&self, key: &str) -> CacheResult<u64> {
        let key = self.make_key(key);
        self.backend.llen(&key).await
    }

    /// `lpush(key, value)` dengan teks apa adanya (`frappe.cache.lpush`, `global_search_queue`). Tidak ditelan:
    /// `utils/global_search.py:sync_value_in_queue` menangkap `ConnectionError` sendiri. M5 S9.
    pub async fn lpush_raw(&self, key: &str, value: &str) -> CacheResult<u64> {
        let key = self.make_key(key);
        self.backend.lpush(&key, value.as_bytes().to_vec()).await
    }

    /// `rpop(key)` sebagai teks (`frappe.cache.rpop`, `sync_global_search`). Tidak ditelan. M5 S9.
    pub async fn rpop_raw(&self, key: &str) -> CacheResult<Option<String>> {
        let key = self.make_key(key);
        match self.backend.rpop(&key).await? {
            Some(b) => String::from_utf8(b)
                .map(Some)
                .map_err(|e| CacheError::Serde {
                    key,
                    message: e.to_string(),
                }),
            None => Ok(None),
        }
    }

    /// Perintah mentah `frappe.cache.<redis-py>` atas kunci `<db_name>|key` (`frappe/rate_limiter.py` memanggil
    /// `make_key` lalu `set(..., ex=, nx=True)`, `incrby`, `ttl`, `get`, `expire` milik redis-py langsung). Berbeda
    /// dari method `RedisWrapper` di atas, galat apa pun termasuk Redis yang tidak terjangkau **diteruskan** (500),
    /// seperti upstream (perintah ini tidak dibungkus `suppress`). M5 S8.
    pub async fn raw_set_nx_ex(&self, key: &str, value: &str, secs: u64) -> CacheResult<bool> {
        let key = self.make_key(key);
        self.backend
            .set_nx_ex(&key, value.as_bytes().to_vec(), secs)
            .await
    }

    /// `INCRBY <db_name>|key by` mentah (lihat [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_incrby(&self, key: &str, by: i64) -> CacheResult<i64> {
        let key = self.make_key(key);
        self.backend.incrby(&key, by).await
    }

    /// `TTL <db_name>|key` mentah (lihat [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_ttl(&self, key: &str) -> CacheResult<i64> {
        let key = self.make_key(key);
        self.backend.ttl(&key).await
    }

    /// `EXPIRE <db_name>|key secs` mentah (lihat [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_expire(&self, key: &str, secs: u64) -> CacheResult<bool> {
        let key = self.make_key(key);
        self.backend.expire(&key, secs).await
    }

    /// `GET <db_name>|key` mentah sebagai teks (redis-py `get`, tanpa `pickle`; lihat [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_get(&self, key: &str) -> CacheResult<Option<String>> {
        let key = self.make_key(key);
        match self.backend.get(&key).await? {
            Some(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|e| CacheError::Serde {
                    key,
                    message: e.to_string(),
                }),
            None => Ok(None),
        }
    }

    /// `RedisWrapper.connected()`: PING berhasil.
    pub async fn ping(&self) -> bool {
        self.backend.ping().await.is_ok()
    }

    /// Kirim pesan invalidasi ke semua proses Karat yang memakai DB ini (termasuk proses ini). Redis yang tidak
    /// terjangkau ditelan: bus proses lain juga putus dan mengosongkan L1-nya saat tersambung ulang.
    pub async fn publish_invalidate(&self, msg: &Invalidation) -> CacheResult<()> {
        let channel = self.invalidate_channel();
        let payload = encode(&channel, msg)?;
        let payload = String::from_utf8(payload).map_err(|e| CacheError::Serde {
            key: channel.clone(),
            message: e.to_string(),
        })?;
        swallow(
            self.backend.publish(&channel, &payload).await.map(|_| ()),
            (),
        )
    }
}

fn encode<T: Serialize + ?Sized>(key: &str, value: &T) -> CacheResult<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| CacheError::Serde {
        key: key.to_owned(),
        message: e.to_string(),
    })
}

fn decode<T: DeserializeOwned>(key: &str, bytes: &[u8]) -> CacheResult<T> {
    serde_json::from_slice(bytes).map_err(|e| CacheError::Serde {
        key: key.to_owned(),
        message: e.to_string(),
    })
}

// --- Invalidasi lintas proses (M2-D4) ----------------------------------------------------------------------------

/// Jenis cache L1 per proses yang diinvalidasi lewat bus. `All` mengosongkan semuanya (juga saat bus tersambung
/// ulang, karena pesan selama putus tidak diketahui).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheKind {
    /// Meta, form meta, `is_table`, kolom tabel (karat-meta).
    Meta,
    /// Single DocType (`karat_db::singles`).
    Singles,
    /// `installed_apps` (`karat_db::globals`).
    InstalledApps,
    /// Lingkungan www: template dan `assets.json`.
    Www,
    All,
}

impl CacheKind {
    pub const ALL: [CacheKind; 5] = [
        CacheKind::Meta,
        CacheKind::Singles,
        CacheKind::InstalledApps,
        CacheKind::Www,
        CacheKind::All,
    ];

    fn index(self) -> usize {
        match self {
            CacheKind::Meta => 0,
            CacheKind::Singles => 1,
            CacheKind::InstalledApps => 2,
            CacheKind::Www => 3,
            CacheKind::All => 4,
        }
    }
}

/// Isi pesan kanal `<db_name>|karat:invalidate`, mis. `{"kind":"meta","doctype":"KT Simple"}` atau
/// `{"kind":"all"}`. `doctype` informatif (L1 dikosongkan per jenis).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invalidation {
    pub kind: CacheKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doctype: Option<String>,
}

impl Invalidation {
    pub fn new(kind: CacheKind) -> Self {
        Self {
            kind,
            doctype: None,
        }
    }

    pub fn doctype(kind: CacheKind, doctype: &str) -> Self {
        Self {
            kind,
            doctype: Some(doctype.to_owned()),
        }
    }
}

/// Penanda versi cache L1 sebuah jenis: berubah bila jenis itu atau `All` dinaikkan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpochStamp {
    kind: u64,
    all: u64,
}

/// Epoch per jenis cache untuk satu DB di satu proses. Dibagi semua `Site` ber-DB sama dalam satu registri
/// (`karat_db::Sites`); bus invalidasi menaikkannya.
#[derive(Debug, Default)]
pub struct CacheEpochs {
    counters: [AtomicU64; 5],
}

impl CacheEpochs {
    /// Penanda saat ini. Pengisi L1 mengambilnya **sebelum** memuat nilai dari DB; bila invalidasi tiba selama
    /// memuat, penanda itu sudah basi dan nilai tidak disimpan ([`EpochMap::insert`]).
    pub fn stamp(&self, kind: CacheKind) -> EpochStamp {
        EpochStamp {
            kind: self.counters[kind.index()].load(Ordering::Acquire),
            all: self.counters[CacheKind::All.index()].load(Ordering::Acquire),
        }
    }

    pub fn is_current(&self, kind: CacheKind, stamp: EpochStamp) -> bool {
        self.stamp(kind) == stamp
    }

    /// Naikkan epoch `kind` (`All`: semua jenis menjadi basi).
    pub fn bump(&self, kind: CacheKind) {
        self.counters[kind.index()].fetch_add(1, Ordering::AcqRel);
    }

    /// Nilai mentah epoch `kind` (uji dan diagnosis).
    pub fn current(&self, kind: CacheKind) -> u64 {
        self.counters[kind.index()].load(Ordering::Acquire)
    }
}

/// Peta L1 per proses yang dianggap kosong begitu epoch jenisnya (atau `All`) naik. Opsional berbatas
/// ([`EpochMap::bounded`], M5-D11 c): umur entri dan jumlah kunci maksimum dengan pengusiran FIFO, seperti
/// `utils/redis_wrapper.py:ClientCache` upstream (`ttl=10 * 60`, `maxsize=1024`, "simple FIFO eviction policy").
#[derive(Debug)]
pub struct EpochMap<V> {
    kind: CacheKind,
    limits: Option<L1Limits>,
    inner: RwLock<EpochMapInner<V>>,
}

/// Batas L1 berbatas: umur entri dan jumlah kunci.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct L1Limits {
    pub ttl: Duration,
    pub max_keys: usize,
}

/// Batas `ClientCache` upstream: TTL lokal 600 detik, 1.024 kunci (M5-D11 c).
pub const CLIENT_CACHE_LIMITS: L1Limits = L1Limits {
    ttl: Duration::from_secs(600),
    max_keys: 1024,
};

#[derive(Debug)]
struct EpochMapInner<V> {
    stamp: Option<EpochStamp>,
    map: HashMap<String, (Option<Instant>, V)>,
    /// Urutan sisip kunci (FIFO) untuk peta berbatas; bisa memuat kunci yang sudah dihapus (dilewati saat usir).
    order: std::collections::VecDeque<String>,
}

impl<V: Clone> EpochMap<V> {
    pub fn new(kind: CacheKind) -> Self {
        Self {
            kind,
            limits: None,
            inner: RwLock::new(EpochMapInner {
                stamp: None,
                map: HashMap::new(),
                order: std::collections::VecDeque::new(),
            }),
        }
    }

    /// Peta berbatas `limits` (umur entri dan jumlah kunci, pengusiran FIFO).
    pub fn bounded(kind: CacheKind, limits: L1Limits) -> Self {
        let mut m = Self::new(kind);
        m.limits = Some(limits);
        m
    }

    pub fn kind(&self) -> CacheKind {
        self.kind
    }

    /// Nilai `key` bila masih sah untuk epoch sekarang (dan belum kedaluwarsa untuk peta berbatas).
    pub fn get(&self, epochs: &CacheEpochs, key: &str) -> Option<V> {
        self.get_at(epochs, key, Instant::now())
    }

    /// [`EpochMap::get`] pada waktu `now` (uji).
    pub fn get_at(&self, epochs: &CacheEpochs, key: &str, now: Instant) -> Option<V> {
        let inner = match self.inner.read() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if inner.stamp != Some(epochs.stamp(self.kind)) {
            return None;
        }
        match inner.map.get(key)? {
            (Some(deadline), _) if now >= *deadline => None,
            (_, v) => Some(v.clone()),
        }
    }

    /// Simpan nilai yang dimuat setelah `stamp` diambil. Bila epoch sudah naik sejak itu, nilai mungkin basi dan
    /// tidak disimpan (false). Isi lama dari epoch sebelumnya dibuang.
    pub fn insert(&self, epochs: &CacheEpochs, stamp: EpochStamp, key: String, value: V) -> bool {
        self.insert_at(epochs, stamp, key, value, Instant::now())
    }

    /// [`EpochMap::insert`] pada waktu `now` (uji). Peta berbatas: kunci baru yang membuat jumlah melewati batas
    /// mengusir kunci tertua (FIFO); entri kedaluwarsa `now + ttl`.
    pub fn insert_at(
        &self,
        epochs: &CacheEpochs,
        stamp: EpochStamp,
        key: String,
        value: V,
        now: Instant,
    ) -> bool {
        let mut inner = match self.inner.write() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if !epochs.is_current(self.kind, stamp) {
            return false;
        }
        if inner.stamp != Some(stamp) {
            inner.map.clear();
            inner.order.clear();
            inner.stamp = Some(stamp);
        }
        let deadline = self.limits.map(|l| now + l.ttl);
        if let Some(limits) = self.limits {
            if !inner.map.contains_key(&key) {
                while inner.map.len() >= limits.max_keys.max(1) {
                    let Some(old) = inner.order.pop_front() else {
                        break;
                    };
                    inner.map.remove(&old);
                }
            }
            inner.order.retain(|k| k != &key);
            inner.order.push_back(key.clone());
        }
        inner.map.insert(key, (deadline, value));
        true
    }

    /// Jumlah entri yang sah untuk epoch sekarang (uji dan diagnosis memori; review G3 D-1).
    pub fn len(&self, epochs: &CacheEpochs) -> usize {
        let inner = match self.inner.read() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if inner.stamp != Some(epochs.stamp(self.kind)) {
            return 0;
        }
        inner.map.len()
    }

    pub fn remove(&self, key: &str) {
        let mut inner = match self.inner.write() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        inner.map.remove(key);
        inner.order.retain(|k| k != key);
    }

    pub fn clear(&self) {
        let mut inner = match self.inner.write() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        inner.map.clear();
        inner.order.clear();
    }
}

// --- Backend memori ----------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Entry {
    Str {
        value: Vec<u8>,
        expires: Option<Instant>,
    },
    Hash(HashEntries),
    List(Vec<Vec<u8>>),
}

const WRONGTYPE: &str = "WRONGTYPE Operation against a key holding the wrong kind of value";

/// Backend memori dengan semantik perintah Redis yang dipakai [`SiteCache`] (uji tanpa Redis). `set_unreachable`
/// mensimulasikan Redis mati (semua perintah gagal [`CacheError::Connection`]).
#[derive(Debug, Default)]
pub struct MemoryBackend {
    data: Mutex<HashMap<String, Entry>>,
    published: Mutex<Vec<(String, String)>>,
    unreachable: AtomicBool,
}

impl MemoryBackend {
    pub fn set_unreachable(&self, down: bool) {
        self.unreachable.store(down, Ordering::SeqCst);
    }

    /// Pesan yang di-`PUBLISH` (kanal, isi), berurutan.
    pub fn published(&self) -> Vec<(String, String)> {
        match self.published.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    /// Semua kunci yang ada (terurut), untuk uji.
    pub fn all_keys(&self) -> Vec<String> {
        let Ok(mut data) = self.with_data() else {
            return Vec::new();
        };
        purge_expired(&mut data);
        let mut keys: Vec<String> = data.keys().cloned().collect();
        keys.sort();
        keys
    }

    fn with_data(&self) -> CacheResult<std::sync::MutexGuard<'_, HashMap<String, Entry>>> {
        if self.unreachable.load(Ordering::SeqCst) {
            return Err(CacheError::Connection(
                "Error 111 connecting to memory. Connection refused.".to_owned(),
            ));
        }
        Ok(match self.data.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        })
    }

    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut HashMap<String, Entry>) -> CacheResult<T>,
    ) -> BoxFuture<'_, CacheResult<T>> {
        let res = self.with_data().and_then(|mut data| {
            purge_expired(&mut data);
            f(&mut data)
        });
        Box::pin(std::future::ready(res))
    }
}

fn purge_expired(data: &mut HashMap<String, Entry>) {
    let now = Instant::now();
    data.retain(|_, e| !matches!(e, Entry::Str { expires: Some(t), .. } if *t <= now));
}

fn hash_mut<'m>(
    data: &'m mut HashMap<String, Entry>,
    key: &str,
) -> CacheResult<Option<&'m mut HashEntries>> {
    match data.get_mut(key) {
        None => Ok(None),
        Some(Entry::Hash(h)) => Ok(Some(h)),
        Some(_) => Err(CacheError::Protocol(WRONGTYPE.to_owned())),
    }
}

fn list_ref<'m>(data: &'m HashMap<String, Entry>, key: &str) -> CacheResult<&'m [Vec<u8>]> {
    match data.get(key) {
        None => Ok(&[]),
        Some(Entry::List(l)) => Ok(l),
        Some(_) => Err(CacheError::Protocol(WRONGTYPE.to_owned())),
    }
}

impl CacheBackend for MemoryBackend {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>> {
        let key = key.to_owned();
        self.run(move |data| match data.get(&key) {
            None => Ok(None),
            Some(Entry::Str { value, .. }) => Ok(Some(value.clone())),
            Some(_) => Err(CacheError::Protocol(WRONGTYPE.to_owned())),
        })
    }

    fn set<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        ttl: Option<Duration>,
    ) -> BoxFuture<'a, CacheResult<()>> {
        let key = key.to_owned();
        self.run(move |data| {
            let expires = ttl.map(|t| Instant::now() + t);
            data.insert(key, Entry::Str { value, expires });
            Ok(())
        })
    }

    fn delete<'a>(&'a self, keys: &'a [String]) -> BoxFuture<'a, CacheResult<u64>> {
        let keys = keys.to_vec();
        self.run(move |data| {
            Ok(keys
                .iter()
                .filter(|k| data.remove(k.as_str()).is_some())
                .count() as u64)
        })
    }

    fn keys<'a>(&'a self, pattern: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>> {
        let pattern = pattern.to_owned();
        self.run(move |data| {
            let mut keys: Vec<String> = data
                .keys()
                .filter(|k| glob_match(pattern.as_bytes(), k.as_bytes()))
                .cloned()
                .collect();
            keys.sort();
            Ok(keys)
        })
    }

    fn exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<bool>> {
        let key = key.to_owned();
        self.run(move |data| Ok(data.contains_key(&key)))
    }

    fn hget<'a>(
        &'a self,
        key: &'a str,
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>> {
        let (key, field) = (key.to_owned(), field.to_owned());
        self.run(move |data| {
            Ok(hash_mut(data, &key)?
                .and_then(|h| h.iter().find(|(f, _)| *f == field).map(|(_, v)| v.clone())))
        })
    }

    fn hset<'a>(
        &'a self,
        key: &'a str,
        field: &'a str,
        value: Vec<u8>,
    ) -> BoxFuture<'a, CacheResult<()>> {
        let (key, field) = (key.to_owned(), field.to_owned());
        self.run(move |data| {
            if hash_mut(data, &key)?.is_none() {
                data.insert(key.clone(), Entry::Hash(Vec::new()));
            }
            if let Some(h) = hash_mut(data, &key)? {
                match h.iter_mut().find(|(f, _)| *f == field) {
                    Some((_, v)) => *v = value,
                    None => h.push((field, value)),
                }
            }
            Ok(())
        })
    }

    fn hdel<'a>(&'a self, key: &'a str, fields: &'a [String]) -> BoxFuture<'a, CacheResult<u64>> {
        let key = key.to_owned();
        let fields = fields.to_vec();
        self.run(move |data| {
            let Some(h) = hash_mut(data, &key)? else {
                return Ok(0);
            };
            let before = h.len();
            h.retain(|(f, _)| !fields.contains(f));
            let removed = (before - h.len()) as u64;
            if h.is_empty() {
                data.remove(&key);
            }
            Ok(removed)
        })
    }

    fn hdel_names<'a>(
        &'a self,
        keys: &'a [String],
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<()>> {
        let keys = keys.to_vec();
        let field = field.to_owned();
        self.run(move |data| {
            // MULTI/EXEC: semua atau tidak sama sekali; tipe salah di satu kunci tidak membatalkan yang lain di
            // Redis (error per perintah), jadi lewati kunci yang bukan hash.
            for key in keys {
                if let Ok(Some(h)) = hash_mut(data, &key) {
                    h.retain(|(f, _)| *f != field);
                    if h.is_empty() {
                        data.remove(&key);
                    }
                }
            }
            Ok(())
        })
    }

    fn hgetall<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<HashEntries>> {
        let key = key.to_owned();
        self.run(move |data| Ok(hash_mut(data, &key)?.map(|h| h.clone()).unwrap_or_default()))
    }

    fn hkeys<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>> {
        let key = key.to_owned();
        self.run(move |data| {
            Ok(hash_mut(data, &key)?
                .map(|h| h.iter().map(|(f, _)| f.clone()).collect())
                .unwrap_or_default())
        })
    }

    fn rpush<'a>(&'a self, key: &'a str, values: &'a [Vec<u8>]) -> BoxFuture<'a, CacheResult<u64>> {
        let key = key.to_owned();
        let values = values.to_vec();
        self.run(move |data| {
            let entry = data.entry(key).or_insert_with(|| Entry::List(Vec::new()));
            match entry {
                Entry::List(l) => {
                    l.extend(values);
                    Ok(l.len() as u64)
                }
                _ => Err(CacheError::Protocol(WRONGTYPE.to_owned())),
            }
        })
    }

    fn lrange<'a>(
        &'a self,
        key: &'a str,
        start: i64,
        stop: i64,
    ) -> BoxFuture<'a, CacheResult<Vec<Vec<u8>>>> {
        let key = key.to_owned();
        self.run(move |data| {
            let list = list_ref(data, &key)?;
            let len = i64::try_from(list.len()).unwrap_or(i64::MAX);
            let norm = |i: i64| if i < 0 { (len + i).max(0) } else { i };
            let (start, stop) = (norm(start), norm(stop).min(len - 1));
            if start > stop || start >= len {
                return Ok(Vec::new());
            }
            let (start, stop) = (
                usize::try_from(start).unwrap_or(0),
                usize::try_from(stop).unwrap_or(0),
            );
            Ok(list[start..=stop].to_vec())
        })
    }

    fn llen<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<u64>> {
        let key = key.to_owned();
        self.run(move |data| Ok(list_ref(data, &key)?.len() as u64))
    }

    fn lpush<'a>(&'a self, key: &'a str, value: Vec<u8>) -> BoxFuture<'a, CacheResult<u64>> {
        let key = key.to_owned();
        self.run(move |data| {
            let entry = data.entry(key).or_insert_with(|| Entry::List(Vec::new()));
            match entry {
                Entry::List(l) => {
                    l.insert(0, value);
                    Ok(l.len() as u64)
                }
                _ => Err(CacheError::Protocol(WRONGTYPE.to_owned())),
            }
        })
    }

    fn rpop<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>> {
        let key = key.to_owned();
        self.run(move |data| {
            let (popped, empty) = match data.get_mut(&key) {
                None => return Ok(None),
                Some(Entry::List(l)) => (l.pop(), l.is_empty()),
                Some(_) => return Err(CacheError::Protocol(WRONGTYPE.to_owned())),
            };
            if empty {
                data.remove(&key);
            }
            Ok(popped)
        })
    }

    fn ping(&self) -> BoxFuture<'_, CacheResult<()>> {
        self.run(|_| Ok(()))
    }

    fn publish<'a>(
        &'a self,
        channel: &'a str,
        payload: &'a str,
    ) -> BoxFuture<'a, CacheResult<u64>> {
        let (channel, payload) = (channel.to_owned(), payload.to_owned());
        let res = self.with_data().map(|_| {
            match self.published.lock() {
                Ok(mut g) => g.push((channel, payload)),
                Err(p) => p.into_inner().push((channel, payload)),
            }
            0
        });
        Box::pin(std::future::ready(res))
    }

    fn set_nx_ex<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        secs: u64,
    ) -> BoxFuture<'a, CacheResult<bool>> {
        let key = key.to_owned();
        self.run(move |data| {
            if secs == 0 {
                return Err(CacheError::Protocol(
                    "ERR invalid expire time in 'set' command".to_owned(),
                ));
            }
            if data.contains_key(&key) {
                return Ok(false);
            }
            let expires = Some(Instant::now() + Duration::from_secs(secs));
            data.insert(key, Entry::Str { value, expires });
            Ok(true)
        })
    }

    fn incrby<'a>(&'a self, key: &'a str, by: i64) -> BoxFuture<'a, CacheResult<i64>> {
        let key = key.to_owned();
        self.run(move |data| {
            let not_int =
                || CacheError::Protocol("ERR value is not an integer or out of range".into());
            let (current, expires) = match data.get(&key) {
                None => (0, None),
                Some(Entry::Str { value, expires }) => (
                    std::str::from_utf8(value)
                        .ok()
                        .and_then(|s| s.parse::<i64>().ok())
                        .ok_or_else(not_int)?,
                    *expires,
                ),
                Some(_) => return Err(CacheError::Protocol(WRONGTYPE.to_owned())),
            };
            let next = current.checked_add(by).ok_or_else(|| {
                CacheError::Protocol("ERR increment or decrement would overflow".into())
            })?;
            data.insert(
                key,
                Entry::Str {
                    value: next.to_string().into_bytes(),
                    expires,
                },
            );
            Ok(next)
        })
    }

    fn ttl<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<i64>> {
        let key = key.to_owned();
        self.run(move |data| {
            Ok(match data.get(&key) {
                None => -2,
                Some(Entry::Str {
                    expires: Some(t), ..
                }) => {
                    // Redis `ttlGenericCommand`: `(ttl_ms + 500) / 1000`.
                    let ms = t.saturating_duration_since(Instant::now()).as_millis();
                    i64::try_from((ms + 500) / 1000).unwrap_or(i64::MAX)
                }
                Some(_) => -1,
            })
        })
    }

    fn expire<'a>(&'a self, key: &'a str, secs: u64) -> BoxFuture<'a, CacheResult<bool>> {
        let key = key.to_owned();
        self.run(move |data| match data.get_mut(&key) {
            None => Ok(false),
            Some(Entry::Str { expires, .. }) => {
                *expires = Some(Instant::now() + Duration::from_secs(secs));
                Ok(true)
            }
            // Backend uji: expiry hanya untuk string (pemakai M5 hanya counter rate limit).
            Some(_) => Err(CacheError::Protocol(
                "MemoryBackend: EXPIRE hanya untuk kunci string".to_owned(),
            )),
        })
    }
}

/// Pencocokan glob Redis (`util.c:stringmatchlen`): `*`, `?`, `[abc]`, `[^a]`, `[a-z]`, dan `\` untuk escape.
pub fn glob_match(pattern: &[u8], s: &[u8]) -> bool {
    let (mut p, mut i) = (0usize, 0usize);
    // Posisi untuk backtrack setelah `*` terakhir.
    let mut star: Option<(usize, usize)> = None;
    while i < s.len() {
        if p < pattern.len() {
            match pattern[p] {
                b'*' => {
                    while p < pattern.len() && pattern[p] == b'*' {
                        p += 1;
                    }
                    if p == pattern.len() {
                        return true;
                    }
                    star = Some((p, i));
                    continue;
                }
                b'?' => {
                    p += 1;
                    i += 1;
                    continue;
                }
                b'[' => {
                    let (matched, next) = match_class(pattern, p, s[i]);
                    if matched {
                        p = next;
                        i += 1;
                        continue;
                    }
                }
                b'\\' if p + 1 < pattern.len() => {
                    if pattern[p + 1] == s[i] {
                        p += 2;
                        i += 1;
                        continue;
                    }
                }
                c => {
                    if c == s[i] {
                        p += 1;
                        i += 1;
                        continue;
                    }
                }
            }
        }
        match star {
            Some((sp, si)) => {
                p = sp;
                i = si + 1;
                star = Some((sp, si + 1));
            }
            None => return false,
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

/// Kelas karakter `[...]` mulai `pattern[start] == b'['`: (cocok, indeks sesudah `]`). Kelas yang tidak ditutup
/// berakhir di ujung pola, seperti Redis.
fn match_class(pattern: &[u8], start: usize, c: u8) -> (bool, usize) {
    let mut p = start + 1;
    let negate = p < pattern.len() && pattern[p] == b'^';
    if negate {
        p += 1;
    }
    let mut matched = false;
    loop {
        if p >= pattern.len() {
            return (matched != negate, p);
        }
        match pattern[p] {
            b']' => return (matched != negate, p + 1),
            b'\\' if p + 1 < pattern.len() => {
                if pattern[p + 1] == c {
                    matched = true;
                }
                p += 2;
            }
            lo if p + 2 < pattern.len() && pattern[p + 1] == b'-' && pattern[p + 2] != b']' => {
                let hi = pattern[p + 2];
                let (lo, hi) = if lo > hi { (hi, lo) } else { (lo, hi) };
                if (lo..=hi).contains(&c) {
                    matched = true;
                }
                p += 3;
            }
            x => {
                if x == c {
                    matched = true;
                }
                p += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::{Value as Json, json};

    fn block<T>(f: BoxFuture<'_, T>) -> T {
        // Backend memori selesai seketika (`std::future::ready`); cukup satu poll.
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let mut f = f;
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("future memori tidak siap"),
        }
    }

    fn cache() -> (SiteCache, Arc<MemoryBackend>) {
        let backend = Arc::new(MemoryBackend::default());
        (SiteCache::new(backend.clone(), "_abc"), backend)
    }

    #[test]
    fn make_key_seperti_redis_wrapper() {
        let (c, _) = cache();
        assert_eq!(c.make_key("session"), "_abc|session");
        assert_eq!(
            c.make_key(&SiteCache::user_key("a@b.c", "has_role:Page")),
            "_abc|user:a@b.c:has_role:Page"
        );
        assert_eq!(c.invalidate_channel(), "_abc|karat:invalidate");
        assert!(glob_match(
            INVALIDATE_PATTERN.as_bytes(),
            c.invalidate_channel().as_bytes()
        ));
    }

    /// Nilai JSON kompak: int dan float tetap berbeda, urutan key objek dipertahankan (D-11).
    #[test]
    fn json_bolak_balik() {
        let (c, b) = cache();
        let v = json!({"z": 1, "a": 1.0, "s": "x", "n": null, "l": [1, 2.5]});
        block(Box::pin(c.set("k", &v, None))).unwrap();
        let back: Json = block(Box::pin(c.get("k"))).unwrap().unwrap();
        assert_eq!(
            serde_json::to_string(&back).unwrap(),
            serde_json::to_string(&v).unwrap()
        );
        assert_eq!(
            block(b.get("_abc|k")).unwrap().unwrap(),
            br#"{"z":1,"a":1.0,"s":"x","n":null,"l":[1,2.5]}"#
        );
        block(Box::pin(c.hset("bootinfo", "u@x", &json!({"a": 1})))).unwrap();
        let h: Option<Json> = block(Box::pin(c.hget("bootinfo", "u@x"))).unwrap();
        assert_eq!(h, Some(json!({"a": 1})));
        let none: Option<Json> = block(Box::pin(c.hget("bootinfo", "lain"))).unwrap();
        assert_eq!(none, None);
    }

    /// Fail-open `suppress(ConnectionError)` hanya pada perintah yang upstream bungkus; `rpush`/`llen`/`hgetall`
    /// meneruskan error koneksi.
    #[test]
    fn fail_open_hanya_koneksi() {
        let (c, b) = cache();
        b.set_unreachable(true);
        assert_eq!(block(Box::pin(c.get::<Json>("k"))).unwrap(), None);
        block(Box::pin(c.set("k", &1, None))).unwrap();
        assert_eq!(block(Box::pin(c.hget::<Json>("h", "f"))).unwrap(), None);
        block(Box::pin(c.hset("h", "f", &1))).unwrap();
        block(Box::pin(c.hdel("h", &["f"]))).unwrap();
        block(Box::pin(c.hdel_names(&["h", "g"], "f"))).unwrap();
        block(Box::pin(c.delete(&["k"]))).unwrap();
        assert_eq!(block(Box::pin(c.delete_keys("k"))).unwrap(), 0);
        assert!(!block(Box::pin(c.exists("k"))).unwrap());
        assert!(block(Box::pin(c.hkeys("h"))).unwrap().is_empty());
        assert!(block(Box::pin(c.get_keys("k"))).unwrap().is_empty());
        block(Box::pin(
            c.publish_invalidate(&Invalidation::new(CacheKind::All)),
        ))
        .unwrap();
        assert!(!block(Box::pin(c.ping())));
        assert!(
            block(Box::pin(c.rpush_raw("q", "x")))
                .unwrap_err()
                .is_connection()
        );
        assert!(block(Box::pin(c.llen("q"))).unwrap_err().is_connection());
        assert!(
            block(Box::pin(c.hgetall::<Json>("h")))
                .unwrap_err()
                .is_connection()
        );
        b.set_unreachable(false);
        assert!(block(Box::pin(c.ping())));
    }

    /// Error protokol dan serialisasi tidak ditelan.
    #[test]
    fn protokol_dan_serde_diteruskan() {
        let (c, b) = cache();
        block(Box::pin(c.rpush_raw("q", "x"))).unwrap();
        let err = block(Box::pin(c.get::<Json>("q"))).unwrap_err();
        assert!(matches!(err, CacheError::Protocol(ref m) if m.starts_with("WRONGTYPE")));
        block(b.set("_abc|bukan-json", b"\x80\x05]".to_vec(), None)).unwrap();
        let err = block(Box::pin(c.get::<Json>("bukan-json"))).unwrap_err();
        assert!(matches!(err, CacheError::Serde { ref key, .. } if key == "_abc|bukan-json"));
        let err = block(Box::pin(c.get::<i64>("k-tidak-ada"))).unwrap();
        assert_eq!(err, None);
        block(Box::pin(c.set("teks", "x", None))).unwrap();
        assert!(matches!(
            block(Box::pin(c.get::<i64>("teks"))).unwrap_err(),
            CacheError::Serde { .. }
        ));
    }

    /// `delete_keys`/`delete_pattern` hanya menyentuh prefix DB sendiri (M2-D2).
    #[test]
    fn hapus_pola_per_prefix() {
        let backend = Arc::new(MemoryBackend::default());
        let a = SiteCache::new(backend.clone(), "karat_a");
        let a2 = SiteCache::new(backend.clone(), "karat_ab");
        for c in [&a, &a2] {
            block(Box::pin(c.set("doctype_meta::KT Simple", &1, None))).unwrap();
            block(Box::pin(c.set("doctype_form_meta::KT Simple", &1, None))).unwrap();
            block(Box::pin(c.set("doctype_meta::User", &1, None))).unwrap();
            block(Box::pin(c.hset("session", "x", &1))).unwrap();
        }
        assert_eq!(
            block(Box::pin(a.get_keys("doctype_meta::"))).unwrap(),
            [
                "karat_a|doctype_meta::KT Simple",
                "karat_a|doctype_meta::User"
            ]
        );
        assert_eq!(block(Box::pin(a.delete_pattern("*KT Simple*"))).unwrap(), 2);
        assert_eq!(block(Box::pin(a.delete_keys(""))).unwrap(), 2);
        assert_eq!(
            backend.all_keys(),
            [
                "karat_ab|doctype_form_meta::KT Simple",
                "karat_ab|doctype_meta::KT Simple",
                "karat_ab|doctype_meta::User",
                "karat_ab|session"
            ]
        );
    }

    #[test]
    fn hash_dan_list() {
        let (c, _) = cache();
        for (f, v) in [("a", 1), ("b", 2), ("c", 3)] {
            block(Box::pin(c.hset("roles", f, &v))).unwrap();
        }
        block(Box::pin(c.hset("roles", "b", &20))).unwrap();
        let all: Vec<(String, i64)> = block(Box::pin(c.hgetall("roles"))).unwrap();
        assert_eq!(all, [("a".into(), 1), ("b".into(), 20), ("c".into(), 3)]);
        block(Box::pin(c.hdel("roles", &["a", "z"]))).unwrap();
        assert_eq!(block(Box::pin(c.hkeys("roles"))).unwrap(), ["b", "c"]);
        block(Box::pin(c.hset("user_doc", "b", &1))).unwrap();
        block(Box::pin(
            c.hdel_names(&["roles", "user_doc", "tidak_ada"], "b"),
        ))
        .unwrap();
        assert_eq!(block(Box::pin(c.hkeys("roles"))).unwrap(), ["c"]);
        assert!(!block(Box::pin(c.exists("user_doc"))).unwrap());

        let q = "insert_queue_for_Route History";
        assert_eq!(block(Box::pin(c.rpush_raw(q, r#"{"a": 1}"#))).unwrap(), 1);
        assert_eq!(block(Box::pin(c.rpush_raw(q, "[2]"))).unwrap(), 2);
        assert_eq!(block(Box::pin(c.llen(q))).unwrap(), 2);
        assert_eq!(
            block(Box::pin(c.lrange_raw(q, 0, -1))).unwrap(),
            [r#"{"a": 1}"#, "[2]"]
        );
        assert_eq!(block(Box::pin(c.lrange_raw(q, -1, -1))).unwrap(), ["[2]"]);
        assert!(block(Box::pin(c.lrange_raw(q, 5, 9))).unwrap().is_empty());

        // `global_search_queue` (M5 S9): LPUSH di kepala, RPOP dari ekor (FIFO), list kosong hilang.
        let g = "global_search_queue";
        assert_eq!(block(Box::pin(c.lpush_raw(g, "a"))).unwrap(), 1);
        assert_eq!(block(Box::pin(c.lpush_raw(g, "b"))).unwrap(), 2);
        assert_eq!(block(Box::pin(c.lrange_raw(g, 0, -1))).unwrap(), ["b", "a"]);
        assert_eq!(
            block(Box::pin(c.rpop_raw(g))).unwrap().as_deref(),
            Some("a")
        );
        assert_eq!(
            block(Box::pin(c.rpop_raw(g))).unwrap().as_deref(),
            Some("b")
        );
        assert_eq!(block(Box::pin(c.rpop_raw(g))).unwrap(), None);
        assert!(!block(Box::pin(c.exists(g))).unwrap());
        assert!(block(Box::pin(c.lpush_raw("roles", "x"))).is_err());
    }

    #[test]
    fn ttl_kedaluwarsa() {
        let (c, _) = cache();
        block(Box::pin(c.set("k", &1, Some(Duration::from_millis(1))))).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(block(Box::pin(c.get::<i64>("k"))).unwrap(), None);
        block(Box::pin(c.set("k", &1, Some(Duration::from_secs(60))))).unwrap();
        assert_eq!(block(Box::pin(c.get::<i64>("k"))).unwrap(), Some(1));
    }

    #[test]
    fn publish_invalidate_ke_kanal_db() {
        let (c, b) = cache();
        block(Box::pin(c.publish_invalidate(&Invalidation::doctype(
            CacheKind::Meta,
            "KT Simple",
        ))))
        .unwrap();
        block(Box::pin(
            c.publish_invalidate(&Invalidation::new(CacheKind::All)),
        ))
        .unwrap();
        assert_eq!(
            b.published(),
            [
                (
                    "_abc|karat:invalidate".to_owned(),
                    r#"{"kind":"meta","doctype":"KT Simple"}"#.to_owned()
                ),
                (
                    "_abc|karat:invalidate".to_owned(),
                    r#"{"kind":"all"}"#.to_owned()
                )
            ]
        );
        let m: Invalidation = serde_json::from_str(r#"{"kind":"installed_apps"}"#).unwrap();
        assert_eq!(m, Invalidation::new(CacheKind::InstalledApps));
    }

    #[test]
    fn epoch_per_jenis_dan_all() {
        let e = CacheEpochs::default();
        let meta = e.stamp(CacheKind::Meta);
        let singles = e.stamp(CacheKind::Singles);
        e.bump(CacheKind::Meta);
        assert!(!e.is_current(CacheKind::Meta, meta));
        assert!(e.is_current(CacheKind::Singles, singles));
        e.bump(CacheKind::All);
        assert!(!e.is_current(CacheKind::Singles, singles));
        assert_eq!(e.current(CacheKind::All), 1);
    }

    /// M5-D11 c: L1 berbatas seperti `ClientCache` (TTL lokal, jumlah kunci maksimum, pengusiran FIFO).
    #[test]
    fn epoch_map_berbatas_ttl_dan_fifo() {
        let e = CacheEpochs::default();
        let limits = L1Limits {
            ttl: Duration::from_secs(600),
            max_keys: 3,
        };
        let m: EpochMap<i64> = EpochMap::bounded(CacheKind::Meta, limits);
        let t0 = Instant::now();
        let s = e.stamp(CacheKind::Meta);
        for (i, k) in ["a", "b", "c"].into_iter().enumerate() {
            assert!(m.insert_at(&e, s, k.into(), i as i64, t0));
        }
        // Menimpa kunci yang ada tidak mengusir; kunci keempat mengusir yang tertua (FIFO, bukan LRU).
        assert!(m.insert_at(&e, s, "a".into(), 10, t0));
        assert_eq!(m.get_at(&e, "a", t0), Some(10));
        assert!(m.insert_at(&e, s, "d".into(), 3, t0));
        assert_eq!(m.len(&e), 3);
        assert_eq!(m.get_at(&e, "b", t0), None, "b tertua sesudah a ditimpa");
        assert_eq!(m.get_at(&e, "c", t0), Some(2));
        // TTL: kedaluwarsa tepat `ttl` sesudah disisipkan.
        assert_eq!(m.get_at(&e, "c", t0 + Duration::from_secs(599)), Some(2));
        assert_eq!(m.get_at(&e, "c", t0 + Duration::from_secs(600)), None);
        // Tanpa batas (`new`): tanpa TTL dan tanpa pengusiran.
        let u: EpochMap<i64> = EpochMap::new(CacheKind::Meta);
        for i in 0..2000 {
            assert!(u.insert_at(&e, s, format!("k{i}"), i, t0));
        }
        assert_eq!(u.len(&e), 2000);
        assert_eq!(
            u.get_at(&e, "k0", t0 + Duration::from_secs(86_400)),
            Some(0)
        );
        assert_eq!(CLIENT_CACHE_LIMITS.max_keys, 1024);
        assert_eq!(CLIENT_CACHE_LIMITS.ttl, Duration::from_secs(600));
    }

    /// M5-D11 b: `frappe.clear_cache()` penuh menghapus keyspace DB ini kecuali pola persisten (termasuk antrean job
    /// dan lease scheduler Karat), tidak menyentuh DB lain; `delete_pattern_keep` melewati kunci cadangan Karat.
    #[test]
    fn clear_site_tidak_menghapus_antrean() {
        block(Box::pin(async {
            let (c, backend) = cache();
            let other = SiteCache::new(backend.clone(), "_lain");
            for k in [
                "bootinfo",
                "doctype_meta::KT Simple",
                "insert_queue_for_Route History",
                "global_search_queue",
                "rl:abc",
                "karat:jobs:queue:default",
                "karat:jobs:job:s||KT Simple-1",
                "karat:sched:leader",
            ] {
                c.set(k, &1, None).await.unwrap();
            }
            other.set("bootinfo", &1, None).await.unwrap();
            // `*KT Simple*` tanpa menyentuh antrean Karat.
            let n = c
                .delete_pattern_keep("*KT Simple*", KARAT_RESERVED_KEYS)
                .await
                .unwrap();
            assert_eq!(n, 1);
            assert!(c.exists("karat:jobs:job:s||KT Simple-1").await.unwrap());
            let n = c.clear_site(PERSISTENT_CACHE_KEYS).await.unwrap();
            assert_eq!(n, 1, "hanya bootinfo");
            assert!(!c.exists("bootinfo").await.unwrap());
            for k in [
                "insert_queue_for_Route History",
                "global_search_queue",
                "rl:abc",
                "karat:jobs:queue:default",
                "karat:sched:leader",
            ] {
                assert!(c.exists(k).await.unwrap(), "{k}");
            }
            assert!(
                other.exists("bootinfo").await.unwrap(),
                "DB lain tidak tersentuh"
            );
        }));
    }

    #[test]
    fn epoch_map_kosong_saat_epoch_naik() {
        let e = CacheEpochs::default();
        let m: EpochMap<i64> = EpochMap::new(CacheKind::Meta);
        let s = e.stamp(CacheKind::Meta);
        assert!(m.insert(&e, s, "KT Simple".into(), 1));
        assert_eq!(m.get(&e, "KT Simple"), Some(1));
        e.bump(CacheKind::Singles);
        assert_eq!(
            m.get(&e, "KT Simple"),
            Some(1),
            "jenis lain tidak berpengaruh"
        );
        e.bump(CacheKind::Meta);
        assert_eq!(m.get(&e, "KT Simple"), None);
        // Nilai yang dimuat sebelum invalidasi tidak disimpan.
        let basi = s;
        assert!(!m.insert(&e, basi, "KT Simple".into(), 2));
        let s2 = e.stamp(CacheKind::Meta);
        assert!(m.insert(&e, s2, "User".into(), 3));
        assert_eq!(m.get(&e, "KT Simple"), None, "isi epoch lama dibuang");
        assert_eq!(m.get(&e, "User"), Some(3));
        e.bump(CacheKind::All);
        assert_eq!(m.get(&e, "User"), None);
        m.clear();
        let s3 = e.stamp(CacheKind::Meta);
        assert!(m.insert(&e, s3, "X".into(), 4));
        m.remove("X");
        assert_eq!(m.get(&e, "X"), None);
    }

    /// Pola glob Redis (`stringmatchlen`).
    #[test]
    fn glob_seperti_redis() {
        let cases: &[(&str, &str, bool)] = &[
            ("*", "", true),
            ("*", "abc", true),
            ("a*", "abc", true),
            ("a*", "bac", false),
            ("*c", "abc", true),
            ("a*c", "abbbc", true),
            ("a*c", "abcd", false),
            ("a?c", "abc", true),
            ("a?c", "ac", false),
            ("[ab]x", "bx", true),
            ("[ab]x", "cx", false),
            ("[^ab]x", "cx", true),
            ("[^ab]x", "ax", false),
            ("[a-c]", "b", true),
            ("[a-c]", "d", false),
            ("a\\*", "a*", true),
            ("a\\*", "ab", false),
            ("karat_a|*", "karat_a|session", true),
            ("karat_a|*", "karat_ab|session", false),
            ("_x|*KT Simple*", "_x|doctype_meta::KT Simple", true),
            ("*|karat:invalidate", "karat_dev|karat:invalidate", true),
            ("*|karat:invalidate", "karat_dev|karat:invalidatex", false),
            ("**a", "ba", true),
        ];
        for (p, s, want) in cases {
            assert_eq!(glob_match(p.as_bytes(), s.as_bytes()), *want, "{p} ~ {s}");
        }
    }

    /// M5 S8 (`frappe/rate_limiter.py`): `SET NX EX` hanya menulis kunci baru, `INCRBY` mempertahankan expiry dan
    /// menolak nilai bukan bilangan bulat, `TTL` -2/-1/sisa detik, `EXPIRE` hanya kunci yang ada; Redis mati
    /// diteruskan (tidak ditelan) di semua perintah mentah.
    #[test]
    fn perintah_mentah_rate_limit() {
        let (c, b) = cache();
        assert!(block(Box::pin(c.raw_set_nx_ex("rl:a", "0", 60))).unwrap());
        assert!(!block(Box::pin(c.raw_set_nx_ex("rl:a", "0", 60))).unwrap());
        assert_eq!(block(Box::pin(c.raw_incrby("rl:a", 1))).unwrap(), 1);
        assert_eq!(block(Box::pin(c.raw_incrby("rl:a", 1))).unwrap(), 2);
        assert_eq!(block(Box::pin(c.raw_ttl("rl:a"))).unwrap(), 60);
        assert_eq!(
            block(Box::pin(c.raw_get("rl:a"))).unwrap().as_deref(),
            Some("2")
        );
        // Kunci baru dari INCRBY: tanpa expiry; EXPIRE memasangnya.
        assert_eq!(block(Box::pin(c.raw_incrby("rl:b", 0))).unwrap(), 0);
        assert_eq!(block(Box::pin(c.raw_ttl("rl:b"))).unwrap(), -1);
        assert!(block(Box::pin(c.raw_expire("rl:b", 30))).unwrap());
        assert_eq!(block(Box::pin(c.raw_ttl("rl:b"))).unwrap(), 30);
        assert!(!block(Box::pin(c.raw_expire("rl:none", 30))).unwrap());
        assert_eq!(block(Box::pin(c.raw_ttl("rl:none"))).unwrap(), -2);
        assert_eq!(block(Box::pin(c.raw_get("rl:none"))).unwrap(), None);
        assert_eq!(b.all_keys(), vec!["_abc|rl:a", "_abc|rl:b"]);
        // Nilai bukan bilangan bulat dan tipe salah.
        block(Box::pin(c.set("rl:j", &json!("x"), None))).unwrap();
        assert!(matches!(
            block(Box::pin(c.raw_incrby("rl:j", 1))),
            Err(CacheError::Protocol(_))
        ));
        block(Box::pin(c.hset("rl:h", "f", &json!(1)))).unwrap();
        assert!(matches!(
            block(Box::pin(c.raw_incrby("rl:h", 1))),
            Err(CacheError::Protocol(_))
        ));
        assert!(matches!(
            block(Box::pin(c.raw_set_nx_ex("rl:z", "0", 0))),
            Err(CacheError::Protocol(_))
        ));
        b.set_unreachable(true);
        assert!(block(Box::pin(c.raw_incrby("rl:a", 1))).is_err_and(|e| e.is_connection()));
        assert!(block(Box::pin(c.raw_set_nx_ex("rl:c", "0", 5))).is_err_and(|e| e.is_connection()));
        assert!(block(Box::pin(c.raw_ttl("rl:a"))).is_err_and(|e| e.is_connection()));
        assert!(block(Box::pin(c.raw_expire("rl:a", 5))).is_err_and(|e| e.is_connection()));
        assert!(block(Box::pin(c.raw_get("rl:a"))).is_err_and(|e| e.is_connection()));
    }
}
