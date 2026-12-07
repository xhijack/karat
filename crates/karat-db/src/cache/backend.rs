//! Backend Redis untuk `karat_core::cache::CacheBackend`: satu `ConnectionManager` per URL per registri `Sites`
//! (padanan satu koneksi `frappe.cache` per proses, `utils/redis_wrapper.py:setup_cache`).
//!
//! Fail-open: kegagalan koneksi (ditolak, putus, batas waktu) dilaporkan sebagai `CacheError::Connection`, yang
//! ditelan `SiteCache` seperti `suppress(redis.exceptions.ConnectionError)` upstream. Supaya Redis yang mati tidak
//! menambah latensi setiap request, perintah langsung gagal selama [`RETRY_AFTER`] setelah kegagalan koneksi;
//! sesudahnya satu perintah mencoba lagi (`ConnectionManager` menyambung ulang). Peringatan dicatat sekali per
//! putus, dan sekali lagi (info) saat tersambung kembali.

use karat_core::BoxFuture;
use karat_core::cache::{CacheBackend, CacheError, CacheResult, HashEntries};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{Cmd, FromRedisValue, Pipeline, RedisError};
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Batas waktu membuka koneksi TCP ke Redis.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
/// Batas waktu satu balasan. Upstream (redis-py) tanpa batas; Karat memberi batas supaya Redis yang macet
/// menjadi cache miss, bukan request yang menggantung.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
/// Jeda sebelum mencoba Redis lagi setelah kegagalan koneksi.
pub const RETRY_AFTER: Duration = Duration::from_secs(1);
/// `SCAN ... COUNT` dan ukuran potongan `UNLINK`.
const SCAN_COUNT: usize = 1000;

/// Klien Redis satu URL. Dibuat di dalam runtime tokio (`ConnectionManager` lazy memasang task latar).
pub struct RedisBackend {
    url: String,
    manager: Result<ConnectionManager, String>,
    down: AtomicBool,
    retry_at: Mutex<Option<Instant>>,
}

impl fmt::Debug for RedisBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedisBackend")
            .field("url", &self.url)
            .field("down", &self.down.load(Ordering::Relaxed))
            .finish()
    }
}

/// URL tanpa kredensial untuk log (`redis://user:pass@host` -> `redis://***@host`).
pub fn redact_url(url: &str) -> String {
    match (url.find("://"), url.rfind('@')) {
        (Some(scheme), Some(at)) if at > scheme + 3 => {
            format!("{}***{}", &url[..scheme + 3], &url[at..])
        }
        _ => url.to_owned(),
    }
}

/// `redis.exceptions.ConnectionError` (dan batas waktu): yang ditelan fail-open.
pub(crate) fn is_connection_error(e: &RedisError) -> bool {
    e.is_io_error() || e.is_connection_refusal() || e.is_connection_dropped() || e.is_timeout()
}

impl RedisBackend {
    /// Klien lazy: belum ada koneksi sampai perintah pertama. URL yang tidak sah dicatat sebagai error dan
    /// diperlakukan seperti Redis yang tidak terjangkau (fail-open), supaya site tetap melayani dari DB.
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
                tracing::error!(url = %redact_url(url), error = %e, "redis_cache tidak sah; cache Redis dilewati");
                e.to_string()
            });
        Self {
            url: redact_url(url),
            manager,
            down: AtomicBool::new(false),
            retry_at: Mutex::new(None),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Benar bila kegagalan koneksi terakhir belum disusul perintah yang berhasil.
    pub fn is_down(&self) -> bool {
        self.down.load(Ordering::Acquire)
    }

    fn connection(&self) -> CacheResult<ConnectionManager> {
        let manager = self
            .manager
            .as_ref()
            .map_err(|e| CacheError::Connection(format!("redis_cache tidak sah: {e}")))?;
        let retry_at = match self.retry_at.lock() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        };
        if retry_at.is_some_and(|t| Instant::now() < t) {
            return Err(CacheError::Connection(format!(
                "Redis {} tidak terjangkau (dicoba lagi sebentar lagi)",
                self.url
            )));
        }
        Ok(manager.clone())
    }

    fn observe<T>(&self, res: Result<T, RedisError>) -> CacheResult<T> {
        match res {
            Ok(v) => {
                if self.down.swap(false, Ordering::AcqRel) {
                    tracing::info!(url = %self.url, "Redis Karat tersambung lagi");
                }
                self.set_retry_at(None);
                Ok(v)
            }
            Err(e) if is_connection_error(&e) => {
                self.set_retry_at(Some(Instant::now() + RETRY_AFTER));
                if !self.down.swap(true, Ordering::AcqRel) {
                    tracing::warn!(
                        url = %self.url,
                        error = %e,
                        "Redis Karat tidak terjangkau; cache dilewati (fail-open) sampai tersambung lagi"
                    );
                }
                Err(CacheError::Connection(e.to_string()))
            }
            Err(e) => Err(CacheError::Protocol(e.to_string())),
        }
    }

    fn set_retry_at(&self, at: Option<Instant>) {
        match self.retry_at.lock() {
            Ok(mut g) => *g = at,
            Err(p) => *p.into_inner() = at,
        }
    }

    async fn query<T: FromRedisValue>(&self, cmd: Cmd) -> CacheResult<T> {
        let mut conn = self.connection()?;
        let res = cmd.query_async::<T>(&mut conn).await;
        self.observe(res)
    }

    async fn query_pipe<T: FromRedisValue>(&self, pipe: Pipeline) -> CacheResult<T> {
        let mut conn = self.connection()?;
        let res = pipe.query_async::<T>(&mut conn).await;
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
        // SCAN boleh mengembalikan kunci yang sama lebih dari sekali.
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
                // `set(name, value, ex=expires_in_sec)` upstream: detik bulat.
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
            // `RedisWrapper.hdel_names`: satu pipeline transaksi (MULTI/EXEC).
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

    fn ping(&self) -> BoxFuture<'_, CacheResult<()>> {
        Box::pin(async move {
            let pong: String = self.query(cmd("PING")).await?;
            if pong == "PONG" {
                Ok(())
            } else {
                Err(CacheError::Protocol(format!("PING dijawab {pong:?}")))
            }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_tanpa_kredensial() {
        assert_eq!(
            redact_url("redis://127.0.0.1:6320"),
            "redis://127.0.0.1:6320"
        );
        assert_eq!(redact_url("redis://u:p@h:1/0"), "redis://***@h:1/0");
        assert_eq!(redact_url("redis://:p@h"), "redis://***@h");
    }
}
