//! Redis milik Karat (docs/m2/decisions.md M2-D1, M2-D3, M2-D4): backend Redis untuk fasad
//! `karat_core::cache::SiteCache` dan bus invalidasi lintas proses.
//!
//! [`CacheHub`] = satu URL Redis dalam satu registri [`crate::Sites`] (satu "proses"): backend perintah
//! ([`RedisBackend`], fail-open), epoch L1 per DB ([`EpochRegistry`]), dan bus pub/sub (task latar). `Sites`
//! membuatnya saat site pertama dengan URL itu dimuat; semua site pada URL yang sama berbagi koneksi seperti
//! `frappe.cache` per proses upstream (`utils/redis_wrapper.py:setup_cache`).

mod backend;
mod bus;
pub mod pubsub;

pub use backend::{CONNECT_TIMEOUT, RESPONSE_TIMEOUT, RedisBackend, redact_url};
pub use bus::{BUS_LIB_NAME, BusStats, EpochRegistry};

use karat_core::cache::{CacheEpochs, CacheError, CacheResult, SiteCache};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static BUS_SEQ: AtomicU64 = AtomicU64::new(0);

/// Satu URL Redis dalam satu registri `Sites`. Bus berhenti saat hub di-drop.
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
    /// Hub untuk `url` (`redis_cache` config). Wajib dipanggil di dalam runtime tokio: backend dan bus memasang
    /// task latar. Belum ada koneksi sampai perintah pertama; bus mulai menyambung segera.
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

    /// Fasad cache DB `db_name` (prefix `<db_name>|`).
    pub fn site_cache(&self, db_name: &str) -> SiteCache {
        SiteCache::new(self.backend.clone(), db_name)
    }

    /// Epoch L1 DB `db_name` di registri ini (dibagi semua site ber-DB sama).
    pub fn epochs(&self, db_name: &str) -> Arc<CacheEpochs> {
        self.registry.epochs(db_name)
    }

    pub fn stats(&self) -> &BusStats {
        &self.stats
    }

    /// `lib-ver` koneksi bus di `CLIENT LIST` (`lib-name` = [`BUS_LIB_NAME`]), unik per hub.
    pub fn bus_tag(&self) -> &str {
        &self.bus_tag
    }
}

/// `PING` sekali ke `url` tanpa memasang klien permanen (cek saat `karat serve` mulai, M2-D1).
pub async fn ping_url(url: &str) -> CacheResult<()> {
    let client = redis::Client::open(url).map_err(|e| CacheError::Connection(e.to_string()))?;
    let pong = tokio::time::timeout(CONNECT_TIMEOUT + RESPONSE_TIMEOUT, async move {
        let mut conn = client.get_multiplexed_async_connection().await?;
        redis::cmd("PING").query_async::<String>(&mut conn).await
    })
    .await
    .map_err(|_| CacheError::Connection("batas waktu PING habis".to_owned()))?;
    match pong {
        Ok(p) if p == "PONG" => Ok(()),
        Ok(p) => Err(CacheError::Protocol(format!("PING dijawab {p:?}"))),
        Err(e) if backend::is_connection_error(&e) => Err(CacheError::Connection(e.to_string())),
        Err(e) => Err(CacheError::Protocol(e.to_string())),
    }
}
