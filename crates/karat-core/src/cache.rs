//! Redis cache per site (M2-D3), the equivalent of `frappe.cache` (`utils/redis_wrapper.py:RedisWrapper`).
//!
//! - [`CacheBackend`]: raw Redis commands (bytes) as a trait object, so that karat-core does not depend on the
//!   `redis` crate. The real Redis backend (`ConnectionManager`, fail-open, pub/sub bus) is in `karat_db::cache`;
//!   [`MemoryBackend`] is for tests without Redis.
//! - [`SiteCache`]: facade per site. Keys get the prefix `<db_name>|` as in `RedisWrapper.make_key` (all Karat
//!   instances on this server share one Redis server, M2-D1); `user:<user>:<key>` through [`SiteCache::user_key`].
//!   Values are stored as compact JSON, not pickle: Karat does not share Redis with Frappe (SPEC "Larangan berbagi
//!   state", the ban on sharing state), so the internal format is free. Lists (`rpush`) store the text as is, like
//!   upstream.
//! - Fail-open like `RedisWrapper`: [`CacheError::Connection`] is swallowed (miss/no-op) **only** for the commands that
//!   upstream wraps in `suppress(redis.exceptions.ConnectionError)` (`get_value`, `set_value`, `hget`, `hset`,
//!   `hdel`, `hdel_names`, `delete_value`, `get_keys`, `delete_keys`, `exists`, `hkeys`). `hgetall`, `rpush`,
//!   `lrange`, `llen` pass it on, like upstream. Protocol and serialisation errors are never swallowed (gaps C2).
//!   The backend logs the warning about an unreachable Redis (once per disconnect).
//! - [`CacheEpochs`], [`EpochMap`]: L1 cache per process that is emptied when a cross-process invalidation message
//!   (channel `<db_name>|karat:invalidate`, [`Invalidation`]) arrives or when the pub/sub bus reconnects (M2-D4,
//!   FR-META-3). It has the effect of upstream's `ClientCache` (`CLIENT TRACKING`) without replicating its mechanism.

use crate::BoxFuture;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Name of the invalidation channel (without prefix). Full channel `<db_name>|karat:invalidate`; the bus subscribes to
/// the pattern [`INVALIDATE_PATTERN`].
pub const INVALIDATE_CHANNEL: &str = "karat:invalidate";
/// `PSUBSCRIBE` pattern of the invalidation bus: all DBs on one Redis server.
pub const INVALIDATE_PATTERN: &str = "*|karat:invalidate";

/// Site key patterns (without the `<db_name>|` prefix) that `frappe.clear_cache()` does not delete (M5-D11 b): the
/// equivalent of frappe's `hooks.py:persistent_cache_keys` (`changelog-*`, `insert_queue_for_*`, `recorder-*`,
/// `global_search_queue`, `monitor-transactions`, `rate-limit-counter-*`, `rl:*`, `concurrency:*`, `pulse-client:*`)
/// plus [`KARAT_RESERVED_KEYS`]. The single source for [`SiteCache::clear_site`].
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

/// Karat's own keys that upstream stores outside the site keyspace (RQ queues `rq:*`, the scheduler's file lock): the
/// job queue (`<db>|karat:jobs:*`, M5-D9) and the scheduler lease (`<db>|karat:sched:*`). Pattern-based cache clearing
/// that never reaches RQ upstream (e.g. `client_cache.delete_keys("*{doctype}*")`) skips these keys.
pub const KARAT_RESERVED_KEYS: &[&str] = &["karat:jobs:*", "karat:sched:*"];

/// `cache_manager.py:user_cache_keys`: hashes whose fields are per user (one source for `karat_auth::session` and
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

