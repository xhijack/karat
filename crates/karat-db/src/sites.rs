//! Registry site: config dibaca dari `sites/`, satu pool MySQL per site dibuat saat pertama dipakai, cache Redis
//! per site (M2-D1, M2-D3).
//!
//! Config site di-cache per proses dan dibaca ulang bila umurnya lebih dari [`CONFIG_TTL`] seperti
//! `config.py:_cached_get_site_config` (`site_cache(ttl=60)`, cache lokal proses, bukan Redis). Bila isinya
//! berubah, `Site` baru dibuat: pool lama dipakai lagi bila parameter koneksi DB sama, cache Redis mengikuti
//! `redis_cache` yang baru. Request yang sedang berjalan tetap memegang `Site` lama.

use crate::cache::CacheHub;
use crate::{DbError, Result};
use karat_core::Site;
use karat_core::config::{self, SiteConfig};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Koneksi pool per site bawaan.
pub const DEFAULT_MAX_CONNECTIONS: u32 = 16;

/// Batas tunggu koneksi pool (sama dengan bawaan sqlx, ditulis eksplisit). Satu request memegang paling banyak satu
/// koneksi (transaksi request, RF2-1), jadi request hanya menunggu di sini bila lebih dari `max_connections`
/// request memegang transaksi bersamaan.
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);

/// Umur config site sebelum dibaca ulang (`site_cache(ttl=60)` upstream).
pub const CONFIG_TTL: Duration = Duration::from_secs(60);

/// Default `redis_cache` upstream (`config.py:_apply_common_env_overrides`).
const DEFAULT_REDIS_CACHE: &str = "redis://127.0.0.1:13311";

/// Site ada bila direktorinya punya `site_config.json` (seperti `os.path.exists(site_config)` upstream).
pub fn site_exists(sites_path: &Path, site: &str) -> bool {
    !site.is_empty()
        && !site.contains('/')
        && !site.contains("..")
        && sites_path.join(site).join("site_config.json").is_file()
}

#[derive(Debug)]
struct Entry {
    site: Arc<Site>,
    /// Saat config terakhir dibaca (atau dipastikan tidak berubah).
    checked: Mutex<Instant>,
}

impl Entry {
    fn new(site: Arc<Site>) -> Self {
        Self {
            site,
            checked: Mutex::new(Instant::now()),
        }
    }

    fn is_fresh(&self, ttl: Duration) -> bool {
        let checked = match self.checked.lock() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        };
        checked.elapsed() < ttl
    }

    fn touch(&self) {
        match self.checked.lock() {
            Ok(mut g) => *g = Instant::now(),
            Err(p) => *p.into_inner() = Instant::now(),
        }
    }
}

#[derive(Debug)]
pub struct Sites {
    sites_path: PathBuf,
    sites: RwLock<HashMap<String, Entry>>,
    /// Satu hub Redis (backend + bus invalidasi) per URL `redis_cache`.
    hubs: Mutex<HashMap<String, Arc<CacheHub>>>,
    max_connections: u32,
    config_ttl: Duration,
}

impl Sites {
    pub fn new(sites_path: impl Into<PathBuf>) -> Self {
        Self::with_max_connections(sites_path, DEFAULT_MAX_CONNECTIONS)
    }

    /// Seperti [`Sites::new`] dengan ukuran pool per site sendiri (minimal 1).
    pub fn with_max_connections(sites_path: impl Into<PathBuf>, max_connections: u32) -> Self {
        Self {
            sites_path: sites_path.into(),
            sites: RwLock::new(HashMap::new()),
            hubs: Mutex::new(HashMap::new()),
            max_connections: max_connections.max(1),
            config_ttl: CONFIG_TTL,
        }
    }

    /// Umur config sebelum dibaca ulang (uji).
    pub fn with_config_ttl(mut self, ttl: Duration) -> Self {
        self.config_ttl = ttl;
        self
    }

    pub fn sites_path(&self) -> &Path {
        &self.sites_path
    }

    /// Config common (tanpa site), mis. untuk `default_site`.
    pub fn common_config(&self) -> Result<SiteConfig> {
        Ok(config::common_site_config(&self.sites_path)?)
    }

    pub fn exists(&self, site: &str) -> bool {
        site_exists(&self.sites_path, site)
    }

    /// Hub Redis untuk `url` di registri ini, dibuat bila belum ada (backend + bus invalidasi). Wajib di dalam
    /// runtime tokio.
    pub fn cache_hub(&self, url: &str) -> Arc<CacheHub> {
        let mut hubs = match self.hubs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        hubs.entry(url.to_owned())
            .or_insert_with(|| Arc::new(CacheHub::new(url)))
            .clone()
    }

    /// Ambil site, buat pool-nya bila belum ada. Pool dibuat lazy: koneksi pertama terjadi saat dipakai. Config
    /// yang lebih tua dari [`CONFIG_TTL`] dibaca ulang.
    pub async fn get(&self, name: &str) -> Result<Arc<Site>> {
        if let Some(entry) = self.sites.read().await.get(name)
            && entry.is_fresh(self.config_ttl)
        {
            return Ok(entry.site.clone());
        }
        let config = config::site_config(&self.sites_path, Some(name))?;
        let mut sites = self.sites.write().await;
        let prev = match sites.get(name) {
            // Task lain sudah membaca ulang selagi menunggu kunci.
            Some(entry) if entry.is_fresh(self.config_ttl) => return Ok(entry.site.clone()),
            Some(entry) if entry.site.config == config => {
                entry.touch();
                return Ok(entry.site.clone());
            }
            Some(entry) => Some(entry.site.clone()),
            None => None,
        };
        let site = Arc::new(self.build(name, config, prev.as_deref())?);
        sites.insert(name.to_owned(), Entry::new(site.clone()));
        Ok(site)
    }

