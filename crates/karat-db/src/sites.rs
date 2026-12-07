//! Registry site: config dibaca dari `sites/`, satu pool MySQL per site dibuat saat pertama dipakai.

use crate::{DbError, Result};
use karat_core::config::{self, SiteConfig};
use karat_core::{Extensions, Site};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;

/// Site ada bila direktorinya punya `site_config.json` (seperti `os.path.exists(site_config)` upstream).
pub fn site_exists(sites_path: &Path, site: &str) -> bool {
    !site.is_empty()
        && !site.contains('/')
        && !site.contains("..")
        && sites_path.join(site).join("site_config.json").is_file()
}

#[derive(Debug)]
pub struct Sites {
    sites_path: PathBuf,
    sites: RwLock<HashMap<String, Arc<Site>>>,
    max_connections: u32,
}

impl Sites {
    pub fn new(sites_path: impl Into<PathBuf>) -> Self {
        Self {
            sites_path: sites_path.into(),
            sites: RwLock::new(HashMap::new()),
            max_connections: 16,
        }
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

    /// Ambil site, buat pool-nya bila belum ada. Pool dibuat lazy: koneksi pertama terjadi saat dipakai.
    pub async fn get(&self, name: &str) -> Result<Arc<Site>> {
        if let Some(site) = self.sites.read().await.get(name) {
            return Ok(site.clone());
        }
        let mut sites = self.sites.write().await;
        if let Some(site) = sites.get(name) {
            return Ok(site.clone());
        }
        // STUB S-HTTP-14: config site dibaca sekali per proses (upstream: TTL 60 detik).
        let config = config::site_config(&self.sites_path, Some(name))?;
        let pool = MySqlPoolOptions::new()
            .max_connections(self.max_connections)
            .connect_lazy_with(connect_options(name, &config)?);
        let site = Arc::new(Site {
            name: name.to_owned(),
            config,
            pool,
            ext: Extensions::default(),
        });
        sites.insert(name.to_owned(), site.clone());
        Ok(site)
    }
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