/// The hashes `notification_count:<group>` (user field) written by `frappe.desk.notifications.get_notification_info`
/// (M5 S14): group = frappe's `get_notification_config()["for_doctype"]` (`frappe/core/notifications.py` 9-15, without
/// `for_module`). Cleared by `cache_manager.py:clear_user_cache` -> `desk/notifications.py:clear_notifications(user)`
/// (G2). Upstream uses the config of the session user (filtered by `subscribed_documents`), Karat always uses all five
/// groups: only fresher (pattern M5-D11 a), it never keeps a count that upstream drops.
pub const NOTIFICATION_COUNT_GROUPS: [&str; 5] = [
    "Error Log",
    "Communication",
    "ToDo",
    "Event",
    "Workflow Action",
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CacheError {
    /// `redis.exceptions.ConnectionError`: Redis unreachable, connection lost, or timeout.
    #[error("Redis is unreachable: {0}")]
    Connection(String),
    /// Redis answered with an error (`ResponseError`, `WRONGTYPE`, ...) or an unexpected reply.
    #[error("Redis rejected the command: {0}")]
    Protocol(String),
    /// The cached value is not the JSON the caller expects (the equivalent of a failed `pickle.loads`).
    #[error("cannot (de)serialize cache value {key}: {message}")]
    Serde { key: String, message: String },
}

impl CacheError {
    pub fn is_connection(&self) -> bool {
        matches!(self, CacheError::Connection(_))
    }
}

/// A cache error that is not swallowed becomes a 500 exception on the request path (oracle: `redis.exceptions.*` or
/// `pickle.UnpicklingError`).
impl From<CacheError> for crate::FrappeError {
    fn from(err: CacheError) -> Self {
        tracing::error!(error = %err, "error cache Redis");
        crate::FrappeError::internal(err)
    }
}

pub type CacheResult<T> = Result<T, CacheError>;

/// Content of a Redis hash: pairs (field, raw value).
pub type HashEntries = Vec<(String, Vec<u8>)>;

/// Fail-open like `suppress(redis.exceptions.ConnectionError)`: a failed connection becomes `fallback`.
fn swallow<T>(res: CacheResult<T>, fallback: T) -> CacheResult<T> {
    match res {
        Err(CacheError::Connection(_)) => Ok(fallback),
        other => other,
    }
}

/// Raw Redis commands. All keys are already complete (with prefix); values are bytes.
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
    /// `UNLINK key...`; the number of keys deleted.
    fn delete<'a>(&'a self, keys: &'a [String]) -> BoxFuture<'a, CacheResult<u64>>;
    /// Keys that match a Redis glob pattern (`SCAN MATCH`, does not block the server as `KEYS` does).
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
    /// `HDEL key field...`; the number of fields deleted.
    fn hdel<'a>(&'a self, key: &'a str, fields: &'a [String]) -> BoxFuture<'a, CacheResult<u64>>;
    /// `MULTI; HDEL k1 field; HDEL k2 field; ...; EXEC` (`RedisWrapper.hdel_names`).
    fn hdel_names<'a>(
        &'a self,
        keys: &'a [String],
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<()>>;
    /// `HGETALL` as an ordered list of pairs (the order of a Redis hash has no meaning).
    fn hgetall<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<HashEntries>>;
    /// `HKEYS`.
    fn hkeys<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>>;
    /// `RPUSH key value...`; the length of the list afterwards.
    fn rpush<'a>(&'a self, key: &'a str, values: &'a [Vec<u8>]) -> BoxFuture<'a, CacheResult<u64>>;
    /// `LRANGE key start stop` (negative indexes count from the end, as in Redis).
    fn lrange<'a>(
        &'a self,
        key: &'a str,
        start: i64,
        stop: i64,
    ) -> BoxFuture<'a, CacheResult<Vec<Vec<u8>>>>;
    /// `LLEN`.
    fn llen<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<u64>>;
    /// `LPUSH key value`; the length of the list afterwards. M5 S9 (`utils/global_search.py:sync_value_in_queue`).
    fn lpush<'a>(&'a self, key: &'a str, value: Vec<u8>) -> BoxFuture<'a, CacheResult<u64>>;
    /// `RPOP key`: the last element, `None` if the list is empty or missing (an empty list is deleted, as in Redis). M5
    /// S9 (`utils/global_search.py:sync_global_search`).
    fn rpop<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>>;
    /// `PING`.
    fn ping(&self) -> BoxFuture<'_, CacheResult<()>>;
    /// `INFO MEMORY`, field `used_memory_human`; `None` if the backend is not Redis.
    fn memory_used(&self) -> BoxFuture<'_, CacheResult<Option<String>>> {
        Box::pin(async { Ok(None) })
    }
    /// `PUBLISH channel payload`; the number of receivers.
    fn publish<'a>(&'a self, channel: &'a str, payload: &'a str)
    -> BoxFuture<'a, CacheResult<u64>>;
    /// `SET key value EX secs NX` (redis-py `set(name, value, ex=secs, nx=True)`); `true` if written. M5 S8
    /// (`frappe/rate_limiter.py:rate_limit`).
    fn set_nx_ex<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        secs: u64,
    ) -> BoxFuture<'a, CacheResult<bool>>;
    /// `INCRBY key by`; the value afterwards (a new key starts from 0, the expiry of an existing key is kept).
    fn incrby<'a>(&'a self, key: &'a str, by: i64) -> BoxFuture<'a, CacheResult<i64>>;
    /// `TTL key`: seconds left (rounded as Redis does), -1 without expiry, -2 if the key does not exist.
    fn ttl<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<i64>>;
    /// `EXPIRE key secs`; `true` if the key exists.
    fn expire<'a>(&'a self, key: &'a str, secs: u64) -> BoxFuture<'a, CacheResult<bool>>;
}

