//! Process state shared by all requests.

use crate::assets::AssetSource;
use crate::registry::{Registry, RegistryError};
use crate::session::SessionLayer;
use karat_core::{AppFiles, Clock, SystemClock};
use karat_db::Sites;
use karat_upstream::Pack;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Transport timeouts that in the oracle are enforced by nginx (`/etc/nginx/conf.d/frappe.conf` and the defaults of
/// nginx 1.26) and gunicorn (SEC-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// `client_header_timeout` (nginx default 60 seconds): the request headers must be complete within this time;
    /// otherwise the connection is closed without a response. hyper also uses it for idle keep-alive connections
    /// (DEV-17).
    pub header_read: Duration,
    /// `client_body_timeout` (nginx default 60 seconds): the maximum pause between two body chunks.
    pub client_body: Duration,
    /// `proxy_read_timeout 120` (`frappe.conf`): after the body is received, the response must start within this time;
    /// otherwise the nginx 504 page. The request keeps running until it is done, like a gunicorn `gthread` worker.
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

/// Process configuration of `karat serve` (contract between stages "Konfigurasi proses").
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// `KARAT_SITES` (default `var/sites`).
    pub sites: PathBuf,
    /// `KARAT_ASSETS` (default `var/assets`) or the embedded bundle ([`AssetSource::select`]).
    pub assets: AssetSource,
    /// `KARAT_APPS` (default `var/apps`): the `Dir` layer of [`AppFiles`].
    pub apps: PathBuf,
    /// Rust app packages embedded in the binary (K-M6-7), without `frappe`: the frappe package is always added by
    /// [`AppState::with_clock`].
    pub embedded_apps: Vec<(String, &'static Pack)>,
    /// Werkzeug's `SERVER_NAME` for requests without a Host (the first bind address).
    pub server_name: String,
    /// The size of the MariaDB pool per site ([`karat_db::DEFAULT_MAX_CONNECTIONS`]).
    pub db_max_connections: u32,
    /// Body and response timeouts ([`crate::pipeline`]); the header timeout is used by [`crate::serve`].
    pub timeouts: Timeouts,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            sites: PathBuf::from("var/sites"),
            assets: PathBuf::from("var/assets").into(),
            apps: PathBuf::from("var/apps"),
            embedded_apps: Vec::new(),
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
    pub assets: AssetSource,
    pub clock: Arc<dyn Clock>,
    pub server_name: String,
    /// Process paths for handlers inside the Frappe cycle (see [`ServerPaths`]).
    pub paths: Arc<ServerPaths>,
    pub timeouts: Timeouts,
}

/// App files from the directory `root` (`KARAT_APPS`) on top of the embedded packages: `frappe`, then `embedded`
/// (M6-D8).
pub fn layered_apps(root: PathBuf, embedded: Vec<(String, &'static Pack)>) -> AppFiles {
    let mut packs = vec![("frappe".to_owned(), karat_upstream::frappe_app())];
    packs.extend(embedded);
    AppFiles::layered(root, packs)
}

/// The process sources (`KARAT_APPS`, `KARAT_ASSETS`, `KARAT_SITES`) for handlers that only receive a `Ctx`
/// (e.g. web pages). The pipeline puts an `Arc<ServerPaths>` in `ctx.ext` for every request; read it with
/// [`ServerPaths::of`].
#[derive(Debug, Clone)]
pub struct ServerPaths {
    pub apps: AppFiles,
    pub assets: AssetSource,
    pub sites: PathBuf,
}

impl ServerPaths {
    /// The process paths of this request. None only if the `Ctx` was created outside the pipeline (tests).
    pub fn of(ctx: &karat_core::Ctx) -> Option<Arc<ServerPaths>> {
        ctx.ext.get::<Arc<ServerPaths>>().cloned()
    }
}

/// Axum state. Cheap to clone.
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
    /// Build the state from a registry that the feature crates have filled. Fails if there are duplicate registrations.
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
        let apps = layered_apps(config.apps, config.embedded_apps);
        let paths = Arc::new(ServerPaths {
            apps: apps.clone(),
            assets: config.assets.clone(),
            sites: config.sites.clone(),
        });
        Ok(Self(Arc::new(AppInner {
            sites: Sites::with_max_connections(config.sites, config.db_max_connections),
            registry,
            session,
            apps,
            assets: config.assets,
            clock,
            server_name: config.server_name,
            paths,
            timeouts: config.timeouts,
        })))
    }
}
