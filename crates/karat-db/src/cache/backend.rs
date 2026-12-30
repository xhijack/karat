//! Redis backend for `karat_core::cache::CacheBackend`: one `ConnectionManager` per URL per `Sites` registry
//! (the counterpart of one `frappe.cache` connection per process, `utils/redis_wrapper.py:setup_cache`).
//!
//! Fail-open: a connection failure (refused, dropped, timed out) is reported as `CacheError::Connection`, which
//! `SiteCache` swallows like upstream's `suppress(redis.exceptions.ConnectionError)`. Every command always tries
//! Redis, like redis-py (there is no "fail immediately" pause after a failure: finding STATE-1, that pause skipped
//! session HDEL/HSET while Redis was healthy). A connection that dropped while idle is reconnected and the command
//! is sent once more ([`is_dropped`]), the counterpart of redis-py's `ConnectionPool.get_connection`, which checks
//! `can_read()` and reconnects before it sends. The connect and reply timeouts are Karat additions (DEV-24). A
//! warning is logged once per drop, and once more (info) when the connection is back.

use karat_core::BoxFuture;
use karat_core::cache::{CacheBackend, CacheError, CacheResult, HashEntries};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{Cmd, FromRedisValue, Pipeline, RedisError};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Timeout for opening the TCP connection to Redis. Upstream (redis-py, `socket_connect_timeout=None`) waits until the
/// OS gives up; Karat sets a limit so that a Redis that does not answer becomes a cache miss (DEV-24).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
/// Timeout for one reply. Upstream (redis-py) has no limit; Karat sets one so that a stuck Redis becomes a cache
/// miss instead of a hanging request (DEV-24). Redis still runs a command that was already sent.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
/// `SCAN ... COUNT` and the chunk size of `UNLINK`.
const SCAN_COUNT: usize = 1000;

/// Redis client for one URL. Created inside the tokio runtime (the lazy `ConnectionManager` spawns a background task).
pub struct RedisBackend {
    url: String,
    manager: Result<ConnectionManager, String>,
    down: AtomicBool,
}

impl fmt::Debug for RedisBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedisBackend")
            .field("url", &self.url)
            .field("down", &self.down.load(Ordering::Relaxed))
            .finish()
    }
}

/// URL without credentials for the log (`redis://user:pass@host` -> `redis://***@host`).
pub fn redact_url(url: &str) -> String {
    match (url.find("://"), url.rfind('@')) {
        (Some(scheme), Some(at)) if at > scheme + 3 => {
            format!("{}***{}", &url[..scheme + 3], &url[at..])
        }
        _ => url.to_owned(),
    }
}

/// `redis.exceptions.ConnectionError` (and timeouts): what fail-open swallows.
pub(crate) fn is_connection_error(e: &RedisError) -> bool {
    e.is_io_error() || e.is_connection_refusal() || e.is_connection_dropped() || e.is_timeout()
}

/// A connection that was established and then dropped (broken pipe, reset, EOF), not a refused connection or a timeout.
/// `ConnectionManager` has already set up a new connection when it reports this error, so the command may be sent once
/// more: the counterpart of redis-py, which reconnects a dead connection before using it. A connection that drops after
/// Redis ran the command but before the reply arrives also lands here (the command can run twice; DEV-24).
pub(crate) fn is_dropped(e: &RedisError) -> bool {
    e.is_connection_dropped() && !e.is_connection_refusal()
}