    fn build(&self, name: &str, config: SiteConfig, prev: Option<&Site>) -> Result<Site> {
        let opts = connect_options(name, &config)?;
        let pool = match prev {
            Some(p) if same_connection(&p.config, &config) => p.pool.clone(),
            _ => MySqlPoolOptions::new()
                .max_connections(self.max_connections)
                .acquire_timeout(ACQUIRE_TIMEOUT)
                .connect_lazy_with(opts),
        };
        let db_name = config
            .db_name()
            .ok_or_else(|| DbError::NoDbName(name.to_owned()))?
            .to_owned();
        // `redis_cache` selalu terisi (`_apply_common_env_overrides`: env, config, lalu default 13311). Default itu
        // tidak dipakai di server dev: scripts/karat-env.sh menulis Redis Karat secara eksplisit (M2-D1).
        let url = config
            .str("redis_cache")
            .unwrap_or(DEFAULT_REDIS_CACHE)
            .to_owned();
        let hub = self.cache_hub(&url);
        Ok(Site::new(
            name,
            config,
            pool,
            hub.site_cache(&db_name),
            hub.epochs(&db_name),
        ))
    }
}

/// Parameter koneksi DB sama: pool lama boleh dipakai lagi.
fn same_connection(a: &SiteConfig, b: &SiteConfig) -> bool {
    a.db_name() == b.db_name()
        && a.db_host() == b.db_host()
        && a.db_port() == b.db_port()
        && a.db_user() == b.db_user()
        && a.db_password() == b.db_password()
        && a.db_socket() == b.db_socket()
}

fn connect_options(site: &str, config: &SiteConfig) -> Result<MySqlConnectOptions> {
    let db_name = config
        .db_name()
        .ok_or_else(|| DbError::NoDbName(site.to_owned()))?;
    // Sesi seperti mysqlclient di oracle (`database/mariadb/mysqlclient.py:get_connection_settings`):
    // `SET NAMES utf8mb4` dengan collation default server (oracle: utf8mb4_uca1400_ai_ci), `time_zone` dan
    // `sql_mode` tidak disentuh (oracle: SYSTEM dan sql_mode global). Default sqlx men-set `time_zone='+00:00'`
    // dan menambah PIPES_AS_CONCAT/NO_ENGINE_SUBSTITUTION, yang mengubah NOW() dan `||` (lifecycle §6.5).
    let mut opts = MySqlConnectOptions::new()
        .host(config.db_host())
        .port(config.db_port())
        .username(config.db_user().unwrap_or(db_name))
        .database(db_name)
        .charset("utf8mb4")
        .timezone(None)
        .pipes_as_concat(false)
        .no_engine_substitution(false);
    if let Some(pw) = config.db_password() {
        opts = opts.password(pw);
    }
    if let Some(sock) = config.db_socket() {
        opts = opts.socket(sock);
    }
    Ok(opts)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tmp_sites(tag: &str, site_config: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("karat-sites-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a.localhost")).unwrap();
        std::fs::write(
            dir.join("common_site_config.json"),
            r#"{"redis_cache": "redis://127.0.0.1:1"}"#,
        )
        .unwrap();
        std::fs::write(dir.join("a.localhost/site_config.json"), site_config).unwrap();
        dir
    }

    /// Config dibaca ulang setelah TTL (bagian config S-HTTP-14): perubahan `developer_mode` memberi `Site` baru
    /// dengan pool yang sama; perubahan DB memberi pool baru; tanpa perubahan `Site` tetap sama.
    #[tokio::test]
    async fn config_dibaca_ulang_setelah_ttl() {
        let dir = tmp_sites("ttl", r#"{"db_name": "_a", "developer_mode": 0}"#);
        let sites = Sites::new(&dir).with_config_ttl(Duration::ZERO);
        let a1 = sites.get("a.localhost").await.unwrap();
        assert_eq!(a1.cache.db_name(), "_a");
        assert_eq!(a1.cache.make_key("session"), "_a|session");
        let a2 = sites.get("a.localhost").await.unwrap();
        assert!(Arc::ptr_eq(&a1, &a2), "config sama: Site sama");

        std::fs::write(
            dir.join("a.localhost/site_config.json"),
            r#"{"db_name": "_a", "developer_mode": 1}"#,
        )
        .unwrap();
        let a3 = sites.get("a.localhost").await.unwrap();
        assert!(!Arc::ptr_eq(&a1, &a3));
        assert!(a3.config.truthy("developer_mode"));
        assert!(Arc::ptr_eq(&a1.epochs, &a3.epochs), "epoch per DB dibagi");

        std::fs::write(
            dir.join("a.localhost/site_config.json"),
            r#"{"db_name": "_b", "developer_mode": 1}"#,
        )
        .unwrap();
        let b = sites.get("a.localhost").await.unwrap();
        assert_eq!(b.cache.db_name(), "_b");
        assert!(!Arc::ptr_eq(&a3.epochs, &b.epochs));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Dalam TTL, perubahan file belum terlihat (cache lokal proses seperti upstream).
    #[tokio::test]
    async fn config_dicache_dalam_ttl() {
        let dir = tmp_sites("cached", r#"{"db_name": "_a", "developer_mode": 0}"#);
        let sites = Sites::new(&dir);
        let a1 = sites.get("a.localhost").await.unwrap();
        std::fs::write(
            dir.join("a.localhost/site_config.json"),
            r#"{"db_name": "_a", "developer_mode": 1}"#,
        )
        .unwrap();
        let a2 = sites.get("a.localhost").await.unwrap();
        assert!(Arc::ptr_eq(&a1, &a2));
        assert!(!a2.config.truthy("developer_mode"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
