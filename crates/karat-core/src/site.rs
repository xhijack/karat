//! One served site: name, effective config, connection pool (FR-SITE-3), Redis cache, and per-site state.

use crate::cache::{CacheEpochs, SiteCache};
use crate::config::SiteConfig;
use crate::extensions::Extensions;
use std::sync::Arc;

#[derive(Debug)]
pub struct Site {
    pub name: String,
    pub config: SiteConfig,
    pub pool: sqlx::MySqlPool,
    /// `frappe.cache` of this site: Karat's own Redis with the prefix `<db_name>|` (M2-D1, M2-D3).
    pub cache: SiteCache,
    /// Per-process L1 cache epoch for this site's DB, raised by the invalidation bus (M2-D4). Shared by all `Site`s
    /// with the same DB in one `Sites` registry.
    pub epochs: Arc<CacheEpochs>,
    /// Caches and stores that belong to other crates (meta, sessions), isolated per site (NFR-8).
    pub ext: Extensions,
}

impl Site {
    pub fn new(
        name: impl Into<String>,
        config: SiteConfig,
        pool: sqlx::MySqlPool,
        cache: SiteCache,
        epochs: Arc<CacheEpochs>,
    ) -> Self {
        Self {
            name: name.into(),
            config,
            pool,
            cache,
            epochs,
            ext: Extensions::default(),
        }
    }

    /// A site with an in-memory cache (`MemoryBackend`) and its own epoch, for tests without Redis. Cache prefix = the
    /// config's `db_name`, or `"None"` like upstream's `f"{conf.get('db_name')}|"` if it is missing.
    pub fn with_memory_cache(
        name: impl Into<String>,
        config: SiteConfig,
        pool: sqlx::MySqlPool,
    ) -> Self {
        let cache = SiteCache::memory(config.db_name().unwrap_or("None"));
        Self::new(name, config, pool, cache, Arc::default())
    }
}
