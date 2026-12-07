//! State proses yang dibagi semua request.

use crate::registry::{Registry, RegistryError};
use crate::session::SessionLayer;
use karat_core::{AppFiles, Clock, SystemClock};
use karat_db::Sites;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Batas waktu transport yang di oracle ditegakkan nginx (`/etc/nginx/conf.d/frappe.conf` dan default nginx
/// 1.26) dan gunicorn (SEC-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// `client_header_timeout` (default nginx 60 detik): header request harus lengkap dalam waktu ini; selain
    /// itu koneksi ditutup tanpa respons. Juga dipakai hyper untuk koneksi keep-alive yang menganggur (DEV-17).
    pub header_read: Duration,
    /// `client_body_timeout` (default nginx 60 detik): jeda maksimum antara dua potongan body.
    pub client_body: Duration,
    /// `proxy_read_timeout 120` (`frappe.conf`): setelah body diterima, respons harus mulai dalam waktu ini;
    /// selain itu 504 halaman nginx. Request tetap berjalan sampai selesai, seperti worker gunicorn `gthread`.
    pub proxy_read: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            header_read: Duration::from_secs(60),
            client_body: Duration::from_secs(60),
            proxy_read: Duration::from_secs(120),
        }
    }
}

/// Konfigurasi proses `karat serve` (kontrak antar-tahap "Konfigurasi proses").
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// `KARAT_SITES` (default `var/sites`).
    pub sites: PathBuf,
    /// `KARAT_ASSETS` (default `var/assets`).
    pub assets: PathBuf,
    /// `KARAT_APPS` (default `var/apps`).
    pub apps: PathBuf,
    /// `SERVER_NAME` Werkzeug untuk request tanpa Host (alamat bind pertama).
    pub server_name: String,
    /// Ukuran pool MariaDB per site ([`karat_db::DEFAULT_MAX_CONNECTIONS`]).
    pub db_max_connections: u32,
    /// Batas waktu body dan respons ([`crate::pipeline`]); batas header dipakai [`crate::serve`].
    pub timeouts: Timeouts,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            sites: PathBuf::from("var/sites"),
            assets: PathBuf::from("var/assets"),
            apps: PathBuf::from("var/apps"),
            server_name: "127.0.0.1".to_owned(),
            db_max_connections: karat_db::DEFAULT_MAX_CONNECTIONS,
            timeouts: Timeouts::default(),
        }
    }
}

pub struct AppInner {
    pub sites: Sites,
    pub registry: Registry,
    pub session: Arc<dyn SessionLayer>,
    pub apps: AppFiles,
    pub assets: PathBuf,
    pub clock: Arc<dyn Clock>,
    pub server_name: String,
    /// Path proses untuk handler di dalam siklus Frappe (lihat [`ServerPaths`]).
    pub paths: Arc<ServerPaths>,
    pub timeouts: Timeouts,
}

/// Direktori proses (`KARAT_APPS`, `KARAT_ASSETS`, `KARAT_SITES`) untuk handler yang hanya menerima `Ctx`
/// (mis. halaman web). Pipeline memasukkan `Arc<ServerPaths>` ke `ctx.ext` di setiap request; baca dengan
/// [`ServerPaths::of`].
#[derive(Debug, Clone)]
pub struct ServerPaths {
    pub apps: AppFiles,
    pub assets: PathBuf,
    pub sites: PathBuf,
}

impl ServerPaths {
    /// Path proses request ini. None hanya bila `Ctx` dibuat di luar pipeline (uji).
    pub fn of(ctx: &karat_core::Ctx) -> Option<Arc<ServerPaths>> {
        ctx.ext.get::<Arc<ServerPaths>>().cloned()
    }
}

/// State axum. Murah di-clone.
#[derive(Clone)]
pub struct AppState(Arc<AppInner>);

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("sites", &self.0.sites.sites_path())
            .field("registry", &self.0.registry)
            .finish_non_exhaustive()
    }
}

impl std::ops::Deref for AppState {
    type Target = AppInner;
    fn deref(&self) -> &AppInner {
        &self.0
    }
}

impl AppState {
    /// Bangun state dari registry yang sudah diisi crate fitur. Gagal bila ada pendaftaran ganda.
    pub fn new(config: AppConfig, registry: Registry) -> Result<Self, Vec<RegistryError>> {
        Self::with_clock(config, registry, Arc::new(SystemClock))
    }

    pub fn with_clock(
        config: AppConfig,
        mut registry: Registry,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, Vec<RegistryError>> {
        let mut errors = registry.take_errors();
        if !registry.has_web_renderer() {
            errors.push(RegistryError::MissingWebRenderer);
        }
        let session = match (registry.session().cloned(), errors.is_empty()) {
            (Some(session), true) => session,
            (session, _) => {
                if session.is_none() {
                    errors.push(RegistryError::MissingSessionLayer);
                }
                return Err(errors);
            }
        };
        let paths = Arc::new(ServerPaths {
            apps: AppFiles::new(config.apps.clone()),
            assets: config.assets.clone(),
            sites: config.sites.clone(),
        });
        Ok(Self(Arc::new(AppInner {
            sites: Sites::with_max_connections(config.sites, config.db_max_connections),
            registry,
            session,
            apps: AppFiles::new(config.apps),
            assets: config.assets,
            clock,
            server_name: config.server_name,
            paths,
            timeouts: config.timeouts,
        })))
    }
}