/// Cache facade of one site (`frappe.cache` with that site's `conf.db_name`). Cheap to clone.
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
    /// Cache for the DB `db_name` on top of `backend`. `db_name` = the site's `conf.db_name` (prefix `<db_name>|`).
    pub fn new(backend: Arc<dyn CacheBackend>, db_name: &str) -> Self {
        Self {
            backend,
            db_name: Arc::from(db_name),
        }
    }

    /// Cache on top of a new [`MemoryBackend`] (tests without Redis).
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

    /// The per-user key part of `RedisWrapper.make_key(key, user=user)`: `"user:<user>:<key>"` (other methods add the
    /// DB prefix, as for any key).
    pub fn user_key(user: &str, key: &str) -> String {
        format!("user:{user}:{key}")
    }

    /// Invalidation channel of this DB: `"<db_name>|karat:invalidate"`.
    pub fn invalidate_channel(&self) -> String {
        self.make_key(INVALIDATE_CHANNEL)
    }

    /// `get_value(key)` without a generator: None if the key is missing or Redis is unreachable.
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

    /// `hget(name, key)`: None if it is missing or Redis is unreachable.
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

    /// `hdel_names(names, key)`: delete `field` from several hashes in one `MULTI`/`EXEC`
    /// (`cache_manager.py:clear_user_cache`).
    pub async fn hdel_names(&self, names: &[&str], field: &str) -> CacheResult<()> {
        if names.is_empty() {
            return Ok(());
        }
        let keys: Vec<String> = names.iter().map(|n| self.make_key(n)).collect();
        swallow(self.backend.hdel_names(&keys, field).await, ())
    }

    /// `hgetall(name)`. Like upstream, an unreachable Redis is **not** swallowed.
    pub async fn hgetall<T: DeserializeOwned>(&self, name: &str) -> CacheResult<Vec<(String, T)>> {
        let key = self.make_key(name);
        self.backend
            .hgetall(&key)
            .await?
            .into_iter()
            .map(|(field, bytes)| decode(&key, &bytes).map(|v| (field, v)))
            .collect()
    }

    /// `hkeys(name)`: `[]` if Redis is unreachable.
    pub async fn hkeys(&self, name: &str) -> CacheResult<Vec<String>> {
        let key = self.make_key(name);
        swallow(self.backend.hkeys(&key).await, Vec::new())
    }

    /// `exists(key)`: false if Redis is unreachable.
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

    /// `get_keys(key)`: full keys (with prefix) that start with `key`, glob pattern `<db_name>|<key>*` as is,
    /// like upstream (glob characters in `key` are not escaped). `[]` if Redis is unreachable.
    pub async fn get_keys(&self, key: &str) -> CacheResult<Vec<String>> {
        let pattern = self.make_key(&format!("{key}*"));
        swallow(self.backend.keys(&pattern).await, Vec::new())
    }

    /// `delete_keys(key)`: delete all keys `<db_name>|<key>*`; the number deleted.
    pub async fn delete_keys(&self, key: &str) -> CacheResult<u64> {
        self.delete_pattern(&format!("{key}*")).await
    }

    /// Delete all keys that match the glob pattern `<db_name>|<pattern>` (e.g. `*KT Simple*` for
    /// `_clear_doctype_cache_from_redis`); the number deleted, 0 if Redis is unreachable.
    pub async fn delete_pattern(&self, pattern: &str) -> CacheResult<u64> {
        let pattern = self.make_key(pattern);
        let keys = swallow(self.backend.keys(&pattern).await, Vec::new())?;
        if keys.is_empty() {
            return Ok(0);
        }
        swallow(self.backend.delete(&keys).await, 0)
    }

    /// Delete all keys `<db_name>|<pattern>` except those that match one of the `keep` patterns (relative to the
    /// prefix, Redis globs); the number deleted, 0 if Redis is unreachable.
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

    /// Full `frappe.clear_cache()` (`cache_manager.py:clear_cache` 311-316): `get_keys("")` (all `<db_name>|*`)
    /// minus `get_keys(<pattern>)` for each `persistent` pattern (usually [`PERSISTENT_CACHE_KEYS`]), then deleted.
    /// Only the keyspace of this DB; never `FLUSHALL`. Returns the number of keys deleted.
    pub async fn clear_site(&self, persistent: &[&str]) -> Result<u64, CacheError> {
        self.delete_pattern_keep("*", persistent).await
    }

    /// `rpush(key, value)` with the text as is (deferred insert stores `json.dumps`). Not swallowed.
    pub async fn rpush_raw(&self, key: &str, value: &str) -> CacheResult<u64> {
        let key = self.make_key(key);
        self.backend.rpush(&key, &[value.as_bytes().to_vec()]).await
    }

    /// `lrange(key, start, stop)` as text. Not swallowed.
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

    /// `llen(key)`. Not swallowed.
    pub async fn llen(&self, key: &str) -> CacheResult<u64> {
        let key = self.make_key(key);
        self.backend.llen(&key).await
    }

    /// `lpush(key, value)` with the text as is (`frappe.cache.lpush`, `global_search_queue`). Not swallowed:
    /// `utils/global_search.py:sync_value_in_queue` catches `ConnectionError` itself. M5 S9.
    pub async fn lpush_raw(&self, key: &str, value: &str) -> CacheResult<u64> {
        let key = self.make_key(key);
        self.backend.lpush(&key, value.as_bytes().to_vec()).await
    }

    /// `rpop(key)` as text (`frappe.cache.rpop`, `sync_global_search`). Not swallowed. M5 S9.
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

    /// Raw command `frappe.cache.<redis-py>` on the key `<db_name>|key` (`frappe/rate_limiter.py` calls
    /// `make_key` and then redis-py's own `set(..., ex=, nx=True)`, `incrby`, `ttl`, `get`, `expire`). Unlike the
    /// `RedisWrapper` methods above, any error, including an unreachable Redis, is **passed on** (500), like upstream
    /// (these commands are not wrapped in `suppress`). M5 S8.
    pub async fn raw_set_nx_ex(&self, key: &str, value: &str, secs: u64) -> CacheResult<bool> {
        let key = self.make_key(key);
        self.backend
            .set_nx_ex(&key, value.as_bytes().to_vec(), secs)
            .await
    }

    /// Raw `INCRBY <db_name>|key by` (see [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_incrby(&self, key: &str, by: i64) -> CacheResult<i64> {
        let key = self.make_key(key);
        self.backend.incrby(&key, by).await
    }

    /// Raw `TTL <db_name>|key` (see [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_ttl(&self, key: &str) -> CacheResult<i64> {
        let key = self.make_key(key);
        self.backend.ttl(&key).await
    }

    /// Raw `EXPIRE <db_name>|key secs` (see [`SiteCache::raw_set_nx_ex`]).
    pub async fn raw_expire(&self, key: &str, secs: u64) -> CacheResult<bool> {
        let key = self.make_key(key);
        self.backend.expire(&key, secs).await
    }

    /// Raw `GET <db_name>|key` as text (redis-py `get`, without `pickle`; see [`SiteCache::raw_set_nx_ex`]).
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

    /// `RedisWrapper.connected()`: PING succeeds.
    pub async fn ping(&self) -> bool {
        self.backend.ping().await.is_ok()
    }

    /// `frappe.cache.execute_command("INFO", "MEMORY").get("used_memory_human")`; an unreachable Redis = error.
    pub async fn memory_used(&self) -> CacheResult<Option<String>> {
        self.backend.memory_used().await
    }

    /// Send an invalidation message to all Karat processes that use this DB (this process included). An unreachable
    /// Redis is swallowed: the bus of the other processes is down too, and they empty their L1 when it reconnects.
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

