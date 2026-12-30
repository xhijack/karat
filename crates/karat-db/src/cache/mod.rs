//! Karat's Redis (docs/m2/decisions.md M2-D1, M2-D3, M2-D4): the Redis backend for the facade
//! `karat_core::cache::SiteCache` and the cross-process invalidation bus.
//!
//! [`CacheHub`] = one Redis URL in one [`crate::Sites`] registry (one "process"): the command backend
//! ([`RedisBackend`], fail-open), the L1 epochs per DB ([`EpochRegistry`]), and the pub/sub bus (a background task).
//! `Sites` creates it when the first site with that URL is loaded; all sites on the same URL share the connection,
//! like upstream's per-process `frappe.cache` (`utils/redis_wrapper.py:setup_cache`).

mod backend;
mod bus;
pub mod pubsub;

pub use backend::{CONNECT_TIMEOUT, RESPONSE_TIMEOUT, RedisBackend, redact_url};
pub use bus::{BUS_LIB_NAME, BusStats, EpochRegistry};

use karat_core::cache::{CacheEpochs, CacheError, CacheKind, CacheResult, Invalidation, SiteCache};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static BUS_SEQ: AtomicU64 = AtomicU64::new(0);

/// One Redis URL in one `Sites` registry. The bus stops when the hub is dropped.
pub struct CacheHub {
    url: String,
    backend: Arc<RedisBackend>,
    registry: Arc<EpochRegistry>,
    stats: Arc<BusStats>,
    bus_tag: String,
    task: tokio::task::JoinHandle<()>,
}

impl std::fmt::Debug for CacheHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CacheHub")
            .field("url", &self.url)
            .field("bus_tag", &self.bus_tag)
            .finish()
    }
}

impl Drop for CacheHub {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl CacheHub {
    /// Hub for `url` (`redis_cache` config). Must be called inside the tokio runtime: the backend and the bus spawn
    /// background tasks. There is no connection until the first command; the bus starts connecting immediately.
    pub fn new(url: &str) -> Self {
        let backend = Arc::new(RedisBackend::new(url));
        let registry = Arc::new(EpochRegistry::default());
        let stats = Arc::new(BusStats::default());
        let bus_tag = format!(
            "{}-{}",
            std::process::id(),
            BUS_SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let client = bus::client(url, &bus_tag).ok();
        let task = tokio::spawn(bus::run(
            client,
            url.to_owned(),
            registry.clone(),
            stats.clone(),
        ));
        Self {
            url: url.to_owned(),
            backend,
            registry,
            stats,
            bus_tag,
            task,
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn backend(&self) -> &Arc<RedisBackend> {
        &self.backend
    }

    /// Cache facade of DB `db_name` (prefix `<db_name>|`).
    pub fn site_cache(&self, db_name: &str) -> SiteCache {
        SiteCache::new(self.backend.clone(), db_name)
    }

    /// L1 epochs of DB `db_name` in this registry (shared by all sites with the same DB).
    pub fn epochs(&self, db_name: &str) -> Arc<CacheEpochs> {
        self.registry.epochs(db_name)
    }

    pub fn stats(&self) -> &BusStats {
        &self.stats
    }

    /// Wait until this hub's bus has processed every invalidation message that Redis received before this call: a
    /// message is sent to this hub's own temporary channel and awaited (Redis delivers messages to one subscription in
    /// publish order). `false` if it does not come back within `wait`. For the test tool (`karat_http::log_barrier`,
    /// K-M6-111).
    pub async fn sync(&self, wait: std::time::Duration) -> bool {
        let db = format!(
            "sync-{}-{}",
            self.bus_tag,
            BUS_SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let epochs = self.registry.epochs(&db);
        let sent = self
            .site_cache(&db)
            .publish_invalidate(&Invalidation::new(CacheKind::All))
            .await;
        let back = async {
            while epochs.current(CacheKind::All) == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        };
        let done = sent.is_ok() && tokio::time::timeout(wait, back).await.is_ok();
        self.registry.forget(&db);
        done
    }

    /// `lib-ver` of the bus connection in `CLIENT LIST` (`lib-name` = [`BUS_LIB_NAME`]), unique per hub.
    pub fn bus_tag(&self) -> &str {
        &self.bus_tag
    }
}

/// `PING` `url` once without setting up a permanent client (check when `karat serve` starts, M2-D1).
pub async fn ping_url(url: &str) -> CacheResult<()> {
    let client = redis::Client::open(url).map_err(|e| CacheError::Connection(e.to_string()))?;
    let pong = tokio::time::timeout(CONNECT_TIMEOUT + RESPONSE_TIMEOUT, async move {
        let mut conn = client.get_multiplexed_async_connection().await?;
        redis::cmd("PING").query_async::<String>(&mut conn).await
    })
    .await
    .map_err(|_| CacheError::Connection("PING timed out".to_owned()))?;
    match pong {
        Ok(p) if p == "PONG" => Ok(()),
        Ok(p) => Err(CacheError::Protocol(format!(
            "PING was answered with {p:?}"
        ))),
        Err(e) if backend::is_connection_error(&e) => Err(CacheError::Connection(e.to_string())),
        Err(e) => Err(CacheError::Protocol(e.to_string())),
    }
}
