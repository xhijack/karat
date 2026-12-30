//! Site registry: the config is read from `sites/`, one MySQL pool per site is created on first use, Redis cache
//! per site (M2-D1, M2-D3).
//!
//! The site config is cached per process and read again if it is older than [`CONFIG_TTL`], like
//! `config.py:_cached_get_site_config` (`site_cache(ttl=60)`, a process-local cache, not Redis), or if
//! [`CacheKind::All`] of that site was announced since the last read: `karat migrate --all-sites` opens a site without
//! waiting for the TTL (FR-CLI-11). If its content changed, a new `Site` is created: the old pool is reused if the DB
//! connection parameters are the same, the Redis cache follows the new
//! `redis_cache`. A running request keeps the old `Site`.

use crate::cache::CacheHub;
use crate::{DbError, Result, report_sql};
use karat_core::Site;
use karat_core::cache::{CacheEpochs, CacheKind};
use karat_core::config::{self, SiteConfig};
use karat_core::db_pool;
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions};
use sqlx::{Executor, MySqlPool};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Default pool connections per site.
pub const DEFAULT_MAX_CONNECTIONS: u32 = 16;

/// Wait limit for a pool connection (the same as sqlx's default, written explicitly). One request holds at most one
/// connection (the request transaction, RF2-1), so a request only waits here if more than `max_connections`
/// requests hold a transaction at the same time, or if MariaDB refuses to open one ([`db_pool::with_room`]).
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);

/// Age of the site config before it is read again (upstream `site_cache(ttl=60)`).
pub const CONFIG_TTL: Duration = Duration::from_secs(60);

/// Default `redis_cache` upstream (`config.py:_apply_common_env_overrides`).
const DEFAULT_REDIS_CACHE: &str = "redis://127.0.0.1:13311";

/// A site exists if its directory has a `site_config.json` (like upstream's `os.path.exists(site_config)`).
pub fn site_exists(sites_path: &Path, site: &str) -> bool {
    !site.is_empty()
        && !site.contains('/')
        && !site.contains("..")
        && sites_path.join(site).join("site_config.json").is_file()
}

#[derive(Debug)]
struct Entry {
    site: Arc<Site>,
    /// When the config was last read (or confirmed unchanged), and the `All` epoch before that read.
    checked: Mutex<(Instant, u64)>,
}

impl Entry {
    fn new(site: Arc<Site>, epoch: u64) -> Self {
        Self {
            site,
            checked: Mutex::new((Instant::now(), epoch)),
        }
    }

    fn is_fresh(&self, ttl: Duration) -> bool {
        let (checked, epoch) = *self.checked.lock().unwrap_or_else(PoisonError::into_inner);
        checked.elapsed() < ttl && epoch == self.site.epochs.current(CacheKind::All)
    }

    fn touch(&self, epoch: u64) {
        *self.checked.lock().unwrap_or_else(PoisonError::into_inner) = (Instant::now(), epoch);
    }
}

#[derive(Debug)]
pub struct Sites {
    sites_path: PathBuf,
    sites: RwLock<HashMap<String, Entry>>,
    /// One Redis hub (backend + invalidation bus) per `redis_cache` URL.
    hubs: Mutex<HashMap<String, Arc<CacheHub>>>,
    max_connections: u32,
    config_ttl: Duration,
    /// [`Sites::set_lock_wait_timeout`].
    lock_wait_timeout: Mutex<Option<Duration>>,
}

impl Sites {
    pub fn new(sites_path: impl Into<PathBuf>) -> Self {
        Self::with_max_connections(sites_path, DEFAULT_MAX_CONNECTIONS)
    }

    /// Like [`Sites::new`] with its own pool size per site (at least 1).
    pub fn with_max_connections(sites_path: impl Into<PathBuf>, max_connections: u32) -> Self {
        Self {
            sites_path: sites_path.into(),
            sites: RwLock::new(HashMap::new()),
            hubs: Mutex::new(HashMap::new()),
            max_connections: max_connections.max(1),
            config_ttl: CONFIG_TTL,
            lock_wait_timeout: Mutex::new(None),
        }
    }