// --- Cross-process invalidation (M2-D4) --------------------------------------------------------------------------

/// Kind of per-process L1 cache that is invalidated through the bus. `All` empties everything (also when the bus
/// reconnects, because the messages sent while it was down are unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheKind {
    /// Meta, form meta, `is_table`, table columns (karat-meta).
    Meta,
    /// Single DocType (`karat_db::singles`).
    Singles,
    /// `installed_apps` (`karat_db::globals`).
    InstalledApps,
    /// The www environment: templates and `assets.json`.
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

/// Message content on the channel `<db_name>|karat:invalidate`, e.g. `{"kind":"meta","doctype":"KT Simple"}` or
/// `{"kind":"all"}`. `doctype` is informative (L1 is emptied per kind).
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

/// Version stamp of an L1 cache kind: changes when that kind or `All` is bumped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpochStamp {
    kind: u64,
    all: u64,
}

/// Order of events in this process: every call returns a larger value than all calls that finished before it.
/// Used to compare the moment a transaction opened ([`crate::Tx::opened_at`]) with the moment an epoch was bumped
/// ([`CacheEpochs::bump`]).
pub(crate) fn tick() -> u64 {
    static TICK: AtomicU64 = AtomicU64::new(0);
    TICK.fetch_add(1, Ordering::AcqRel) + 1
}

