//! Satu site yang dilayani: nama, config efektif, pool koneksi (FR-SITE-3), cache Redis, dan state per site.

use crate::cache::{CacheEpochs, SiteCache};
use crate::config::SiteConfig;
use crate::extensions::Extensions;
use std::sync::Arc;

#[derive(Debug)]
pub struct Site {
    pub name: String,
    pub config: SiteConfig,
    pub pool: sqlx::MySqlPool,
    /// `frappe.cache` site ini: Redis milik Karat dengan prefix `<db_name>|` (M2-D1, M2-D3).
    pub cache: SiteCache,
    /// Epoch cache L1 per proses untuk DB site ini, dinaikkan bus invalidasi (M2-D4). Dibagi semua `Site` ber-DB
    /// sama di satu registri `Sites`.
    pub epochs: Arc<CacheEpochs>,
    /// Cache dan store milik crate lain (meta, sesi), terisolasi per site (NFR-8).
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

    /// Site dengan cache memori (`MemoryBackend`) dan epoch sendiri, untuk uji tanpa Redis. Prefix cache =
    /// `db_name` config, atau `"None"` seperti `f"{conf.get('db_name')}|"` upstream bila tidak ada.
    pub fn with_memory_cache(
        name: impl Into<String>,
        config: SiteConfig,
        pool: sqlx::MySqlPool,
    ) -> Self {
        let cache = SiteCache::memory(config.db_name().unwrap_or("None"));
        Self::new(name, config, pool, cache, Arc::default())
    }
}