    /// Age of the config before it is read again (tests).
    pub fn with_config_ttl(mut self, ttl: Duration) -> Self {
        self.config_ttl = ttl;
        self
    }

    pub fn sites_path(&self) -> &Path {
        &self.sites_path
    }

    /// Common config (without a site), e.g. for `default_site`.
    pub fn common_config(&self) -> Result<SiteConfig> {
        Ok(config::common_site_config(&self.sites_path)?)
    }

    pub fn exists(&self, site: &str) -> bool {
        site_exists(&self.sites_path, site)
    }

    /// Redis hub for `url` in this registry, created if it does not exist yet (backend + invalidation bus). Must run
    /// inside the tokio runtime.
    pub fn cache_hub(&self, url: &str) -> Arc<CacheHub> {
        let mut hubs = match self.hubs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        hubs.entry(url.to_owned())
            .or_insert_with(|| Arc::new(CacheHub::new(url)))
            .clone()
    }

    /// [`CacheHub::sync`] for all hubs of this registry. Without a hub there is no L1 cache that can be stale.
    pub async fn sync_buses(&self, wait: Duration) -> bool {
        let hubs: Vec<Arc<CacheHub>> = {
            let hubs = self.hubs.lock().unwrap_or_else(PoisonError::into_inner);
            hubs.values().cloned().collect()
        };
        let mut done = true;
        for hub in hubs {
            done &= hub.sync(wait).await;
        }
        done
    }

    /// Get a site, creating its pool if there is none yet. The pool is created lazily: the first connection happens on
    /// use. A config that is older than [`CONFIG_TTL`], or read before the last [`CacheKind::All`] announcement, is
    /// read again.
    pub async fn get(&self, name: &str) -> Result<Arc<Site>> {
        // Taken before the config is read: an announcement that arrives in between makes this read stale.
        let mut seen: Option<(Arc<CacheEpochs>, u64)> = None;
        if let Some(entry) = self.sites.read().await.get(name) {
            if entry.is_fresh(self.config_ttl) {
                return Ok(entry.site.clone());
            }
            let epochs = entry.site.epochs.clone();
            let epoch = epochs.current(CacheKind::All);
            seen = Some((epochs, epoch));
        }
        let config = config::site_config(&self.sites_path, Some(name))?;
        let mut sites = self.sites.write().await;
        let epoch = |site: &Site| match &seen {
            Some((epochs, epoch)) if Arc::ptr_eq(epochs, &site.epochs) => *epoch,
            _ => site.epochs.current(CacheKind::All),
        };
        let prev = match sites.get(name) {
            // Another task already read it again while this one waited for the lock.
            Some(entry) if entry.is_fresh(self.config_ttl) => return Ok(entry.site.clone()),
            Some(entry) if entry.site.config == config => {
                entry.touch(epoch(&entry.site));
                return Ok(entry.site.clone());
            }
            Some(entry) => Some(entry.site.clone()),
            None => None,
        };
        let site = Arc::new(self.build(name, config, prev.as_deref())?);
        let epoch = epoch(&site);
        sites.insert(name.to_owned(), Entry::new(site.clone(), epoch));
        Ok(site)
    }