/// Epoch per cache kind for one DB in one process. Shared by all `Site`s with the same DB in one registry
/// (`karat_db::Sites`); the invalidation bus bumps it.
#[derive(Debug, Default)]
pub struct CacheEpochs {
    counters: [AtomicU64; 5],
    /// [`tick`] of the last bump per kind (0: never).
    bumped: [AtomicU64; 5],
}

impl CacheEpochs {
    /// The current stamp. Whoever fills L1 takes it **before** loading the value from the DB; if an invalidation
    /// arrives during the load, that stamp is stale and the value is not stored ([`EpochMap::insert`]).
    pub fn stamp(&self, kind: CacheKind) -> EpochStamp {
        EpochStamp {
            kind: self.counters[kind.index()].load(Ordering::Acquire),
            all: self.counters[CacheKind::All.index()].load(Ordering::Acquire),
        }
    }

    /// [`CacheEpochs::stamp`] for a value that will be read through the request transaction `tx`. `None` if that
    /// transaction was already open before the last bump of epoch `kind` (or `All`): its read view (REPEATABLE READ)
    /// may be older than the announced change, so the value may only be used by that request and is not stored
    /// (K-M6-111). Without this, an old value is stored with a new stamp and served to all requests until the next
    /// invalidation.
    pub fn stamp_for(&self, kind: CacheKind, tx: &crate::Tx) -> Option<EpochStamp> {
        self.stamp_opened(kind, tx.opened_at())
    }

    fn stamp_opened(&self, kind: CacheKind, opened: Option<u64>) -> Option<EpochStamp> {
        // Stamp first: `bump` writes `bumped` before it increments `counters`, so every bump visible in this stamp is
        // also visible in `bumped`. A later bump makes this stamp stale.
        let stamp = self.stamp(kind);
        let last = [kind, CacheKind::All]
            .map(|k| self.bumped[k.index()].load(Ordering::Acquire))
            .into_iter()
            .max()
            .unwrap_or(0);
        opened.is_none_or(|at| at > last).then_some(stamp)
    }

    pub fn is_current(&self, kind: CacheKind, stamp: EpochStamp) -> bool {
        self.stamp(kind) == stamp
    }