impl RedisBackend {
    /// Lazy client: there is no connection until the first command. An invalid URL is logged as an error and treated
    /// like an unreachable Redis (fail-open), so the site keeps serving from the DB.
    pub fn new(url: &str) -> Self {
        let manager = redis::Client::open(url)
            .and_then(|client| {
                let config = ConnectionManagerConfig::new()
                    .set_number_of_retries(0)
                    .set_connection_timeout(Some(CONNECT_TIMEOUT))
                    .set_response_timeout(Some(RESPONSE_TIMEOUT));
                ConnectionManager::new_lazy_with_config(client, config)
            })
            .map_err(|e| {
                tracing::error!(url = %redact_url(url), error = %e, "invalid redis_cache; the Redis cache is skipped");
                e.to_string()
            });
        Self {
            url: redact_url(url),
            manager,
            down: AtomicBool::new(false),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// True if the last connection failure has not yet been followed by a successful command.
    pub fn is_down(&self) -> bool {
        self.down.load(Ordering::Acquire)
    }

    /// `SET key value NX` (redis-py `r.set(key, value, nx=True)`): write only if the key does not exist yet. `true` if
    /// written. Outside the `CacheBackend` trait (a locked contract): only used for raw keys such as
    /// `socketio_auth_secret` (frappe/realtime/__init__.py:get_socketio_secret, review G2 D-2).
    pub async fn set_nx(&self, key: &str, value: Vec<u8>) -> CacheResult<bool> {
        let mut c = cmd("SET");
        c.arg(key).arg(value).arg("NX");
        Ok(self.query::<Option<String>>(c).await?.is_some())
    }

    fn connection(&self) -> CacheResult<ConnectionManager> {
        self.manager
            .as_ref()
            .cloned()
            .map_err(|e| CacheError::Connection(format!("invalid redis_cache: {e}")))
    }

    fn observe<T>(&self, res: Result<T, RedisError>) -> CacheResult<T> {
        match res {
            Ok(v) => {
                if self.down.swap(false, Ordering::AcqRel) {
                    tracing::info!(url = %self.url, "Karat Redis is connected again");
                }
                Ok(v)
            }
            Err(e) if is_connection_error(&e) => {
                if !self.down.swap(true, Ordering::AcqRel) {
                    tracing::warn!(
                        url = %self.url,
                        error = %e,
                        "Karat Redis is unreachable; the cache is skipped (fail-open) until it is connected again"
                    );
                }
                Err(CacheError::Connection(e.to_string()))
            }
            Err(e) => Err(CacheError::Protocol(e.to_string())),
        }
    }

    /// Connection dropped on the first attempt: log it, then send once more ([`is_dropped`]).
    fn retry_dropped<T>(&self, res: &Result<T, RedisError>) -> bool {
        match res {
            Err(e) if is_dropped(e) => {
                tracing::debug!(url = %self.url, error = %e, "the Karat Redis connection was lost; reconnecting");
                true
            }
            _ => false,
        }
    }

    async fn query<T: FromRedisValue>(&self, cmd: Cmd) -> CacheResult<T> {
        let mut conn = self.connection()?;
        let mut res = cmd.query_async::<T>(&mut conn).await;
        if self.retry_dropped(&res) {
            res = cmd.query_async::<T>(&mut conn).await;
        }
        self.observe(res)
    }

    async fn query_pipe<T: FromRedisValue>(&self, pipe: Pipeline) -> CacheResult<T> {
        let mut conn = self.connection()?;
        let mut res = pipe.query_async::<T>(&mut conn).await;
        if self.retry_dropped(&res) {
            res = pipe.query_async::<T>(&mut conn).await;
        }
        self.observe(res)
    }

    async fn scan(&self, pattern: &str) -> CacheResult<Vec<String>> {
        let mut cursor: u64 = 0;
        let mut keys = Vec::new();
        loop {
            let mut cmd = redis::cmd("SCAN");
            cmd.arg(cursor)
                .arg("MATCH")
                .arg(pattern)
                .arg("COUNT")
                .arg(SCAN_COUNT);
            let (next, batch): (u64, Vec<String>) = self.query(cmd).await?;
            keys.extend(batch);
            if next == 0 {
                break;
            }
            cursor = next;
        }
        // SCAN may return the same key more than once.
        keys.sort();
        keys.dedup();
        Ok(keys)
    }

    async fn unlink(&self, keys: &[String]) -> CacheResult<u64> {
        let mut removed = 0;
        for chunk in keys.chunks(SCAN_COUNT) {
            let mut cmd = redis::cmd("UNLINK");
            for k in chunk {
                cmd.arg(k);
            }
            removed += self.query::<u64>(cmd).await?;
        }
        Ok(removed)
    }
}

fn cmd(name: &str) -> Cmd {
    redis::cmd(name)
}

impl CacheBackend for RedisBackend {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>> {
        Box::pin(async move {
            let mut c = cmd("GET");
            c.arg(key);
            self.query(c).await
        })
    }

    fn set<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        ttl: Option<Duration>,
    ) -> BoxFuture<'a, CacheResult<()>> {
        Box::pin(async move {
            let mut c = cmd("SET");
            c.arg(key).arg(value);
            match ttl {
                // Upstream `set(name, value, ex=expires_in_sec)`: whole seconds.
                Some(t) if t.subsec_millis() == 0 && t.as_secs() > 0 => {
                    c.arg("EX").arg(t.as_secs());
                }
                Some(t) => {
                    c.arg("PX").arg(t.as_millis().max(1) as u64);
                }
                None => {}
            }
            self.query::<()>(c).await
        })
    }