    fn build(&self, name: &str, config: SiteConfig, prev: Option<&Site>) -> Result<Site> {
        let opts = connect_options(name, &config)?;
        let lock_wait_timeout = *self
            .lock_wait_timeout
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let pool = match prev {
            Some(p) if same_connection(&p.config, &config) => shared_pool(p),
            _ => {
                let server = report_sql::server_key(&opts);
                let pool = pool_options(self.max_connections, lock_wait_timeout)
                    .max_lifetime(report_sql::MAX_LIFETIME)
                    // A connection that ran Query Report SQL is closed, not used by other requests (V4).
                    .after_release(move |conn, _| {
                        let server = server.clone();
                        Box::pin(async move { report_sql::reusable(&server, conn).await })
                    })
                    .connect_lazy_with(opts);
                db_pool::share(pool)
            }
        };
        let db_name = config
            .db_name()
            .ok_or_else(|| DbError::NoDbName(name.to_owned()))?
            .to_owned();
        // `redis_cache` always has a value (`_apply_common_env_overrides`: env, config, then the default 13311). That
        // default is not used on the dev server: scripts/karat-env.sh writes Karat's Redis explicitly (M2-D1).
        let url = config
            .str("redis_cache")
            .unwrap_or(DEFAULT_REDIS_CACHE)
            .to_owned();
        let hub = self.cache_hub(&url);
        let site = Site::new(
            name,
            config,
            (*pool).clone(),
            hub.site_cache(&db_name),
            hub.epochs(&db_name),
        );
        let _ = site.ext.get_or_default::<SharedPool>().0.set(pool);
        remember_lock_wait_timeout(&site, lock_wait_timeout);
        Ok(site)
    }

    /// `migrate.py:SiteMigration.lower_lock_timeout`: every DB connection opened after this, in the transaction pool
    /// and in the detached pool ([`crate::detached`]), sets `lock_wait_timeout` (table metadata lock). Upstream sets it
    /// once on one connection; in Karat a transaction after a commit may get another pool connection
    /// (`karat_core::tx`), so the value is set when a connection is opened (R0A-17). Sites that are already cached are
    /// dropped so that the next [`Sites::get`] creates a new pool.
    ///
    /// Only for a process that runs migrate, never for `karat serve`.
    pub async fn set_lock_wait_timeout(&self, timeout: Duration) {
        let mut sites = self.sites.write().await;
        *self
            .lock_wait_timeout
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(timeout);
        sites.clear();
    }
}

/// Keeps `site.pool` in [`db_pool::share`] as long as the [`Site`] lives, in `site.ext`.
#[derive(Default)]
struct SharedPool(OnceLock<Arc<MySqlPool>>);

fn shared_pool(site: &Site) -> Arc<MySqlPool> {
    let holder = site.ext.get_or_default::<SharedPool>();
    let pool = holder.0.get_or_init(|| db_pool::share(site.pool.clone()));
    pool.clone()
}

/// The [`Sites::set_lock_wait_timeout`] of one [`Site`], in `site.ext`.
#[derive(Default)]
struct LockWaitTimeout(OnceLock<Duration>);

/// Value of [`Sites::set_lock_wait_timeout`] when `site` was created.
pub(crate) fn lock_wait_timeout(site: &Site) -> Option<Duration> {
    site.ext
        .get_or_default::<LockWaitTimeout>()
        .0
        .get()
        .copied()
}

fn remember_lock_wait_timeout(site: &Site, timeout: Option<Duration>) {
    if let Some(timeout) = timeout {
        let _ = site.ext.get_or_default::<LockWaitTimeout>().0.set(timeout);
    }
}

/// `site` with another config for one process (`frappe.conf` changed in memory, `karat migrate`): the pool, cache,
/// epochs, and [`Sites::set_lock_wait_timeout`] stay; the rest of `site.ext` starts empty, as when the config is read
/// again.
pub fn with_config(site: &Site, config: SiteConfig) -> Site {
    let changed = Site::new(
        site.name.as_str(),
        config,
        site.pool.clone(),
        site.cache.clone(),
        site.epochs.clone(),
    );
    remember_lock_wait_timeout(&changed, lock_wait_timeout(site));
    changed
}

pub(crate) fn pool_options(
    max_connections: u32,
    lock_wait_timeout: Option<Duration>,
) -> MySqlPoolOptions {
    let opts = MySqlPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .idle_timeout(db_pool::IDLE_TIMEOUT);
    let Some(timeout) = lock_wait_timeout else {
        return opts;
    };
    let secs = timeout.as_secs();
    opts.after_connect(move |conn, _| {
        Box::pin(async move {
            let set = format!("set session lock_wait_timeout = {secs}");
            conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(set)))
                .await?;
            Ok(())
        })
    })
}