    /// Bump epoch `kind` (`All`: every kind becomes stale).
    pub fn bump(&self, kind: CacheKind) {
        self.bumped[kind.index()].fetch_max(tick(), Ordering::AcqRel);
        self.counters[kind.index()].fetch_add(1, Ordering::AcqRel);
    }

    /// Raw value of epoch `kind` (tests and diagnosis).
    pub fn current(&self, kind: CacheKind) -> u64 {
        self.counters[kind.index()].load(Ordering::Acquire)
    }
}

/// Per-process L1 map that counts as empty as soon as the epoch of its kind (or `All`) is bumped. Optionally bounded
/// ([`EpochMap::bounded`], M5-D11 c): entry age and maximum number of keys with FIFO eviction, like upstream's
/// `utils/redis_wrapper.py:ClientCache` (`ttl=10 * 60`, `maxsize=1024`, "simple FIFO eviction policy").
#[derive(Debug)]
pub struct EpochMap<V> {
    kind: CacheKind,
    limits: Option<L1Limits>,
    inner: RwLock<EpochMapInner<V>>,
}

/// Limits of a bounded L1: entry age and number of keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct L1Limits {
    pub ttl: Duration,
    pub max_keys: usize,
}

/// Limits of upstream's `ClientCache`: local TTL 600 seconds, 1,024 keys (M5-D11 c).
pub const CLIENT_CACHE_LIMITS: L1Limits = L1Limits {
    ttl: Duration::from_secs(600),
    max_keys: 1024,
};

#[derive(Debug)]
struct EpochMapInner<V> {
    stamp: Option<EpochStamp>,
    map: HashMap<String, (Option<Instant>, V)>,
    /// Insertion order of keys (FIFO) for a bounded map; may contain keys that are already deleted (skipped on
    /// eviction).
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

    /// Map bounded by `limits` (entry age and number of keys, FIFO eviction).
    pub fn bounded(kind: CacheKind, limits: L1Limits) -> Self {
        let mut m = Self::new(kind);
        m.limits = Some(limits);
        m
    }

    pub fn kind(&self) -> CacheKind {
        self.kind
    }

    /// Value of `key` if it is still valid for the current epoch (and not expired, for a bounded map).
    pub fn get(&self, epochs: &CacheEpochs, key: &str) -> Option<V> {
        self.get_at(epochs, key, Instant::now())
    }

    /// [`EpochMap::get`] at time `now` (tests).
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

    /// Store a value that was loaded after `stamp` was taken. If the epoch has been bumped since, the value may be
    /// stale and is not stored (false). Old content from an earlier epoch is dropped.
    pub fn insert(&self, epochs: &CacheEpochs, stamp: EpochStamp, key: String, value: V) -> bool {
        self.insert_at(epochs, stamp, key, value, Instant::now())
    }

    /// [`EpochMap::insert`] at time `now` (tests). Bounded map: a new key that pushes the count over the limit
    /// evicts the oldest key (FIFO); an entry expires at `now + ttl`.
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

    /// Number of entries valid for the current epoch (tests and memory diagnosis; review G3 D-1).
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

// --- Memory backend ----------------------------------------------------------------------------------------------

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

/// Memory backend with the semantics of the Redis commands that [`SiteCache`] uses (tests without Redis).
/// `set_unreachable` simulates a dead Redis (every command fails with [`CacheError::Connection`]).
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

    /// Messages sent with `PUBLISH` (channel, content), in order.
    pub fn published(&self) -> Vec<(String, String)> {
        match self.published.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    /// All existing keys (sorted), for tests.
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
            // MULTI/EXEC: all or nothing; in Redis a wrong type on one key does not cancel the others (errors are per
            // command), so skip keys that are not hashes.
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
            // Test backend: expiry only for strings (the only M5 user is the rate limit counter).
            Some(_) => Err(CacheError::Protocol(
                "MemoryBackend: EXPIRE only supports string keys".to_owned(),
            )),
        })
    }
}