    fn delete<'a>(&'a self, keys: &'a [String]) -> BoxFuture<'a, CacheResult<u64>> {
        Box::pin(async move {
            if keys.is_empty() {
                return Ok(0);
            }
            self.unlink(keys).await
        })
    }

    fn keys<'a>(&'a self, pattern: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>> {
        Box::pin(self.scan(pattern))
    }

    fn exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<bool>> {
        Box::pin(async move {
            let mut c = cmd("EXISTS");
            c.arg(key);
            Ok(self.query::<u64>(c).await? > 0)
        })
    }

    fn hget<'a>(
        &'a self,
        key: &'a str,
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>> {
        Box::pin(async move {
            let mut c = cmd("HGET");
            c.arg(key).arg(field);
            self.query(c).await
        })
    }

    fn hset<'a>(
        &'a self,
        key: &'a str,
        field: &'a str,
        value: Vec<u8>,
    ) -> BoxFuture<'a, CacheResult<()>> {
        Box::pin(async move {
            let mut c = cmd("HSET");
            c.arg(key).arg(field).arg(value);
            self.query::<()>(c).await
        })
    }

    fn hdel<'a>(&'a self, key: &'a str, fields: &'a [String]) -> BoxFuture<'a, CacheResult<u64>> {
        Box::pin(async move {
            if fields.is_empty() {
                return Ok(0);
            }
            let mut c = cmd("HDEL");
            c.arg(key);
            for f in fields {
                c.arg(f);
            }
            self.query(c).await
        })
    }

    fn hdel_names<'a>(
        &'a self,
        keys: &'a [String],
        field: &'a str,
    ) -> BoxFuture<'a, CacheResult<()>> {
        Box::pin(async move {
            if keys.is_empty() {
                return Ok(());
            }
            // `RedisWrapper.hdel_names`: one transaction pipeline (MULTI/EXEC).
            let mut pipe = redis::pipe();
            pipe.atomic();
            for key in keys {
                pipe.cmd("HDEL").arg(key).arg(field).ignore();
            }
            self.query_pipe::<()>(pipe).await
        })
    }

    fn hgetall<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<HashEntries>> {
        Box::pin(async move {
            let mut c = cmd("HGETALL");
            c.arg(key);
            self.query(c).await
        })
    }

    fn hkeys<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Vec<String>>> {
        Box::pin(async move {
            let mut c = cmd("HKEYS");
            c.arg(key);
            self.query(c).await
        })
    }

    fn rpush<'a>(&'a self, key: &'a str, values: &'a [Vec<u8>]) -> BoxFuture<'a, CacheResult<u64>> {
        Box::pin(async move {
            let mut c = cmd("RPUSH");
            c.arg(key);
            for v in values {
                c.arg(v.as_slice());
            }
            self.query(c).await
        })
    }

    fn lrange<'a>(
        &'a self,
        key: &'a str,
        start: i64,
        stop: i64,
    ) -> BoxFuture<'a, CacheResult<Vec<Vec<u8>>>> {
        Box::pin(async move {
            let mut c = cmd("LRANGE");
            c.arg(key).arg(start).arg(stop);
            self.query(c).await
        })
    }

    fn llen<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<u64>> {
        Box::pin(async move {
            let mut c = cmd("LLEN");
            c.arg(key);
            self.query(c).await
        })
    }

    fn lpush<'a>(&'a self, key: &'a str, value: Vec<u8>) -> BoxFuture<'a, CacheResult<u64>> {
        Box::pin(async move {
            let mut c = cmd("LPUSH");
            c.arg(key).arg(value);
            self.query(c).await
        })
    }

    fn rpop<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<Option<Vec<u8>>>> {
        Box::pin(async move {
            let mut c = cmd("RPOP");
            c.arg(key);
            self.query(c).await
        })
    }

    fn ping(&self) -> BoxFuture<'_, CacheResult<()>> {
        Box::pin(async move {
            let pong: String = self.query(cmd("PING")).await?;
            if pong == "PONG" {
                Ok(())
            } else {
                Err(CacheError::Protocol(format!(
                    "PING was answered with {pong:?}"
                )))
            }
        })
    }

    fn memory_used(&self) -> BoxFuture<'_, CacheResult<Option<String>>> {
        Box::pin(async move {
            let mut c = cmd("INFO");
            c.arg("memory");
            let info: String = self.query(c).await?;
            let used = info
                .lines()
                .find_map(|l| l.trim().strip_prefix("used_memory_human:"));
            Ok(used.map(str::to_owned))
        })
    }

    fn publish<'a>(
        &'a self,
        channel: &'a str,
        payload: &'a str,
    ) -> BoxFuture<'a, CacheResult<u64>> {
        Box::pin(async move {
            let mut c = cmd("PUBLISH");
            c.arg(channel).arg(payload);
            self.query(c).await
        })
    }

    fn set_nx_ex<'a>(
        &'a self,
        key: &'a str,
        value: Vec<u8>,
        secs: u64,
    ) -> BoxFuture<'a, CacheResult<bool>> {
        Box::pin(async move {
            // redis-py `set(name, value, ex=secs, nx=True)`: `SET name value EX secs NX` (M5 S8, rate_limit).
            let mut c = cmd("SET");
            c.arg(key).arg(value).arg("EX").arg(secs).arg("NX");
            Ok(self.query::<Option<String>>(c).await?.is_some())
        })
    }

    fn incrby<'a>(&'a self, key: &'a str, by: i64) -> BoxFuture<'a, CacheResult<i64>> {
        Box::pin(async move {
            let mut c = cmd("INCRBY");
            c.arg(key).arg(by);
            self.query(c).await
        })
    }

    fn ttl<'a>(&'a self, key: &'a str) -> BoxFuture<'a, CacheResult<i64>> {
        Box::pin(async move {
            let mut c = cmd("TTL");
            c.arg(key);
            self.query(c).await
        })
    }

    fn expire<'a>(&'a self, key: &'a str, secs: u64) -> BoxFuture<'a, CacheResult<bool>> {
        Box::pin(async move {
            let mut c = cmd("EXPIRE");
            c.arg(key).arg(secs);
            Ok(self.query::<i64>(c).await? == 1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_without_credentials() {
        assert_eq!(
            redact_url("redis://127.0.0.1:6320"),
            "redis://127.0.0.1:6320"
        );
        assert_eq!(redact_url("redis://u:p@h:1/0"), "redis://***@h:1/0");
        assert_eq!(redact_url("redis://:p@h"), "redis://***@h");
    }
}