/// Same DB connection parameters: the old pool may be reused.
fn same_connection(a: &SiteConfig, b: &SiteConfig) -> bool {
    a.db_name() == b.db_name()
        && a.db_host() == b.db_host()
        && a.db_port() == b.db_port()
        && a.db_user() == b.db_user()
        && a.db_password() == b.db_password()
        && a.db_socket() == b.db_socket()
}

/// Reject a config that asks for TLS to MariaDB. `mysqlclient.py:get_connection_settings` sets `ssl` for every
/// connection, including root, if `db_ssl_ca` is set. sqlx here is built without TLS and would connect in plain text
/// without an error, so every maker of connections calls this first. Upstream does not use `db_ssl_cert` or
/// `db_ssl_key` without a CA, but they are rejected too: whoever sets them expects TLS.
pub fn refuse_tls(config: &SiteConfig) -> Result<()> {
    // STUB S-MISC-07: TLS to MariaDB (`db_ssl_*`).
    match ["db_ssl_ca", "db_ssl_cert", "db_ssl_key"]
        .into_iter()
        .find(|key| config.truthy(key))
    {
        Some(key) => Err(DbError::TlsUnsupported(key)),
        None => Ok(()),
    }
}

pub(crate) fn connect_options(site: &str, config: &SiteConfig) -> Result<MySqlConnectOptions> {
    refuse_tls(config)?;
    let db_name = config
        .db_name()
        .ok_or_else(|| DbError::NoDbName(site.to_owned()))?;
    // Session like mysqlclient in the oracle (`database/mariadb/mysqlclient.py:get_connection_settings`):
    // `SET NAMES utf8mb4` with the server's default collation (oracle: utf8mb4_uca1400_ai_ci), `time_zone` and
    // `sql_mode` are not touched (oracle: SYSTEM and the global sql_mode). sqlx's defaults set `time_zone='+00:00'`
    // and add PIPES_AS_CONCAT/NO_ENGINE_SUBSTITUTION, which change NOW() and `||` (lifecycle §6.5).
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

    /// The config is read again after the TTL (config part of S-HTTP-14): a `developer_mode` change gives a new `Site`
    /// with the same pool; a DB change gives a new pool; without a change the `Site` stays the same.
    #[tokio::test]
    async fn config_reread_after_ttl() {
        let dir = tmp_sites("ttl", r#"{"db_name": "_a", "developer_mode": 0}"#);
        let sites = Sites::new(&dir).with_config_ttl(Duration::ZERO);
        let a1 = sites.get("a.localhost").await.unwrap();
        assert_eq!(a1.cache.db_name(), "_a");
        assert_eq!(a1.cache.make_key("session"), "_a|session");
        let a2 = sites.get("a.localhost").await.unwrap();
        assert!(Arc::ptr_eq(&a1, &a2), "same config: same Site");

        std::fs::write(
            dir.join("a.localhost/site_config.json"),
            r#"{"db_name": "_a", "developer_mode": 1}"#,
        )
        .unwrap();
        let a3 = sites.get("a.localhost").await.unwrap();
        assert!(!Arc::ptr_eq(&a1, &a3));
        assert!(a3.config.truthy("developer_mode"));
        assert!(
            Arc::ptr_eq(&a1.epochs, &a3.epochs),
            "the epoch per DB is shared"
        );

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

    /// An `All` announcement (from another process through the bus, or a `bump` in this process) makes the config be
    /// read again without waiting for the TTL, once per announcement; other kinds do not.
    #[tokio::test]
    async fn config_reread_after_all() {
        let dir = tmp_sites("all", r#"{"db_name": "_a", "maintenance_mode": 1}"#);
        let sites = Sites::new(&dir);
        let a1 = sites.get("a.localhost").await.unwrap();
        std::fs::write(
            dir.join("a.localhost/site_config.json"),
            r#"{"db_name": "_a", "maintenance_mode": 0}"#,
        )
        .unwrap();
        a1.epochs.bump(CacheKind::Meta);
        let a2 = sites.get("a.localhost").await.unwrap();
        assert!(
            a2.config.truthy("maintenance_mode"),
            "the TTL has not passed yet"
        );
        a1.epochs.bump(CacheKind::All);
        let a3 = sites.get("a.localhost").await.unwrap();
        assert!(!a3.config.truthy("maintenance_mode"));
        assert!(Arc::ptr_eq(&a3, &sites.get("a.localhost").await.unwrap()));

        // The same config after an announcement: the `Site` stays, and the read is not repeated.
        a3.epochs.bump(CacheKind::All);
        assert!(Arc::ptr_eq(&a3, &sites.get("a.localhost").await.unwrap()));
        std::fs::remove_file(dir.join("a.localhost/site_config.json")).unwrap();
        assert!(sites.get("a.localhost").await.is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A site with `db_ssl_*` set gets no pool, also if that key only appears when the config is read again.
    #[tokio::test]
    async fn tls_rejected() {
        let dir = tmp_sites("tls", r#"{"db_name": "_a", "db_ssl_ca": ""}"#);
        let sites = Sites::new(&dir).with_config_ttl(Duration::ZERO);
        sites.get("a.localhost").await.unwrap();
        for key in ["db_ssl_ca", "db_ssl_cert", "db_ssl_key"] {
            std::fs::write(
                dir.join("a.localhost/site_config.json"),
                format!(r#"{{"db_name": "_a", "{key}": "/x.pem"}}"#),
            )
            .unwrap();
            let e = sites.get("a.localhost").await.unwrap_err();
            assert!(matches!(e, DbError::TlsUnsupported(k) if k == key), "{e}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `lock_wait_timeout` is set on every pool connection, not only the first, and an existing pool is replaced. A
    /// process that does not set it uses the server default in the transaction pool and 50 seconds in the detached pool
    /// (K-M6-100).
    #[tokio::test]
    async fn lock_wait_timeout_per_db_connection() {
        let Ok(path) = std::env::var("KARAT_TEST_SITES") else {
            return;
        };
        async fn timeouts(pool: &sqlx::MySqlPool) -> Vec<u64> {
            let mut open = Vec::new();
            for _ in 0..2 {
                open.push(pool.acquire().await.unwrap());
            }
            let mut out = Vec::new();
            for conn in &mut open {
                let v: u64 = sqlx::query_scalar("select @@session.lock_wait_timeout")
                    .fetch_one(&mut **conn)
                    .await
                    .unwrap();
                out.push(v);
            }
            out
        }
        let sites = Sites::with_max_connections(path, 2);
        let before = sites.get("karat.localhost").await.unwrap();
        let server = timeouts(&before.pool).await;
        assert!(
            server.iter().all(|v| ![50, 300].contains(v)),
            "server default: {server:?}"
        );
        sites.set_lock_wait_timeout(Duration::from_secs(300)).await;
        let after = sites.get("karat.localhost").await.unwrap();
        assert!(!Arc::ptr_eq(&before, &after));
        assert_eq!(timeouts(&after.pool).await, [300, 300]);
        let detached = crate::detached::pool;
        assert_eq!(timeouts(&detached(&after)).await, [300, 300]);
        let changed = with_config(&after, after.config.clone());
        assert_eq!(timeouts(&changed.pool).await, [300, 300]);
        assert_eq!(timeouts(&detached(&changed)).await, [300, 300]);
        assert_eq!(
            timeouts(&before.pool).await,
            server,
            "the old pool is not changed"
        );
        assert_eq!(timeouts(&detached(&before)).await, [50, 50]);
    }

    /// Within the TTL, a file change is not visible yet (process-local cache, as upstream).
    #[tokio::test]
    async fn config_cached_within_ttl() {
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