/// Redis glob matching (`util.c:stringmatchlen`): `*`, `?`, `[abc]`, `[^a]`, `[a-z]`, and `\` as escape.
pub fn glob_match(pattern: &[u8], s: &[u8]) -> bool {
    let (mut p, mut i) = (0usize, 0usize);
    // Positions to backtrack to after the last `*`.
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

/// Character class `[...]` starting at `pattern[start] == b'['`: (matches, index after `]`). An unclosed class
/// ends at the end of the pattern, as in Redis.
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
        // The memory backend finishes at once (`std::future::ready`); one poll is enough.
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let mut f = f;
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("the memory future is not ready"),
        }
    }

    fn cache() -> (SiteCache, Arc<MemoryBackend>) {
        let backend = Arc::new(MemoryBackend::default());
        (SiteCache::new(backend.clone(), "_abc"), backend)
    }

    #[test]
    fn make_key_like_redis_wrapper() {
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

    /// Compact JSON values: int and float stay distinct, the key order of objects is kept (D-11).
    #[test]
    fn json_round_trip() {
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

    /// Fail-open `suppress(ConnectionError)` only for the commands that upstream wraps; `rpush`/`llen`/`hgetall`
    /// pass on connection errors.
    #[test]
    fn fail_open_only_for_connection() {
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

    /// Protocol and serialisation errors are not swallowed.
    #[test]
    fn protocol_and_serde_errors_propagate() {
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

    /// `delete_keys`/`delete_pattern` only touch the prefix of their own DB (M2-D2).
    #[test]
    fn delete_pattern_per_prefix() {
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
    fn hash_and_list() {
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

        // `global_search_queue` (M5 S9): LPUSH at the head, RPOP from the tail (FIFO), an empty list disappears.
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
    fn ttl_expiry() {
        let (c, _) = cache();
        block(Box::pin(c.set("k", &1, Some(Duration::from_millis(1))))).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(block(Box::pin(c.get::<i64>("k"))).unwrap(), None);
        block(Box::pin(c.set("k", &1, Some(Duration::from_secs(60))))).unwrap();
        assert_eq!(block(Box::pin(c.get::<i64>("k"))).unwrap(), Some(1));
    }

    #[test]
    fn publish_invalidate_to_db_channel() {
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
    fn epoch_per_kind_and_all() {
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

    /// M5-D11 c: bounded L1 like `ClientCache` (local TTL, maximum number of keys, FIFO eviction).
    #[test]
    fn epoch_map_bounded_by_ttl_and_fifo() {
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
        // Overwriting an existing key does not evict; the fourth key evicts the oldest (FIFO, not LRU).
        assert!(m.insert_at(&e, s, "a".into(), 10, t0));
        assert_eq!(m.get_at(&e, "a", t0), Some(10));
        assert!(m.insert_at(&e, s, "d".into(), 3, t0));
        assert_eq!(m.len(&e), 3);
        assert_eq!(
            m.get_at(&e, "b", t0),
            None,
            "b is the oldest after a is overwritten"
        );
        assert_eq!(m.get_at(&e, "c", t0), Some(2));
        // TTL: expires exactly `ttl` after insertion.
        assert_eq!(m.get_at(&e, "c", t0 + Duration::from_secs(599)), Some(2));
        assert_eq!(m.get_at(&e, "c", t0 + Duration::from_secs(600)), None);
        // Unbounded (`new`): no TTL and no eviction.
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

    /// M5-D11 b: a full `frappe.clear_cache()` deletes the keyspace of this DB except the persistent patterns
    /// (including Karat's job queue and scheduler lease) and does not touch other DBs; `delete_pattern_keep` skips
    /// Karat's reserved keys.
    #[test]
    fn clear_site_does_not_delete_queues() {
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
            // `*KT Simple*` without touching Karat's queue.
            let n = c
                .delete_pattern_keep("*KT Simple*", KARAT_RESERVED_KEYS)
                .await
                .unwrap();
            assert_eq!(n, 1);
            assert!(c.exists("karat:jobs:job:s||KT Simple-1").await.unwrap());
            let n = c.clear_site(PERSISTENT_CACHE_KEYS).await.unwrap();
            assert_eq!(n, 1, "only bootinfo");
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
                "another DB is not touched"
            );
        }));
    }

    #[test]
    fn epoch_map_empty_when_epoch_rises() {
        let e = CacheEpochs::default();
        let m: EpochMap<i64> = EpochMap::new(CacheKind::Meta);
        let s = e.stamp(CacheKind::Meta);
        assert!(m.insert(&e, s, "KT Simple".into(), 1));
        assert_eq!(m.get(&e, "KT Simple"), Some(1));
        e.bump(CacheKind::Singles);
        assert_eq!(
            m.get(&e, "KT Simple"),
            Some(1),
            "another kind has no effect"
        );
        e.bump(CacheKind::Meta);
        assert_eq!(m.get(&e, "KT Simple"), None);
        // A value loaded before the invalidation is not stored.
        let stale = s;
        assert!(!m.insert(&e, stale, "KT Simple".into(), 2));
        let s2 = e.stamp(CacheKind::Meta);
        assert!(m.insert(&e, s2, "User".into(), 3));
        assert_eq!(
            m.get(&e, "KT Simple"),
            None,
            "content from an old epoch is dropped"
        );
        assert_eq!(m.get(&e, "User"), Some(3));
        e.bump(CacheKind::All);
        assert_eq!(m.get(&e, "User"), None);
        m.clear();
        let s3 = e.stamp(CacheKind::Meta);
        assert!(m.insert(&e, s3, "X".into(), 4));
        m.remove("X");
        assert_eq!(m.get(&e, "X"), None);
    }

    /// A transaction that was open before the epoch of the kind (or `All`) was bumped gets no stamp: its read view may
    /// be older than the announced change (K-M6-111).
    #[test]
    fn transaction_older_than_invalidation_gets_no_stamp() {
        let e = CacheEpochs::default();
        let old = Some(tick());
        let marker = |kind, open_time| e.stamp_opened(kind, open_time);
        assert_eq!(
            marker(CacheKind::Singles, old),
            Some(e.stamp(CacheKind::Singles)),
            "never invalidated"
        );
        e.bump(CacheKind::Meta);
        assert!(marker(CacheKind::Singles, old).is_some(), "another kind");
        e.bump(CacheKind::Singles);
        assert_eq!(marker(CacheKind::Singles, old), None);
        assert!(marker(CacheKind::InstalledApps, old).is_some());
        assert!(
            marker(CacheKind::Singles, None).is_some(),
            "the new transaction is opened after the marker"
        );
        let new = Some(tick());
        assert_eq!(
            marker(CacheKind::Singles, new),
            Some(e.stamp(CacheKind::Singles))
        );
        e.bump(CacheKind::All);
        assert_eq!(marker(CacheKind::Singles, new), None);
        assert_eq!(marker(CacheKind::InstalledApps, new), None);
    }

    /// Redis glob patterns (`stringmatchlen`).
    #[test]
    fn glob_like_redis() {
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

    /// M5 S8 (`frappe/rate_limiter.py`): `SET NX EX` only writes a new key, `INCRBY` keeps the expiry and rejects a
    /// value that is not an integer, `TTL` -2/-1/seconds left, `EXPIRE` only on an existing key; a dead Redis is passed
    /// on (not swallowed) by all raw commands.
    #[test]
    fn raw_commands_for_rate_limit() {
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
        // A new key from INCRBY: no expiry; EXPIRE sets it.
        assert_eq!(block(Box::pin(c.raw_incrby("rl:b", 0))).unwrap(), 0);
        assert_eq!(block(Box::pin(c.raw_ttl("rl:b"))).unwrap(), -1);
        assert!(block(Box::pin(c.raw_expire("rl:b", 30))).unwrap());
        assert_eq!(block(Box::pin(c.raw_ttl("rl:b"))).unwrap(), 30);
        assert!(!block(Box::pin(c.raw_expire("rl:none", 30))).unwrap());
        assert_eq!(block(Box::pin(c.raw_ttl("rl:none"))).unwrap(), -2);
        assert_eq!(block(Box::pin(c.raw_get("rl:none"))).unwrap(), None);
        assert_eq!(b.all_keys(), vec!["_abc|rl:a", "_abc|rl:b"]);
        // A value that is not an integer, and a wrong type.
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
